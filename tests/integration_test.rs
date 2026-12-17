use std::collections::HashMap;
use std::future::Future;
use std::net::Ipv4Addr;
use std::panic::{AssertUnwindSafe, resume_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use futures::{FutureExt, StreamExt};
use nmrs::agent::{
    SecretAgent, SecretAgentEvent, SecretAgentFlags, SecretAgentHandle, SecretRegistrationEvent,
    SecretSetting,
};
use nmrs::builders::{
    BondBuilder, BondMode, BondPortBuilder, BridgeBuilder, BridgePortBuilder, ConnectionBuilder,
    IpConfig, WifiConnectionBuilder, WireGuardBuilder, build_vlan_connection,
};
use nmrs::raw::zvariant::{OwnedObjectPath, OwnedValue, Str, Value};
use nmrs::settings::bridge::BridgeVlan;
use nmrs::settings::{
    BondSettings, BridgeSettings, EthernetSettings, TypedSettings, VlanSettings, WiFiSettings,
    WireGuardPeerEntry, WireGuardSettings,
};
use nmrs::{
    ActiveConnection, ActiveConnectionState, ConnectByUuidConfig, ConnectType, ConnectionError,
    ConnectionOptions, DeviceState, EapMethod, EapOptions, GlobalDnsConfiguration, MonitorHandle,
    NetworkEvent, NetworkEventStream, NetworkManager, Phase2, SettingsChange, SettingsEventStream,
    SettingsPatch, SettingsSummary, TimeoutConfig, VlanConfig, WifiKeyMgmt, WifiScope,
    WifiSecurity, WireGuardPeer,
};
use serial_test::serial;
use tokio::time::{sleep, timeout};
use uuid::Uuid;

const DBUS_TIMEOUT: Duration = Duration::from_secs(10);
const EVENT_TIMEOUT: Duration = Duration::from_secs(10);
const WIFI_TIMEOUT: Duration = Duration::from_secs(50);
const RESTART_TIMEOUT: Duration = Duration::from_secs(40);

fn required_env(name: &str) -> String {
    match std::env::var(name) {
        Ok(value) if !value.trim().is_empty() => value,
        Ok(_) => panic!("{name} must not be empty"),
        Err(error) => panic!(
            "{name} is required for this ignored integration test ({error}); use the isolated test harness"
        ),
    }
}

fn required_capability(name: &str) {
    let value = required_env(name);
    assert_eq!(value, "1", "{name} must be set to 1, got {value:?}");
}

async fn bounded<T>(
    description: &str,
    duration: Duration,
    operation: impl Future<Output = T>,
) -> T {
    timeout(duration, operation)
        .await
        .unwrap_or_else(|_| panic!("timed out after {duration:?}: {description}"))
}

async fn network_manager() -> NetworkManager {
    required_capability("NMRS_REQUIRE_NETWORKMANAGER");

    let config = TimeoutConfig::new()
        .with_connection_timeout(Duration::from_secs(40))
        .with_disconnect_timeout(Duration::from_secs(15));
    bounded(
        "connect to the system D-Bus and NetworkManager",
        DBUS_TIMEOUT,
        NetworkManager::with_config(config),
    )
    .await
    .expect("the harness declared NetworkManager available, but initialization failed")
}

async fn next_settings_change(
    stream: &mut SettingsEventStream,
    description: &str,
    mut matches: impl FnMut(&SettingsChange) -> bool,
) -> SettingsChange {
    timeout(EVENT_TIMEOUT, async {
        loop {
            match stream.next().await {
                Some(Ok(change)) if matches(&change) => return change,
                Some(Ok(_)) => {}
                Some(Err(error)) => panic!("settings event stream failed: {error}"),
                None => panic!("settings event stream ended before {description}"),
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {description}"))
}

async fn next_network_event(
    stream: &mut NetworkEventStream,
    description: &str,
    mut matches: impl FnMut(&NetworkEvent) -> bool,
) -> NetworkEvent {
    timeout(EVENT_TIMEOUT, async {
        loop {
            match stream.next().await {
                Some(Ok(event)) if matches(&event) => return event,
                Some(Ok(_)) => {}
                Some(Err(error)) => panic!("network event stream failed: {error}"),
                None => panic!("network event stream ended before {description}"),
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {description}"))
}

fn change_has_path(change: &SettingsChange, expected_kind: &str, expected_path: &str) -> bool {
    match (expected_kind, change) {
        ("added", SettingsChange::Added { path })
        | ("updated", SettingsChange::Updated { path })
        | ("removed", SettingsChange::Removed { path }) => path.as_str() == expected_path,
        _ => false,
    }
}

async fn cleanup_saved_profile(nm: &NetworkManager, uuid: &str) -> Vec<String> {
    match timeout(DBUS_TIMEOUT, nm.delete_saved_connection(uuid)).await {
        Ok(Ok(())) => Vec::new(),
        Ok(Err(ConnectionError::SavedConnectionNotFound(missing))) if missing == uuid => Vec::new(),
        Ok(Err(error)) => vec![format!("delete saved profile {uuid}: {error}")],
        Err(_) => vec![format!("delete saved profile {uuid}: timed out")],
    }
}

/// Reads back the key management NetworkManager actually stored for `ssid`.
///
/// Asserting on the stored profile rather than on connectivity alone is what
/// distinguishes an SAE profile from a PSK profile that happened to associate.
async fn saved_wifi_key_mgmt(nm: &NetworkManager, ssid: &str) -> WifiKeyMgmt {
    let uuid = bounded(
        "resolve the saved WiFi UUID",
        DBUS_TIMEOUT,
        nm.get_saved_connection_uuid(ssid),
    )
    .await
    .expect("failed to resolve the saved WiFi UUID")
    .unwrap_or_else(|| panic!("a successful connection to {ssid:?} created no saved profile"));
    let saved = bounded(
        "decode the saved WiFi profile",
        DBUS_TIMEOUT,
        nm.get_saved_connection(&uuid),
    )
    .await
    .expect("failed to decode the saved WiFi profile");

    match saved.summary {
        SettingsSummary::Wifi {
            security: Some(security),
            ..
        } => security.key_mgmt,
        other => panic!("expected a secured WiFi settings summary, got {other:?}"),
    }
}

async fn cleanup_wifi_profile(wifi: &WifiScope, ssid: &str) -> Vec<String> {
    let mut failures = Vec::new();

    match timeout(DBUS_TIMEOUT, wifi.disconnect()).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => failures.push(format!("disconnect {ssid:?}: {error}")),
        Err(_) => failures.push(format!("disconnect {ssid:?}: timed out")),
    }
    match timeout(WIFI_TIMEOUT, wifi.forget(ssid)).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => failures.push(format!("forget {ssid:?}: {error}")),
        Err(_) => failures.push(format!("forget {ssid:?}: timed out")),
    }

    failures
}

async fn disconnect_device(nm: &NetworkManager, interface: &str) -> nmrs::Result<()> {
    let path = nm.get_device_by_interface(interface).await?;
    let proxy = nmrs::raw::zbus::Proxy::new(
        nm.dbus_connection(),
        "org.freedesktop.NetworkManager",
        path,
        "org.freedesktop.NetworkManager.Device",
    )
    .await?;
    let state = DeviceState::from(proxy.get_property::<u32>("State").await?);
    if matches!(
        state,
        DeviceState::Unmanaged | DeviceState::Unavailable | DeviceState::Disconnected
    ) {
        return Ok(());
    }

    proxy.call_method("Disconnect", &()).await?;
    loop {
        let state = DeviceState::from(proxy.get_property::<u32>("State").await?);
        if matches!(state, DeviceState::Unavailable | DeviceState::Disconnected) {
            return Ok(());
        }
        sleep(Duration::from_millis(25)).await;
    }
}

async fn cleanup_wired_profile(nm: &NetworkManager, interface: &str) -> Vec<String> {
    let mut failures = Vec::new();
    match timeout(DBUS_TIMEOUT, nm.set_device_managed(interface, true)).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => failures.push(format!("restore managed state for {interface}: {error}")),
        Err(_) => failures.push(format!("restore managed state for {interface}: timed out")),
    }
    match timeout(DBUS_TIMEOUT, nm.set_device_autoconnect(interface, true)).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => failures.push(format!("restore autoconnect for {interface}: {error}")),
        Err(_) => failures.push(format!("restore autoconnect for {interface}: timed out")),
    }
    match timeout(DBUS_TIMEOUT, disconnect_device(nm, interface)).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => failures.push(format!("disconnect {interface}: {error}")),
        Err(_) => failures.push(format!("disconnect {interface}: timed out")),
    }

    match timeout(DBUS_TIMEOUT, nm.get_saved_connection_uuid(interface)).await {
        Ok(Ok(Some(uuid))) => failures.extend(cleanup_saved_profile(nm, &uuid).await),
        Ok(Ok(None)) => {}
        Ok(Err(error)) => failures.push(format!("resolve {interface} profile: {error}")),
        Err(_) => failures.push(format!("resolve {interface} profile: timed out")),
    }

    failures
}

async fn cleanup_vpn_profile(nm: &NetworkManager, uuid: &str) -> Vec<String> {
    let mut failures = Vec::new();
    match timeout(
        DBUS_TIMEOUT,
        #[allow(deprecated)]
        nm.disconnect_vpn_by_uuid(uuid),
    )
    .await
    {
        Ok(Ok(())) => {}
        Ok(Err(ConnectionError::VpnNotFound(missing))) if missing == uuid => {}
        Ok(Err(error)) => failures.push(format!("disconnect VPN {uuid}: {error}")),
        Err(_) => failures.push(format!("disconnect VPN {uuid}: timed out")),
    }
    failures.extend(cleanup_saved_profile(nm, uuid).await);
    failures
}

async fn cleanup_secret_agent(handle: SecretAgentHandle) -> Option<String> {
    match timeout(DBUS_TIMEOUT, handle.unregister()).await {
        Ok(Ok(())) => None,
        Ok(Err(error)) => Some(format!("unregister secret agent: {error}")),
        Err(_) => Some("unregister secret agent: timed out".into()),
    }
}

#[derive(Debug)]
struct RawActiveConnection {
    path: OwnedObjectPath,
    connection_path: OwnedObjectPath,
    id: String,
    connection_type: String,
    state: u32,
}

async fn raw_active_connection(
    nm: &NetworkManager,
    uuid: &str,
) -> nmrs::Result<Option<RawActiveConnection>> {
    let active_paths = raw_active_paths(nm).await?;

    for path in active_paths {
        let active = nmrs::raw::zbus::Proxy::new(
            nm.dbus_connection(),
            "org.freedesktop.NetworkManager",
            path.clone(),
            "org.freedesktop.NetworkManager.Connection.Active",
        )
        .await?;
        if active.get_property::<String>("Uuid").await? != uuid {
            continue;
        }

        return Ok(Some(RawActiveConnection {
            path,
            connection_path: active.get_property("Connection").await?,
            id: active.get_property("Id").await?,
            connection_type: active.get_property("Type").await?,
            state: active.get_property("State").await?,
        }));
    }

    Ok(None)
}

async fn raw_active_paths(nm: &NetworkManager) -> nmrs::Result<Vec<OwnedObjectPath>> {
    let manager = nmrs::raw::zbus::Proxy::new(
        nm.dbus_connection(),
        "org.freedesktop.NetworkManager",
        "/org/freedesktop/NetworkManager",
        "org.freedesktop.NetworkManager",
    )
    .await?;
    manager
        .get_property::<Vec<OwnedObjectPath>>("ActiveConnections")
        .await
        .map_err(Into::into)
}

async fn stop_monitor(description: &str, handle: MonitorHandle) -> Option<String> {
    match timeout(DBUS_TIMEOUT, handle.stop()).await {
        Ok(Ok(())) => None,
        Ok(Err(error)) => Some(format!("stop {description}: {error}")),
        Err(_) => Some(format!("stop {description}: timed out")),
    }
}

fn finish_after_cleanup(
    outcome: Result<(), Box<dyn std::any::Any + Send>>,
    cleanup_failures: Vec<String>,
) {
    if let Err(payload) = outcome {
        for failure in cleanup_failures {
            eprintln!("cleanup after integration-test panic failed: {failure}");
        }
        resume_unwind(payload);
    }

    assert!(
        cleanup_failures.is_empty(),
        "integration cleanup failed: {}",
        cleanup_failures.join("; ")
    );
}

async fn active_connections(nm: &NetworkManager) -> Vec<ActiveConnection> {
    bounded(
        "list typed active connections",
        DBUS_TIMEOUT,
        nm.list_active_connections(),
    )
    .await
    .expect("failed to list typed active connections")
}

/// Exercises NetworkManager's settings API against the isolated D-Bus harness.
///
/// This is ignored intentionally: a normal `cargo test` must never discover or
/// mutate the developer's host NetworkManager. The CI/Docker harness opts in.
#[tokio::test]
#[serial]
#[ignore = "requires NMRS_REQUIRE_NETWORKMANAGER=1 and an isolated NetworkManager"]
async fn networkmanager_global_dns_configuration_round_trip() {
    let nm = network_manager().await;

    let original = bounded(
        "read GlobalDnsConfiguration",
        DBUS_TIMEOUT,
        nm.global_dns_configuration(),
    )
    .await
    .expect("failed to read GlobalDnsConfiguration");

    let desired = GlobalDnsConfiguration::from_servers(vec!["1.1.1.1".into(), "8.8.8.8".into()])
        .with_searches(vec!["example.test".into()]);

    bounded(
        "write GlobalDnsConfiguration",
        DBUS_TIMEOUT,
        nm.set_global_dns_configuration(&desired),
    )
    .await
    .expect("failed to write GlobalDnsConfiguration");

    let read_back = bounded(
        "read GlobalDnsConfiguration after write",
        DBUS_TIMEOUT,
        nm.global_dns_configuration(),
    )
    .await
    .expect("failed to read GlobalDnsConfiguration after write");

    assert_eq!(read_back.default_servers(), desired.default_servers());
    assert_eq!(read_back.searches, desired.searches);

    bounded(
        "clear GlobalDnsConfiguration",
        DBUS_TIMEOUT,
        nm.set_global_dns_configuration(&GlobalDnsConfiguration::default()),
    )
    .await
    .expect("failed to clear GlobalDnsConfiguration");

    let cleared = bounded(
        "read GlobalDnsConfiguration after clear",
        DBUS_TIMEOUT,
        nm.global_dns_configuration(),
    )
    .await
    .expect("failed to read GlobalDnsConfiguration after clear");
    assert!(cleared.is_empty());

    bounded(
        "restore GlobalDnsConfiguration",
        DBUS_TIMEOUT,
        nm.set_global_dns_configuration(&original),
    )
    .await
    .expect("failed to restore GlobalDnsConfiguration");
}
#[tokio::test]
#[serial]
#[ignore = "requires NMRS_REQUIRE_NETWORKMANAGER=1 and an isolated NetworkManager"]
async fn networkmanager_profile_crud_and_settings_events() {
    let nm = network_manager().await;
    let mut events = bounded(
        "subscribe to saved-connection settings events",
        DBUS_TIMEOUT,
        nm.settings_events(),
    )
    .await
    .expect("failed to subscribe to saved-connection settings events");
    let mut network_events = bounded(
        "subscribe to unified NetworkManager events",
        DBUS_TIMEOUT,
        nm.network_events(),
    )
    .await
    .expect("failed to subscribe to unified NetworkManager events");

    let id = format!("nmrs-integration-{}", Uuid::new_v4());
    let renamed_id = format!("{id}-updated");
    let uuid = Uuid::new_v4();
    let uuid_string = uuid.to_string();
    let outcome = AssertUnwindSafe(async {
        let settings = WireGuardBuilder::new(&id)
            .private_key("YBk6X3pP8KjKz7+HFWzVHNqL3qTZq8hX9VxFQJ4zVmM=")
            .address("10.203.0.2/24")
            .dns(vec!["10.203.0.53".into()])
            .add_peer(WireGuardPeer::new(
                "HIgo9xNzJMWLKAShlKl6/bUT1VI9Q0SDBXGtLXkPFXc=",
                "192.0.2.1:51820",
                vec!["10.204.0.0/16".into()],
            ))
            .mtu(1380)
            .uuid(uuid)
            .autoconnect(false)
            .build()
            .expect("the integration WireGuard profile must be valid");

        let path = bounded(
            "add a WireGuard settings profile",
            DBUS_TIMEOUT,
            nm.add_connection(settings),
        )
        .await
        .expect("NetworkManager rejected a valid WireGuard settings profile");
        let path_string = path.as_str().to_owned();

        let added = next_settings_change(&mut events, "the profile Added event", |change| {
            change_has_path(change, "added", &path_string)
        })
        .await;
        assert!(
            matches!(added, SettingsChange::Added { .. }),
            "expected an Added event, got {added:?}"
        );
        let unified_added = next_network_event(
            &mut network_events,
            "the unified SettingsChanged(Added) event",
            |event| {
                matches!(
                    event,
                    NetworkEvent::SettingsChanged(SettingsChange::Added { path })
                        if path.as_str() == path_string
                )
            },
        )
        .await;
        assert!(
            matches!(
                unified_added,
                NetworkEvent::SettingsChanged(SettingsChange::Added { ref path })
                    if path.as_str() == path_string
            ),
            "expected the exact unified Added event, got {unified_added:?}"
        );

        let brief = bounded(
            "list saved connection identities",
            DBUS_TIMEOUT,
            nm.list_saved_connections_brief(),
        )
        .await
        .expect("failed to list saved connection identities")
        .into_iter()
        .find(|profile| profile.uuid == uuid_string)
        .expect("the newly added profile was absent from the brief listing");
        assert_eq!(brief.path, path);
        assert_eq!(brief.id, id);
        assert_eq!(brief.connection_type, "wireguard");

        let profile = bounded(
            "decode the saved WireGuard profile",
            DBUS_TIMEOUT,
            nm.get_saved_connection(&uuid_string),
        )
        .await
        .expect("failed to load the newly added WireGuard profile");
        assert_eq!(profile.path, path);
        assert_eq!(profile.id, id);
        assert_eq!(profile.connection_type, "wireguard");

        let cached_typed: WireGuardSettings = profile
            .parse_settings()
            .expect("cached settings should parse as WireGuard");
        assert_eq!(cached_typed.connection.uuid, uuid);
        assert_eq!(cached_typed.connection.id, id);
        assert_eq!(cached_typed.wireguard.mtu, 1380);
        assert_eq!(cached_typed.wireguard.peers.len(), 1);

        let fetched_typed: WireGuardSettings = bounded(
            "fetch typed WireGuard settings by UUID",
            DBUS_TIMEOUT,
            nm.settings(&uuid_string),
        )
        .await
        .expect("failed to fetch typed WireGuard settings by UUID");
        assert_eq!(fetched_typed.connection.uuid, uuid);
        assert_eq!(fetched_typed.connection.id, id);
        assert_eq!(fetched_typed.wireguard.mtu, 1380);
        assert_eq!(fetched_typed.wireguard.peers.len(), 1);

        assert!(!profile.autoconnect);
        let ipv4 = profile.ipv4.expect("expected an ipv4 section");
        assert_eq!(ipv4.method, nmrs::models::IpMethod::Manual);
        assert_eq!(
            ipv4.addresses,
            vec![nmrs::models::IpAddress::new(
                Ipv4Addr::new(10, 203, 0, 2),
                24
            )]
        );
        assert_eq!(ipv4.dns, vec![Ipv4Addr::new(10, 203, 0, 53)]);
        match profile.summary {
            SettingsSummary::WireGuard {
                mtu,
                peer_count,
                first_peer_endpoint,
                ..
            } => {
                assert_eq!(mtu, Some(1380));
                assert_eq!(peer_count, 1);
                assert_eq!(first_peer_endpoint.as_deref(), Some("192.0.2.1:51820"));
            }
            other => panic!("expected a WireGuard settings summary, got {other:?}"),
        }

        let mut patch = SettingsPatch::default();
        patch.id = Some(renamed_id.clone());
        patch.autoconnect = Some(true);
        patch.autoconnect_priority = Some(42);
        bounded(
            "update the saved profile",
            DBUS_TIMEOUT,
            nm.update_saved_connection(&uuid_string, patch),
        )
        .await
        .expect("failed to update the saved profile");

        let updated_event = next_settings_change(&mut events, "the profile Updated event", |change| {
            change_has_path(change, "updated", &path_string)
        })
        .await;
        assert!(
            matches!(updated_event, SettingsChange::Updated { .. }),
            "expected an Updated event, got {updated_event:?}"
        );
        let unified_updated = next_network_event(
            &mut network_events,
            "the unified SettingsChanged(Updated) event",
            |event| {
                matches!(
                    event,
                    NetworkEvent::SettingsChanged(SettingsChange::Updated { path })
                        if path.as_str() == path_string
                )
            },
        )
        .await;
        assert!(
            matches!(
                unified_updated,
                NetworkEvent::SettingsChanged(SettingsChange::Updated { ref path })
                    if path.as_str() == path_string
            ),
            "expected the exact unified Updated event, got {unified_updated:?}"
        );
        let updated = bounded(
            "reload the updated profile",
            DBUS_TIMEOUT,
            nm.get_saved_connection(&uuid_string),
        )
        .await
        .expect("failed to reload the updated profile");
        assert_eq!(updated.id, renamed_id);
        assert!(updated.autoconnect);
        assert_eq!(updated.autoconnect_priority, 42);

        bounded(
            "delete the saved profile",
            DBUS_TIMEOUT,
            nm.delete_saved_connection(&uuid_string),
        )
        .await
        .expect("failed to delete the saved profile");
        let removed_event = next_settings_change(&mut events, "the profile Removed event", |change| {
            change_has_path(change, "removed", &path_string)
        })
        .await;
        assert!(
            matches!(removed_event, SettingsChange::Removed { .. }),
            "expected a Removed event, got {removed_event:?}"
        );
        let unified_removed = next_network_event(
            &mut network_events,
            "the unified SettingsChanged(Removed) event",
            |event| {
                matches!(
                    event,
                    NetworkEvent::SettingsChanged(SettingsChange::Removed { path })
                        if path.as_str() == path_string
                )
            },
        )
        .await;
        assert!(
            matches!(
                unified_removed,
                NetworkEvent::SettingsChanged(SettingsChange::Removed { ref path })
                    if path.as_str() == path_string
            ),
            "expected the exact unified Removed event, got {unified_removed:?}"
        );

        let ids = bounded(
            "list profiles after deletion",
            DBUS_TIMEOUT,
            nm.list_saved_connection_ids(),
        )
        .await
        .expect("failed to list profiles after deletion");
        assert!(!ids.iter().any(|candidate| candidate == &renamed_id));

        let error = bounded(
            "load a deleted profile",
            DBUS_TIMEOUT,
            nm.get_saved_connection(&uuid_string),
        )
        .await
        .expect_err("loading a deleted profile must fail");
        assert!(
            matches!(error, ConnectionError::SavedConnectionNotFound(ref missing) if missing == &uuid_string),
            "expected SavedConnectionNotFound for {uuid_string}, got {error:?}"
        );
    })
    .catch_unwind()
    .await;

    let cleanup_failures = cleanup_saved_profile(&nm, &uuid_string).await;
    finish_after_cleanup(outcome, cleanup_failures);
}

/// Imports a dual-stack wg-quick file and reads the profile back from
/// NetworkManager.
///
/// The unit tests only see the settings map the builder produces. This is
/// the check that NetworkManager accepts a WireGuard profile with a manual
/// address in both families and stores what the file described.
#[tokio::test]
#[serial]
#[ignore = "requires NMRS_REQUIRE_NETWORKMANAGER=1 and an isolated NetworkManager"]
async fn networkmanager_wireguard_conf_import_round_trip() {
    let nm = network_manager().await;

    let id = format!("nmrs-conf-{}", Uuid::new_v4());
    let uuid = Uuid::new_v4();
    let uuid_string = uuid.to_string();
    let dir = std::env::temp_dir().join(format!("nmrs-integration-{id}"));
    let conf_path = dir.join(format!("{id}.conf"));
    std::fs::create_dir_all(&dir).expect("failed to create the .conf directory");
    std::fs::write(
        &conf_path,
        "# full tunnel, as a provider exports it\n\
         [Interface]\n\
         PrivateKey = YBk6X3pP8KjKz7+HFWzVHNqL3qTZq8hX9VxFQJ4zVmM=\n\
         Address = 10.205.0.2/32, fd00:205::2/128\n\
         DNS = 10.205.0.53, corp.example.com\n\
         MTU = 1380\n\
         PostUp = true\n\
         \n\
         [Peer]\n\
         PublicKey = HIgo9xNzJMWLKAShlKl6/bUT1VI9Q0SDBXGtLXkPFXc=\n\
         PresharedKey = AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=\n\
         Endpoint = 192.0.2.1:51820\n\
         AllowedIPs = 0.0.0.0/0, ::/0\n\
         PersistentKeepalive = 25\n",
    )
    .expect("failed to write the .conf file");

    let outcome = AssertUnwindSafe(async {
        let settings = WireGuardBuilder::from_conf_file(&conf_path)
            .expect("the integration .conf must parse")
            .uuid(uuid)
            .autoconnect(false)
            .build()
            .expect("the imported WireGuard profile must be valid");

        let path = bounded(
            "add the imported WireGuard profile",
            DBUS_TIMEOUT,
            nm.add_connection(settings),
        )
        .await
        .expect("NetworkManager rejected the imported WireGuard profile");

        let profile = bounded(
            "decode the imported WireGuard profile",
            DBUS_TIMEOUT,
            nm.get_saved_connection(&uuid_string),
        )
        .await
        .expect("failed to load the imported WireGuard profile");
        assert_eq!(profile.path, path);
        assert_eq!(profile.id, id, "the profile is named after the file");
        assert_eq!(profile.connection_type, "wireguard");

        let ipv4 = profile.ipv4.expect("expected an ipv4 section");
        assert_eq!(ipv4.method, nmrs::models::IpMethod::Manual);
        assert_eq!(
            ipv4.addresses,
            vec![nmrs::models::IpAddress::new(
                Ipv4Addr::new(10, 205, 0, 2),
                32
            )]
        );
        assert_eq!(
            ipv4.dns,
            vec![Ipv4Addr::new(10, 205, 0, 53)],
            "the search domain in DNS must not reach the profile"
        );

        let ipv6 = profile.ipv6.expect("expected an ipv6 section");
        assert_eq!(
            ipv6.method,
            nmrs::models::IpMethod::Manual,
            "a dual-stack file must not import as IPv4-only"
        );
        assert_eq!(
            ipv6.addresses,
            vec![nmrs::models::IpAddress::new(
                "fd00:205::2"
                    .parse::<std::net::Ipv6Addr>()
                    .expect("valid IPv6 literal"),
                128
            )]
        );

        match profile.summary {
            SettingsSummary::WireGuard {
                mtu,
                peer_count,
                first_peer_endpoint,
                ..
            } => {
                assert_eq!(mtu, Some(1380));
                assert_eq!(peer_count, 1);
                assert_eq!(first_peer_endpoint.as_deref(), Some("192.0.2.1:51820"));
            }
            other => panic!("expected a WireGuard settings summary, got {other:?}"),
        }
    })
    .catch_unwind()
    .await;

    let mut cleanup_failures = cleanup_saved_profile(&nm, &uuid_string).await;
    if let Err(error) = std::fs::remove_dir_all(&dir) {
        cleanup_failures.push(format!("remove {}: {error}", dir.display()));
    }
    finish_after_cleanup(outcome, cleanup_failures);
}

/// Exercises `SettingsPatch::remove` against a real NetworkManager profile,
/// including NetworkManager's legacy `addresses` fallback and
/// `interface-name` clearing.
#[tokio::test]
#[serial]
#[ignore = "requires NMRS_REQUIRE_NETWORKMANAGER=1 and an isolated NetworkManager"]
async fn networkmanager_settings_patch_removal() {
    let nm = network_manager().await;
    let id = format!("nmrs-removal-{}", Uuid::new_v4());
    let uuid = Uuid::new_v4();
    let uuid_string = uuid.to_string();
    let outcome = AssertUnwindSafe(async {
        let settings = ConnectionBuilder::new("802-3-ethernet", id.clone())
            .uuid(uuid)
            .autoconnect(false)
            .ipv4_manual(vec![IpConfig::new("192.0.2.10", 24)])
            .ipv4_gateway(Ipv4Addr::new(192, 0, 2, 1))
            .ipv4_dns(vec![Ipv4Addr::new(192, 0, 2, 53)])
            .ipv6_auto()
            .build();
        bounded(
            "add the removal test profile",
            DBUS_TIMEOUT,
            nm.add_connection(settings),
        )
        .await
        .expect("NetworkManager rejected the removal test profile");

        let before = bounded(
            "decode the removal test profile",
            DBUS_TIMEOUT,
            nm.get_saved_connection(&uuid_string),
        )
        .await
        .expect("failed to decode the removal test profile");
        let before_ipv4 = before.ipv4.expect("expected an ipv4 section");
        assert_eq!(before_ipv4.method, nmrs::models::IpMethod::Manual);
        assert_eq!(
            before_ipv4.addresses,
            vec![nmrs::models::IpAddress::new(
                Ipv4Addr::new(192, 0, 2, 10),
                24
            )]
        );
        assert_eq!(before_ipv4.dns, vec![Ipv4Addr::new(192, 0, 2, 53)]);
        let before_raw = bounded(
            "load the raw removal test profile",
            DBUS_TIMEOUT,
            nm.get_saved_connection_raw(&uuid_string),
        )
        .await
        .expect("failed to load the raw removal test profile");
        assert!(before_raw["ipv4"].contains_key("address-data"));
        assert!(
            before_raw["ipv4"].contains_key("addresses"),
            "this NetworkManager did not expose the legacy addresses fallback"
        );

        let mut patch = SettingsPatch::default();
        patch.raw_overlay = Some(HashMap::from([(
            "ipv4".to_string(),
            HashMap::from([("method".to_string(), OwnedValue::from(Str::from("auto")))]),
        )]));
        patch.remove = vec![
            ("ipv4".to_string(), "address-data".to_string()),
            ("ipv4".to_string(), "gateway".to_string()),
            ("ipv4".to_string(), "dns".to_string()),
        ];
        bounded(
            "remove static IPv4 settings from the saved profile",
            DBUS_TIMEOUT,
            nm.update_saved_connection(&uuid_string, patch),
        )
        .await
        .expect("failed to remove static IPv4 settings from the saved profile");

        let reverted_raw = bounded(
            "reload the raw reverted profile",
            DBUS_TIMEOUT,
            nm.get_saved_connection_raw(&uuid_string),
        )
        .await
        .expect("failed to reload the raw reverted profile");
        let reverted_ipv4_raw = reverted_raw
            .get("ipv4")
            .expect("the reverted profile lost its ipv4 section");
        let legacy_addresses = reverted_ipv4_raw
            .get("addresses")
            .map(|value| {
                Vec::<Vec<u32>>::try_from(value.try_clone().expect("clonable addresses"))
                    .expect("legacy addresses must be an array of arrays")
            })
            .unwrap_or_default();
        assert!(
            legacy_addresses.is_empty(),
            "removing address-data left NetworkManager's legacy addresses fallback behind: {legacy_addresses:?}"
        );
        let legacy_dns = reverted_ipv4_raw
            .get("dns")
            .map(|value| {
                Vec::<u32>::try_from(value.try_clone().expect("clonable dns"))
                    .expect("legacy dns must be an array of u32")
            })
            .unwrap_or_default();
        assert!(
            legacy_dns.is_empty(),
            "removing dns left NetworkManager's legacy dns representation behind: {legacy_dns:?}"
        );
        assert!(!reverted_ipv4_raw.contains_key("gateway"));

        let reverted = bounded(
            "reload the reverted profile",
            DBUS_TIMEOUT,
            nm.get_saved_connection(&uuid_string),
        )
        .await
        .expect("failed to reload the reverted profile");
        let reverted_ipv4 = reverted
            .ipv4
            .expect("expected an ipv4 section after removal");
        assert_eq!(reverted_ipv4.method, nmrs::models::IpMethod::Auto);
        assert!(reverted_ipv4.addresses.is_empty());
        assert!(reverted_ipv4.dns.is_empty());

        let mut patch = SettingsPatch::default();
        patch.interface_name = Some(Some("nmrs-removal0".to_string()));
        bounded(
            "set the profile interface name",
            DBUS_TIMEOUT,
            nm.update_saved_connection(&uuid_string, patch),
        )
        .await
        .expect("failed to set the profile interface name");
        let named = bounded(
            "reload the named profile",
            DBUS_TIMEOUT,
            nm.get_saved_connection(&uuid_string),
        )
        .await
        .expect("failed to reload the named profile");
        assert_eq!(named.interface_name.as_deref(), Some("nmrs-removal0"));

        let mut patch = SettingsPatch::default();
        patch.interface_name = Some(None);
        bounded(
            "clear the profile interface name",
            DBUS_TIMEOUT,
            nm.update_saved_connection(&uuid_string, patch),
        )
        .await
        .expect("failed to clear the profile interface name");
        let cleared = bounded(
            "reload the profile after clearing its interface name",
            DBUS_TIMEOUT,
            nm.get_saved_connection(&uuid_string),
        )
        .await
        .expect("failed to reload the profile after clearing its interface name");
        assert!(cleared.interface_name.is_none());

        let mut patch = SettingsPatch::default();
        patch.remove = vec![("connection".to_string(), "uuid".to_string())];
        let error = bounded(
            "reject removing the profile UUID",
            DBUS_TIMEOUT,
            nm.update_saved_connection(&uuid_string, patch),
        )
        .await
        .expect_err("removing connection.uuid must fail");
        assert!(
            matches!(
                error,
                ConnectionError::InvalidInput { ref field, .. }
                    if field == "SettingsPatch::remove"
            ),
            "expected InvalidInput for a protected removal, got {error:?}"
        );

        bounded(
            "delete the removal test profile",
            DBUS_TIMEOUT,
            nm.delete_saved_connection(&uuid_string),
        )
        .await
        .expect("failed to delete the removal test profile");
    })
    .catch_unwind()
    .await;

    let cleanup_failures = cleanup_saved_profile(&nm, &uuid_string).await;
    finish_after_cleanup(outcome, cleanup_failures);
}

type RawProfile = HashMap<String, HashMap<String, OwnedValue>>;

/// Fails unless `patch` would leave the profile as NetworkManager has it.
fn assert_empty_patch(patch: &SettingsPatch) {
    assert!(
        patch.raw_overlay.is_none(),
        "an untouched profile produced an overlay: {:?}",
        patch.raw_overlay
    );
    assert!(
        patch.remove.is_empty(),
        "an untouched profile produced removals: {:?}",
        patch.remove
    );
}

/// Fails unless the keys in `edited` are the whole difference between two
/// `GetSettings` results of one profile. Each of them has to differ, and no
/// other key may differ, appear or disappear.
fn assert_only_edited(before: &RawProfile, after: &RawProfile, edited: &[(&str, &str)]) {
    for (section, key) in edited {
        assert_ne!(
            before.get(*section).and_then(|keys| keys.get(*key)),
            after.get(*section).and_then(|keys| keys.get(*key)),
            "the edit left {section}.{key} as it was"
        );
    }
    for (section, keys) in before {
        let saved = after
            .get(section)
            .unwrap_or_else(|| panic!("the edit removed the {section} section"));
        for (key, value) in keys {
            if !edited.contains(&(section.as_str(), key.as_str())) {
                assert_eq!(
                    saved.get(key),
                    Some(value),
                    "the edit changed {section}.{key}"
                );
            }
        }
    }
    for (section, keys) in after {
        for key in keys.keys() {
            assert!(
                edited.contains(&(section.as_str(), key.as_str()))
                    || before
                        .get(section)
                        .is_some_and(|keys| keys.contains_key(key)),
                "the edit added {section}.{key}"
            );
        }
    }
}

/// Loads a saved profile as `T`, applies `edit` and saves the patch.
///
/// The profile has to give an empty patch as loaded and again once reloaded,
/// and the save has to change the keys in `edited` and no others. Returns the
/// profile as it was saved and as NetworkManager returned it afterwards.
async fn typed_edit_round_trip<T: TypedSettings>(
    nm: &NetworkManager,
    uuid: &str,
    edited: &[(&str, &str)],
    edit: impl FnOnce(&mut T),
) -> (T, T) {
    let mut profile: T = bounded(
        "load the profile as typed settings",
        DBUS_TIMEOUT,
        nm.settings(uuid),
    )
    .await
    .expect("failed to load the profile as typed settings");
    assert_empty_patch(
        &profile
            .to_patch()
            .expect("failed to build a patch for the untouched profile"),
    );
    let before = bounded(
        "load the raw profile before the edit",
        DBUS_TIMEOUT,
        nm.get_saved_connection_raw(uuid),
    )
    .await
    .expect("failed to load the raw profile before the edit");

    edit(&mut profile);
    let patch = profile
        .to_patch()
        .expect("failed to build a patch for the edited profile");
    bounded(
        "save the edited profile",
        DBUS_TIMEOUT,
        nm.update_saved_connection(uuid, patch),
    )
    .await
    .expect("failed to save the edited profile");

    let after = bounded(
        "load the raw profile after the edit",
        DBUS_TIMEOUT,
        nm.get_saved_connection_raw(uuid),
    )
    .await
    .expect("failed to load the raw profile after the edit");
    assert_only_edited(&before, &after, edited);

    let reloaded: T = bounded(
        "reload the edited profile as typed settings",
        DBUS_TIMEOUT,
        nm.settings(uuid),
    )
    .await
    .expect("failed to reload the edited profile as typed settings");
    assert_empty_patch(
        &reloaded
            .to_patch()
            .expect("failed to build a patch for the reloaded profile"),
    );
    (profile, reloaded)
}

/// The private key and each peer's preshared key, by public key, that
/// NetworkManager stores for the WireGuard profile at `path`. `GetSettings`
/// leaves secrets out, so an edit that lost one would otherwise go unseen.
async fn wireguard_secrets(
    nm: &NetworkManager,
    path: &OwnedObjectPath,
) -> (Option<String>, HashMap<String, Option<String>>) {
    let string_at = |keys: &HashMap<String, OwnedValue>, key: &str| {
        keys.get(key).map(|value| {
            String::try_from(value.try_clone().expect("clonable secret"))
                .unwrap_or_else(|error| panic!("{key} must be a string: {error}"))
        })
    };

    let secrets = bounded("read the stored WireGuard secrets", DBUS_TIMEOUT, async {
        let profile = nmrs::raw::zbus::Proxy::new(
            nm.dbus_connection(),
            "org.freedesktop.NetworkManager",
            path.clone(),
            "org.freedesktop.NetworkManager.Settings.Connection",
        )
        .await
        .expect("failed to create the saved-profile D-Bus proxy");
        profile
            .call_method("GetSecrets", &("wireguard",))
            .await
            .expect("GetSecrets failed for the WireGuard profile")
            .body()
            .deserialize::<RawProfile>()
            .expect("NetworkManager returned a malformed GetSecrets reply")
    })
    .await;
    let Some(section) = secrets.get("wireguard") else {
        return (None, HashMap::new());
    };

    let peers = section
        .get("peers")
        .map(|value| {
            Vec::<HashMap<String, OwnedValue>>::try_from(
                value.try_clone().expect("clonable peer secrets"),
            )
            .expect("peer secrets must be an array of dictionaries")
        })
        .unwrap_or_default();
    let preshared_keys = peers
        .iter()
        .map(|peer| {
            let public_key =
                string_at(peer, "public-key").expect("a peer's secrets name its public key");
            (public_key, string_at(peer, "preshared-key"))
        })
        .collect();
    (string_at(section, "private-key"), preshared_keys)
}

/// Loads a saved profile as typed settings, edits it, saves the patch, and
/// reads the profile back.
///
/// The unit tests stop at the patch. This is the check that NetworkManager
/// applies it: a changed address and gateway have to win over the legacy
/// `addresses` the daemon returns next to `address-data`, a cleared gateway
/// has to be gone, and every key the edit did not touch has to be as it was.
#[tokio::test]
#[serial]
#[ignore = "requires NMRS_REQUIRE_NETWORKMANAGER=1 and an isolated NetworkManager"]
async fn networkmanager_typed_settings_edit_round_trip() {
    /// The keys the first edit is allowed to change. `addresses` is the
    /// daemon's own copy of `address-data`.
    const EDITED: [(&str, &str); 5] = [
        ("ipv4", "address-data"),
        ("ipv4", "addresses"),
        ("ipv4", "gateway"),
        ("802-3-ethernet", "mtu"),
        ("802-3-ethernet", "mac-address-blacklist"),
    ];

    let nm = network_manager().await;
    let id = format!("nmrs-typed-{}", Uuid::new_v4());
    let uuid = Uuid::new_v4();
    let uuid_string = uuid.to_string();
    let outcome = AssertUnwindSafe(async {
        let settings = ConnectionBuilder::new("802-3-ethernet", id.clone())
            .uuid(uuid)
            .autoconnect(false)
            .ipv4_manual(vec![IpConfig::new("192.0.2.10", 24)])
            .ipv4_gateway(Ipv4Addr::new(192, 0, 2, 1))
            .ipv4_dns(vec![Ipv4Addr::new(192, 0, 2, 53)])
            .ipv6_auto()
            .build();
        bounded(
            "add the typed settings test profile",
            DBUS_TIMEOUT,
            nm.add_connection(settings),
        )
        .await
        .expect("NetworkManager rejected the typed settings test profile");

        let mut wired: EthernetSettings = bounded(
            "load the profile as typed settings",
            DBUS_TIMEOUT,
            nm.settings(&uuid_string),
        )
        .await
        .expect("failed to load the profile as typed settings");
        assert_eq!(wired.connection.uuid, uuid);
        assert_eq!(wired.connection.id, id);
        assert!(!wired.connection.autoconnect);
        let ipv4 = wired.ipv4.as_ref().expect("expected an ipv4 section");
        assert_eq!(ipv4.method, nmrs::models::IpMethod::Manual);
        assert_eq!(ipv4.address_data.len(), 1);
        assert_eq!(ipv4.address_data[0].address, Ipv4Addr::new(192, 0, 2, 10));
        assert_eq!(ipv4.address_data[0].prefix, 24);
        assert_eq!(ipv4.gateway.as_deref(), Some("192.0.2.1"));
        assert_eq!(ipv4.dns_data, ["192.0.2.53"]);

        assert_empty_patch(
            &wired
                .to_patch()
                .expect("failed to build a patch for the untouched profile"),
        );

        let before = bounded(
            "load the raw profile before the edit",
            DBUS_TIMEOUT,
            nm.get_saved_connection_raw(&uuid_string),
        )
        .await
        .expect("failed to load the raw profile before the edit");
        assert!(
            before["ipv4"].contains_key("addresses"),
            "this NetworkManager did not expose the legacy addresses fallback"
        );

        let ipv4 = wired.ipv4.as_mut().expect("expected an ipv4 section");
        ipv4.address_data[0].address = Ipv4Addr::new(192, 0, 2, 20);
        ipv4.gateway = Some("192.0.2.254".into());
        wired.ethernet.mtu = 1400;
        wired.ethernet.mac_address_blacklist = vec!["00:11:22:33:44:55".into()];
        let patch = wired
            .to_patch()
            .expect("failed to build a patch for the edited profile");
        bounded(
            "save the edited profile",
            DBUS_TIMEOUT,
            nm.update_saved_connection(&uuid_string, patch),
        )
        .await
        .expect("failed to save the edited profile");

        let mut edited: EthernetSettings = bounded(
            "reload the edited profile as typed settings",
            DBUS_TIMEOUT,
            nm.settings(&uuid_string),
        )
        .await
        .expect("failed to reload the edited profile as typed settings");
        let edited_ipv4 = edited.ipv4.as_ref().expect("expected an ipv4 section");
        assert_eq!(
            edited_ipv4.address_data[0].address,
            Ipv4Addr::new(192, 0, 2, 20)
        );
        assert_eq!(edited_ipv4.gateway.as_deref(), Some("192.0.2.254"));
        assert_eq!(edited_ipv4.dns_data, ["192.0.2.53"]);
        assert_eq!(edited.ethernet.mtu, 1400);
        assert_eq!(edited.ethernet.mac_address_blacklist, ["00:11:22:33:44:55"]);

        let decoded = bounded(
            "decode the edited profile",
            DBUS_TIMEOUT,
            nm.get_saved_connection(&uuid_string),
        )
        .await
        .expect("failed to decode the edited profile");
        let decoded_ipv4 = decoded.ipv4.expect("expected an ipv4 section");
        assert_eq!(
            decoded_ipv4.addresses,
            vec![nmrs::models::IpAddress::new(
                Ipv4Addr::new(192, 0, 2, 20),
                24
            )]
        );
        assert_eq!(decoded_ipv4.gateway, Some(Ipv4Addr::new(192, 0, 2, 254)));

        let after = bounded(
            "load the raw profile after the edit",
            DBUS_TIMEOUT,
            nm.get_saved_connection_raw(&uuid_string),
        )
        .await
        .expect("failed to load the raw profile after the edit");
        assert_only_edited(&before, &after, &EDITED);

        let ipv4 = edited.ipv4.as_mut().expect("expected an ipv4 section");
        ipv4.method = nmrs::models::IpMethod::Auto;
        ipv4.address_data.clear();
        ipv4.gateway = None;
        ipv4.dns_data.clear();
        let patch = edited
            .to_patch()
            .expect("failed to build a patch that clears the static settings");
        bounded(
            "save the profile without its static IPv4 settings",
            DBUS_TIMEOUT,
            nm.update_saved_connection(&uuid_string, patch),
        )
        .await
        .expect("failed to save the profile without its static IPv4 settings");

        let cleared = bounded(
            "decode the cleared profile",
            DBUS_TIMEOUT,
            nm.get_saved_connection(&uuid_string),
        )
        .await
        .expect("failed to decode the cleared profile");
        let cleared_ipv4 = cleared
            .ipv4
            .expect("expected an ipv4 section after clearing");
        assert_eq!(cleared_ipv4.method, nmrs::models::IpMethod::Auto);
        assert!(cleared_ipv4.addresses.is_empty());
        assert_eq!(cleared_ipv4.gateway, None);
        assert!(cleared_ipv4.dns.is_empty());

        bounded(
            "delete the typed settings test profile",
            DBUS_TIMEOUT,
            nm.delete_saved_connection(&uuid_string),
        )
        .await
        .expect("failed to delete the typed settings test profile");
    })
    .catch_unwind()
    .await;

    let cleanup_failures = cleanup_saved_profile(&nm, &uuid_string).await;
    finish_after_cleanup(outcome, cleanup_failures);
}

/// A WireGuard profile loads as [`WireGuardSettings`] from what the daemon
/// returns, and an edit that rewrites the peer list saves without touching
/// the rest of the profile. The private key and the preshared key are not
/// part of what was loaded, and have to be stored still.
#[tokio::test]
#[serial]
#[ignore = "requires NMRS_REQUIRE_NETWORKMANAGER=1 and an isolated NetworkManager"]
async fn networkmanager_typed_wireguard_settings_round_trip() {
    const PRIVATE_KEY: &str = "YBk6X3pP8KjKz7+HFWzVHNqL3qTZq8hX9VxFQJ4zVmM=";
    const PRESHARED_KEY: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";
    const FIRST_PEER: &str = "HIgo9xNzJMWLKAShlKl6/bUT1VI9Q0SDBXGtLXkPFXc=";
    const SECOND_PEER: &str = "ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8=";
    const EDITED: [(&str, &str); 3] = [
        ("wireguard", "listen-port"),
        ("wireguard", "peer-routes"),
        ("wireguard", "peers"),
    ];

    let nm = network_manager().await;
    let id = format!("nmrs-typed-wg-{}", Uuid::new_v4());
    let uuid = Uuid::new_v4();
    let uuid_string = uuid.to_string();
    let outcome = AssertUnwindSafe(async {
        let settings = WireGuardBuilder::new(&id)
            .private_key(PRIVATE_KEY)
            .address("10.206.0.2/24")
            .add_peer(
                WireGuardPeer::new(FIRST_PEER, "192.0.2.1:51820", vec!["10.207.0.0/16".into()])
                    .with_preshared_key(PRESHARED_KEY),
            )
            .mtu(1380)
            .uuid(uuid)
            .autoconnect(false)
            .build()
            .expect("the typed settings WireGuard profile must be valid");
        let path = bounded(
            "add the typed settings WireGuard profile",
            DBUS_TIMEOUT,
            nm.add_connection(settings),
        )
        .await
        .expect("NetworkManager rejected the typed settings WireGuard profile");

        let (private_key, preshared_keys) = wireguard_secrets(&nm, &path).await;
        assert_eq!(private_key.as_deref(), Some(PRIVATE_KEY));
        assert_eq!(
            preshared_keys.get(FIRST_PEER),
            Some(&Some(PRESHARED_KEY.to_string()))
        );

        let (saved, reloaded) = typed_edit_round_trip(
            &nm,
            &uuid_string,
            &EDITED,
            |profile: &mut WireGuardSettings| {
                assert_eq!(profile.connection.uuid, uuid);
                assert_eq!(profile.wireguard.mtu, 1380);
                assert_eq!(profile.wireguard.private_key, None);
                assert_eq!(profile.wireguard.peers.len(), 1);
                let peer = &mut profile.wireguard.peers[0];
                assert_eq!(peer.public_key, FIRST_PEER);
                assert_eq!(peer.endpoint.as_deref(), Some("192.0.2.1:51820"));
                assert_eq!(peer.allowed_ips, ["10.207.0.0/16"]);
                assert_eq!(peer.preshared_key, None);

                peer.persistent_keepalive = Some(25);
                let mut second = WireGuardPeerEntry::new(SECOND_PEER);
                second.allowed_ips = vec!["10.208.0.0/16".into()];
                profile.wireguard.peers.push(second);
                profile.wireguard.listen_port = 51821;
                profile.wireguard.peer_routes = false;
            },
        )
        .await;
        assert_eq!(reloaded.wireguard.peers, saved.wireguard.peers);
        assert_eq!(reloaded.wireguard.peers.len(), 2);
        assert_eq!(reloaded.wireguard.peers[0].persistent_keepalive, Some(25));
        assert_eq!(reloaded.wireguard.listen_port, 51821);
        assert!(!reloaded.wireguard.peer_routes);
        assert_eq!(reloaded.wireguard.mtu, 1380);

        let (private_key, preshared_keys) = wireguard_secrets(&nm, &path).await;
        assert_eq!(
            private_key.as_deref(),
            Some(PRIVATE_KEY),
            "the edit lost the private key"
        );
        assert_eq!(
            preshared_keys.get(FIRST_PEER),
            Some(&Some(PRESHARED_KEY.to_string())),
            "rewriting the peer list lost the preshared key"
        );
    })
    .catch_unwind()
    .await;

    let cleanup_failures = cleanup_saved_profile(&nm, &uuid_string).await;
    finish_after_cleanup(outcome, cleanup_failures);
}

/// A WireGuard profile loaded with its secrets carries the private key and
/// each peer's preshared key, and changing the private key keeps the
/// preshared key: an update with any secret replaces all of them.
#[tokio::test]
#[serial]
#[ignore = "requires NMRS_REQUIRE_NETWORKMANAGER=1 and an isolated NetworkManager"]
async fn networkmanager_typed_settings_with_secrets_round_trip() {
    const PRIVATE_KEY: &str = "YBk6X3pP8KjKz7+HFWzVHNqL3qTZq8hX9VxFQJ4zVmM=";
    const NEW_PRIVATE_KEY: &str = "QEFCQ0RFRkdISUpLTE1OT1BRUlNUVVZXWFlaW1xdXl8=";
    const PRESHARED_KEY: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";
    const PEER: &str = "HIgo9xNzJMWLKAShlKl6/bUT1VI9Q0SDBXGtLXkPFXc=";

    let nm = network_manager().await;
    let id = format!("nmrs-typed-secrets-{}", Uuid::new_v4());
    let uuid = Uuid::new_v4();
    let uuid_string = uuid.to_string();
    let outcome = AssertUnwindSafe(async {
        let settings = WireGuardBuilder::new(&id)
            .private_key(PRIVATE_KEY)
            .address("10.206.0.2/24")
            .add_peer(
                WireGuardPeer::new(PEER, "192.0.2.1:51820", vec!["10.207.0.0/16".into()])
                    .with_preshared_key(PRESHARED_KEY),
            )
            .uuid(uuid)
            .autoconnect(false)
            .build()
            .expect("the WireGuard profile with secrets must be valid");
        let path = bounded(
            "add the WireGuard profile with secrets",
            DBUS_TIMEOUT,
            nm.add_connection(settings),
        )
        .await
        .expect("NetworkManager rejected the WireGuard profile with secrets");

        let secrets = bounded(
            "read the WireGuard secrets",
            DBUS_TIMEOUT,
            nm.get_saved_connection_secrets(&uuid_string, "wireguard"),
        )
        .await
        .expect("failed to read the WireGuard secrets");
        assert!(
            secrets
                .get("wireguard")
                .is_some_and(|keys| keys.contains_key("private-key")),
            "GetSecrets returned no private key: {secrets:?}"
        );

        let mut profile: WireGuardSettings = bounded(
            "load the profile with its secrets",
            DBUS_TIMEOUT,
            nm.settings_with_secrets(&uuid_string),
        )
        .await
        .expect("failed to load the profile with its secrets");
        assert_eq!(profile.wireguard.private_key.as_deref(), Some(PRIVATE_KEY));
        assert_eq!(profile.wireguard.peers.len(), 1);
        let peer = &profile.wireguard.peers[0];
        assert_eq!(peer.preshared_key.as_deref(), Some(PRESHARED_KEY));
        assert_eq!(
            peer.endpoint.as_deref(),
            Some("192.0.2.1:51820"),
            "merging the peer secrets lost the endpoint"
        );
        assert_empty_patch(
            &profile
                .to_patch()
                .expect("failed to build a patch for the untouched profile"),
        );

        profile.wireguard.private_key = Some(NEW_PRIVATE_KEY.into());
        let patch = profile
            .to_patch()
            .expect("failed to build a patch for the edited profile");
        bounded(
            "save the new private key",
            DBUS_TIMEOUT,
            nm.update_saved_connection(&uuid_string, patch),
        )
        .await
        .expect("failed to save the new private key");

        let (private_key, preshared_keys) = wireguard_secrets(&nm, &path).await;
        assert_eq!(private_key.as_deref(), Some(NEW_PRIVATE_KEY));
        assert_eq!(
            preshared_keys.get(PEER),
            Some(&Some(PRESHARED_KEY.to_string())),
            "changing the private key lost the preshared key"
        );
    })
    .catch_unwind()
    .await;

    let cleanup_failures = cleanup_saved_profile(&nm, &uuid_string).await;
    finish_after_cleanup(outcome, cleanup_failures);
}

/// A WPA-EAP profile loads with its 802.1X password although
/// `GetSecrets` fails with `NoSecrets` for its wireless-security setting.
#[tokio::test]
#[serial]
#[ignore = "requires NMRS_REQUIRE_NETWORKMANAGER=1 and an isolated NetworkManager"]
async fn networkmanager_typed_settings_with_secrets_skips_settings_without_secrets() {
    const PASSWORD: &str = "nmrs-eap-password";

    let nm = network_manager().await;
    let ssid = format!("nmrs-eap-{}", Uuid::new_v4());
    let uuid = Uuid::new_v4();
    let uuid_string = uuid.to_string();
    let outcome = AssertUnwindSafe(async {
        let eap = EapOptions::new("user@example.com", PASSWORD)
            .with_system_ca_certs(true)
            .with_domain_suffix_match("example.com")
            .with_method(EapMethod::Peap)
            .with_phase2(Phase2::Mschapv2);
        let mut settings = WifiConnectionBuilder::new(&ssid)
            .try_wpa_eap(eap)
            .expect("the WPA-EAP options must be valid")
            .autoconnect(false)
            .build();
        settings
            .entry("connection")
            .or_default()
            .insert("uuid", Value::from(uuid_string.clone()));
        bounded(
            "add the WPA-EAP profile",
            DBUS_TIMEOUT,
            nm.add_connection(settings),
        )
        .await
        .expect("NetworkManager rejected the WPA-EAP profile");

        let wifi: WiFiSettings = bounded(
            "load the WPA-EAP profile with its secrets",
            DBUS_TIMEOUT,
            nm.settings_with_secrets(&uuid_string),
        )
        .await
        .expect("a setting without secrets must not fail the load");
        let ieee_auth = wifi.ieee_auth.expect("the profile has an 802-1x setting");
        assert_eq!(ieee_auth.password.as_deref(), Some(PASSWORD));
        assert_eq!(wifi.wifi_security.and_then(|security| security.psk), None);
    })
    .catch_unwind()
    .await;

    let cleanup_failures = cleanup_saved_profile(&nm, &uuid_string).await;
    finish_after_cleanup(outcome, cleanup_failures);
}

/// A bridge profile loads as [`BridgeSettings`] from what the daemon returns,
/// and an edit that sets options, clears one and adds a VLAN range saves
/// without touching the rest of the profile.
#[tokio::test]
#[serial]
#[ignore = "requires NMRS_REQUIRE_NETWORKMANAGER=1 and an isolated NetworkManager"]
async fn networkmanager_typed_bridge_settings_round_trip() {
    const EDITED: [(&str, &str); 4] = [
        ("bridge", "stp"),
        ("bridge", "ageing-time"),
        ("bridge", "priority"),
        ("bridge", "vlans"),
    ];

    let nm = network_manager().await;
    let uuid = Uuid::new_v4();
    let uuid_string = uuid.to_string();
    let outcome = AssertUnwindSafe(async {
        let settings = BridgeBuilder::new("nmrs-tbr0")
            .priority(4096)
            .forward_delay(4)
            .uuid(uuid)
            .autoconnect(false)
            .build()
            .expect("valid bridge");
        bounded(
            "add the typed settings bridge profile",
            DBUS_TIMEOUT,
            nm.add_connection(settings),
        )
        .await
        .expect("NetworkManager rejected the typed settings bridge profile");

        let (_, reloaded) = typed_edit_round_trip(
            &nm,
            &uuid_string,
            &EDITED,
            |profile: &mut BridgeSettings| {
                assert_eq!(profile.connection.uuid, uuid);
                assert_eq!(
                    profile.connection.interface_name.as_deref(),
                    Some("nmrs-tbr0")
                );
                assert_eq!(profile.bridge.priority, Some(4096));
                assert_eq!(profile.bridge.forward_delay, Some(4));
                assert!(profile.bridge.vlans.is_empty());

                profile.bridge.stp = Some(false);
                profile.bridge.ageing_time = Some(600);
                profile.bridge.priority = None;
                profile.bridge.vlans = vec![BridgeVlan::new(100, 200)];
            },
        )
        .await;
        assert_eq!(reloaded.bridge.stp, Some(false));
        assert_eq!(reloaded.bridge.ageing_time, Some(600));
        assert_eq!(reloaded.bridge.priority, None);
        assert_eq!(reloaded.bridge.vlans, [BridgeVlan::new(100, 200)]);
        assert_eq!(reloaded.bridge.forward_delay, Some(4));
    })
    .catch_unwind()
    .await;

    let cleanup_failures = cleanup_saved_profile(&nm, &uuid_string).await;
    finish_after_cleanup(outcome, cleanup_failures);
}

/// A bond profile loads as [`BondSettings`] from what the daemon returns, and
/// an edit to its options saves without touching the rest of the profile.
#[tokio::test]
#[serial]
#[ignore = "requires NMRS_REQUIRE_NETWORKMANAGER=1 and an isolated NetworkManager"]
async fn networkmanager_typed_bond_settings_round_trip() {
    let option = |profile: &BondSettings, name: &str| profile.bond.options.get(name).cloned();

    let nm = network_manager().await;
    let uuid = Uuid::new_v4();
    let uuid_string = uuid.to_string();
    let outcome = AssertUnwindSafe(async {
        let settings = BondBuilder::new("nmrs-tbond0")
            .mode(BondMode::ActiveBackup)
            .miimon(100)
            .uuid(uuid)
            .autoconnect(false)
            .build()
            .expect("valid bond");
        bounded(
            "add the typed settings bond profile",
            DBUS_TIMEOUT,
            nm.add_connection(settings),
        )
        .await
        .expect("NetworkManager rejected the typed settings bond profile");

        let (saved, reloaded) = typed_edit_round_trip(
            &nm,
            &uuid_string,
            &[("bond", "options")],
            |profile: &mut BondSettings| {
                assert_eq!(profile.connection.uuid, uuid);
                assert_eq!(
                    profile.connection.interface_name.as_deref(),
                    Some("nmrs-tbond0")
                );
                assert_eq!(option(profile, "mode").as_deref(), Some("active-backup"));
                assert_eq!(option(profile, "miimon").as_deref(), Some("100"));

                let options = &mut profile.bond.options;
                options.insert("miimon".into(), "200".into());
                options.insert("updelay".into(), "400".into());
            },
        )
        .await;
        assert_eq!(reloaded.bond.options, saved.bond.options);
        assert_eq!(option(&reloaded, "mode").as_deref(), Some("active-backup"));
        assert_eq!(option(&reloaded, "miimon").as_deref(), Some("200"));
        assert_eq!(option(&reloaded, "updelay").as_deref(), Some("400"));
    })
    .catch_unwind()
    .await;

    let cleanup_failures = cleanup_saved_profile(&nm, &uuid_string).await;
    finish_after_cleanup(outcome, cleanup_failures);
}

/// A VLAN profile loads as [`VlanSettings`] from what the daemon returns, and
/// an edit to its `vlan` and `802-3-ethernet` sections saves without touching
/// the rest of the profile.
#[tokio::test]
#[serial]
#[ignore = "requires NMRS_REQUIRE_NETWORKMANAGER=1 and an isolated NetworkManager"]
async fn networkmanager_typed_vlan_settings_round_trip() {
    const EDITED: [(&str, &str); 4] = [
        ("vlan", "id"),
        ("vlan", "flags"),
        ("vlan", "egress-priority-map"),
        ("802-3-ethernet", "mtu"),
    ];
    // Reorder headers and GVRP.
    const FLAGS: u32 = 0x1 | 0x2;

    let nm = network_manager().await;
    let id = format!("nmrs-typed-vlan-{}", Uuid::new_v4());
    let config = VlanConfig::new("nmrs-vp0", 100)
        .with_connection_name(&id)
        .with_mtu(1400);
    let settings = build_vlan_connection(&config, &ConnectionOptions::new(false))
        .expect("the typed settings VLAN profile must be valid");
    let uuid =
        String::try_from(settings["connection"]["uuid"].clone()).expect("builder uuid is a string");
    let outcome = AssertUnwindSafe(async {
        bounded(
            "add the typed settings VLAN profile",
            DBUS_TIMEOUT,
            nm.add_connection(settings),
        )
        .await
        .expect("NetworkManager rejected the typed settings VLAN profile");

        let (_, reloaded) =
            typed_edit_round_trip(&nm, &uuid, &EDITED, |profile: &mut VlanSettings| {
                assert_eq!(profile.connection.id, id);
                assert_eq!(profile.vlan.parent.as_deref(), Some("nmrs-vp0"));
                assert_eq!(profile.vlan.id, 100);
                // The daemon returns the priority maps even when they are empty.
                assert!(
                    profile
                        .vlan
                        .egress_priority_map
                        .as_deref()
                        .unwrap_or_default()
                        .is_empty()
                );
                let ethernet = profile
                    .ethernet
                    .as_mut()
                    .expect("expected an 802-3-ethernet section");
                assert_eq!(ethernet.mtu, 1400);

                ethernet.mtu = 1300;
                profile.vlan.id = 200;
                profile.vlan.flags = Some(FLAGS);
                profile.vlan.egress_priority_map = Some(vec!["3:5".into()]);
            })
            .await;
        assert_eq!(reloaded.vlan.id, 200);
        assert_eq!(reloaded.vlan.flags, Some(FLAGS));
        assert_eq!(
            reloaded.vlan.egress_priority_map.as_deref(),
            Some(["3:5".to_string()].as_slice())
        );
        assert_eq!(reloaded.vlan.parent.as_deref(), Some("nmrs-vp0"));
        assert_eq!(
            reloaded
                .ethernet
                .as_ref()
                .expect("expected an 802-3-ethernet section")
                .mtu,
            1300
        );
    })
    .catch_unwind()
    .await;

    let cleanup_failures = cleanup_saved_profile(&nm, &uuid).await;
    finish_after_cleanup(outcome, cleanup_failures);
}

/// A bridge and a separate port profile save through `add_connection`
/// without activating anything, and NetworkManager keeps the port's bridge
/// membership with no IP configuration. No bridge device is required.
#[tokio::test]
#[serial]
#[ignore = "requires NMRS_REQUIRE_NETWORKMANAGER=1 and an isolated NetworkManager"]
async fn networkmanager_bridge_and_port_profiles() {
    let nm = network_manager().await;
    let bridge_settings = BridgeBuilder::new("nmrs-br0")
        .autoconnect(false)
        .build()
        .expect("valid bridge");
    let port_settings = BridgePortBuilder::new("nmrs-br0", "nmrs-port0")
        .autoconnect(false)
        .build()
        .expect("valid bridge port");
    let uuid_of = |settings: &HashMap<&str, HashMap<&str, Value<'static>>>| {
        String::try_from(settings["connection"]["uuid"].clone()).expect("builder uuid is a string")
    };
    let bridge_uuid = uuid_of(&bridge_settings);
    let port_uuid = uuid_of(&port_settings);

    let outcome = AssertUnwindSafe(async {
        bounded(
            "save the bridge profile",
            DBUS_TIMEOUT,
            nm.add_connection(bridge_settings),
        )
        .await
        .expect("NetworkManager rejected the bridge profile");
        bounded(
            "save the bridge port profile",
            DBUS_TIMEOUT,
            nm.add_connection(port_settings),
        )
        .await
        .expect("NetworkManager rejected the bridge port profile");

        let port = bounded(
            "reload the bridge port profile",
            DBUS_TIMEOUT,
            nm.get_saved_connection_raw(&port_uuid),
        )
        .await
        .expect("failed to reload the bridge port profile");
        let connection = &port["connection"];
        let string_at = |key: &str| {
            connection
                .get(key)
                .and_then(|value| String::try_from(value.clone()).ok())
        };
        assert_eq!(
            string_at("master")
                .or_else(|| string_at("controller"))
                .as_deref(),
            Some("nmrs-br0"),
            "port lost its bridge controller: {port:?}"
        );
        assert_eq!(
            string_at("slave-type")
                .or_else(|| string_at("port-type"))
                .as_deref(),
            Some("bridge"),
            "port lost its port type: {port:?}"
        );
        assert!(
            !port.contains_key("ipv4") && !port.contains_key("ipv6"),
            "port profile carries IP configuration: {port:?}"
        );
    })
    .catch_unwind()
    .await;

    let mut cleanup_failures = cleanup_saved_profile(&nm, &port_uuid).await;
    cleanup_failures.extend(cleanup_saved_profile(&nm, &bridge_uuid).await);
    finish_after_cleanup(outcome, cleanup_failures);
}

/// A bond and a separate port profile save through `add_connection`
/// without activating anything. NetworkManager keeps the bonding options and
/// the port's bond membership with no IP configuration. No bond device is
/// required.
#[tokio::test]
#[serial]
#[ignore = "requires NMRS_REQUIRE_NETWORKMANAGER=1 and an isolated NetworkManager"]
async fn networkmanager_bond_and_port_profiles() {
    let nm = network_manager().await;
    let bond_settings = BondBuilder::new("nmrs-bond0")
        .mode(BondMode::ActiveBackup)
        .miimon(100)
        .autoconnect(false)
        .build()
        .expect("valid bond");
    let port_settings = BondPortBuilder::new("nmrs-bond0", "nmrs-bport0")
        .autoconnect(false)
        .build()
        .expect("valid bond port");
    let uuid_of = |settings: &HashMap<&str, HashMap<&str, Value<'static>>>| {
        String::try_from(settings["connection"]["uuid"].clone()).expect("builder uuid is a string")
    };
    let bond_uuid = uuid_of(&bond_settings);
    let port_uuid = uuid_of(&port_settings);

    let outcome = AssertUnwindSafe(async {
        bounded(
            "save the bond profile",
            DBUS_TIMEOUT,
            nm.add_connection(bond_settings),
        )
        .await
        .expect("NetworkManager rejected the bond profile");
        bounded(
            "save the bond port profile",
            DBUS_TIMEOUT,
            nm.add_connection(port_settings),
        )
        .await
        .expect("NetworkManager rejected the bond port profile");

        let bond = bounded(
            "reload the bond profile",
            DBUS_TIMEOUT,
            nm.get_saved_connection_raw(&bond_uuid),
        )
        .await
        .expect("failed to reload the bond profile");
        let options = bond
            .get("bond")
            .and_then(|section| section.get("options"))
            .and_then(|value| value.try_clone().ok())
            .and_then(|value| HashMap::<String, String>::try_from(value).ok())
            .unwrap_or_else(|| panic!("bond profile has no a{{ss}} bond.options: {bond:?}"));
        assert_eq!(
            options.get("mode").map(String::as_str),
            Some("active-backup"),
            "bond lost its mode: {options:?}"
        );
        assert_eq!(
            options.get("miimon").map(String::as_str),
            Some("100"),
            "bond lost miimon: {options:?}"
        );

        let port = bounded(
            "reload the bond port profile",
            DBUS_TIMEOUT,
            nm.get_saved_connection_raw(&port_uuid),
        )
        .await
        .expect("failed to reload the bond port profile");
        let connection = &port["connection"];
        let string_at = |key: &str| {
            connection
                .get(key)
                .and_then(|value| String::try_from(value.clone()).ok())
        };
        assert_eq!(
            string_at("master")
                .or_else(|| string_at("controller"))
                .as_deref(),
            Some("nmrs-bond0"),
            "port lost its bond controller: {port:?}"
        );
        assert_eq!(
            string_at("slave-type")
                .or_else(|| string_at("port-type"))
                .as_deref(),
            Some("bond"),
            "port lost its port type: {port:?}"
        );
        assert!(
            !port.contains_key("ipv4") && !port.contains_key("ipv6"),
            "port profile carries IP configuration: {port:?}"
        );
    })
    .catch_unwind()
    .await;

    let mut cleanup_failures = cleanup_saved_profile(&nm, &port_uuid).await;
    cleanup_failures.extend(cleanup_saved_profile(&nm, &bond_uuid).await);
    finish_after_cleanup(outcome, cleanup_failures);
}

/// Activates a bond with a veth port from the harness and reads it back
/// through `list_bond_devices`: not listed while only saved, then listed with
/// its carrier and port once active.
#[tokio::test]
#[serial]
#[ignore = "requires NMRS_REQUIRE_BOND=1 and the isolated bond harness"]
async fn bond_device_lists_active_bond_and_port() {
    required_capability("NMRS_REQUIRE_BOND");
    let bond_interface = required_env("NMRS_BOND_INTERFACE");
    let port_interface = required_env("NMRS_BOND_PORT_INTERFACE");
    let nm = network_manager().await;

    let mut bond_settings = BondBuilder::new(&bond_interface)
        .mode(BondMode::ActiveBackup)
        .miimon(100)
        .autoconnect(false)
        .build()
        .expect("valid bond");

    for family in ["ipv4", "ipv6"] {
        bond_settings
            .get_mut(family)
            .unwrap_or_else(|| panic!("bond profile has no {family} section"))
            .insert("method", Value::from("disabled"));
    }
    let port_settings = BondPortBuilder::new(&bond_interface, &port_interface)
        .autoconnect(false)
        .build()
        .expect("valid bond port");
    let uuid_of = |settings: &HashMap<&str, HashMap<&str, Value<'static>>>| {
        String::try_from(settings["connection"]["uuid"].clone()).expect("builder uuid is a string")
    };
    let bond_uuid = uuid_of(&bond_settings);
    let port_uuid = uuid_of(&port_settings);

    let outcome = AssertUnwindSafe(async {
        bounded(
            "save the bond profile",
            DBUS_TIMEOUT,
            nm.add_connection(bond_settings),
        )
        .await
        .expect("NetworkManager rejected the bond profile");
        bounded(
            "save the bond port profile",
            DBUS_TIMEOUT,
            nm.add_connection(port_settings),
        )
        .await
        .expect("NetworkManager rejected the bond port profile");

        let bonds = bounded("list inactive bonds", DBUS_TIMEOUT, nm.list_bond_devices())
            .await
            .expect("failed to list bond devices");
        assert!(
            bonds.iter().all(|bond| bond.interface != bond_interface),
            "a saved but inactive bond was listed: {bonds:?}"
        );

        bounded(
            "activate the bond",
            WIFI_TIMEOUT,
            nm.connect_by_uuid(&bond_uuid, ConnectByUuidConfig::default()),
        )
        .await
        .expect("bond activation failed");
        bounded(
            "activate the bond port",
            WIFI_TIMEOUT,
            nm.connect_by_uuid(&port_uuid, ConnectByUuidConfig::default()),
        )
        .await
        .expect("bond port activation failed");

        let bond = bounded(
            "wait for the bond to report its port",
            EVENT_TIMEOUT,
            async {
                loop {
                    let bonds = nm
                        .list_bond_devices()
                        .await
                        .expect("failed to list bond devices");
                    if let Some(bond) = bonds.into_iter().find(|bond| {
                        bond.interface == bond_interface
                            && bond.carrier
                            && bond.ports == [port_interface.as_str()]
                    }) {
                        break bond;
                    }
                    sleep(Duration::from_millis(25)).await;
                }
            },
        )
        .await;
        assert!(!bond.path.is_empty());
        assert!(!bond.hw_address.is_empty());
        assert_eq!(bond.state, DeviceState::Activated);
    })
    .catch_unwind()
    .await;

    let mut cleanup_failures = cleanup_saved_profile(&nm, &port_uuid).await;
    cleanup_failures.extend(cleanup_saved_profile(&nm, &bond_uuid).await);
    finish_after_cleanup(outcome, cleanup_failures);
}

/// Exercises a real NetworkManager-to-agent secret request while activating a
/// native WireGuard VPN, plus registration ownership and cleanup rules.
#[tokio::test]
#[serial]
#[ignore = "requires NMRS_REQUIRE_NETWORKMANAGER=1 and an isolated NetworkManager"]
async fn networkmanager_secret_agent_registration_lifecycle() {
    let nm = network_manager().await;
    let suffix = Uuid::new_v4().simple().to_string();
    let invalid_identifier = format!("com.nmrs:integration.Agent{suffix}");
    let invalid_error = match bounded(
        "reject an invalid secret-agent identifier",
        DBUS_TIMEOUT,
        SecretAgent::builder()
            .with_identifier(&invalid_identifier)
            .register(),
    )
    .await
    {
        Err(error) => error,
        Ok((handle, _requests)) => {
            bounded(
                "unregister unexpectedly accepted invalid agent",
                DBUS_TIMEOUT,
                handle.unregister(),
            )
            .await
            .expect("failed to clean up unexpectedly accepted invalid agent");
            panic!("NetworkManager accepted invalid agent identifier {invalid_identifier:?}");
        }
    };
    assert!(
        matches!(
            invalid_error,
            ConnectionError::AgentRegistration { ref context }
                if context.contains("registering secret agent")
                    && context.contains("InvalidIdentifier")
        ),
        "expected NetworkManager's InvalidIdentifier registration rejection, got {invalid_error:?}"
    );

    let identifier = format!("com.nmrs.integration.Agent{suffix}");
    let (handle, mut requests) = bounded(
        "register the first secret agent",
        DBUS_TIMEOUT,
        SecretAgent::builder()
            .with_identifier(&identifier)
            .register(),
    )
    .await
    .expect("failed to register the first secret agent");
    let mut active_handle = Some(handle);
    let profile_id = format!("nmrs-agent-wireguard-{suffix}");
    let profile_uuid = Uuid::new_v4().to_string();
    let private_key = "YBk6X3pP8KjKz7+HFWzVHNqL3qTZq8hX9VxFQJ4zVmM=";

    let outcome = AssertUnwindSafe(async {
        let duplicate_error = match bounded(
            "reject a duplicate secret-agent identifier",
            DBUS_TIMEOUT,
            SecretAgent::builder()
                .with_identifier(&identifier)
                .register(),
        )
        .await
        {
            Err(error) => error,
            Ok((duplicate, _duplicate_requests)) => {
                bounded(
                    "unregister unexpectedly accepted duplicate agent",
                    DBUS_TIMEOUT,
                    duplicate.unregister(),
                )
                .await
                .expect("failed to clean up unexpectedly accepted duplicate agent");
                panic!("NetworkManager accepted duplicate agent identifier {identifier:?}");
            }
        };
        assert!(
            matches!(duplicate_error, ConnectionError::AgentAlreadyRegistered),
            "expected AgentAlreadyRegistered for duplicate registration, got {duplicate_error:?}"
        );

        let reregister_error = bounded(
            "reject re-registration while the agent is active",
            DBUS_TIMEOUT,
            active_handle
                .as_ref()
                .expect("the primary agent handle disappeared")
                .reregister(),
        )
        .await
        .expect_err("an active secret agent must not re-register");
        assert!(
            matches!(reregister_error, ConnectionError::AgentAlreadyRegistered),
            "expected AgentAlreadyRegistered for active re-registration, got {reregister_error:?}"
        );

        let profile_uuid_value = Uuid::parse_str(&profile_uuid)
            .expect("the generated integration profile UUID must parse");
        let mut settings = WireGuardBuilder::new(&profile_id)
            .private_key(private_key)
            .address("10.207.0.2/24")
            .add_peer(WireGuardPeer::new(
                "HIgo9xNzJMWLKAShlKl6/bUT1VI9Q0SDBXGtLXkPFXc=",
                "192.0.2.1:51820",
                vec!["10.208.0.0/16".into()],
            ))
            .uuid(profile_uuid_value)
            .autoconnect(false)
            .build()
            .expect("the agent-owned WireGuard profile must be valid");
        let wireguard = settings
            .get_mut("wireguard")
            .expect("the WireGuard builder omitted its settings section");
        assert!(
            wireguard.remove("private-key").is_some(),
            "the WireGuard builder omitted its private key"
        );
        wireguard.insert("private-key-flags", Value::from(1u32));

        let profile_path = bounded(
            "add the agent-owned WireGuard profile",
            DBUS_TIMEOUT,
            nm.add_connection(settings),
        )
        .await
        .expect("NetworkManager rejected the agent-owned WireGuard profile");

        let missing_uuid = Uuid::new_v4().to_string();
        let missing_error = bounded(
            "reject activation of a missing VPN UUID",
            DBUS_TIMEOUT,
            #[allow(deprecated)] nm.connect_vpn_by_uuid(&missing_uuid),
        )
        .await
        .expect_err("activation of a missing VPN UUID must fail");
        assert!(
            matches!(missing_error, ConnectionError::VpnNotFound(ref missing) if missing == &missing_uuid),
            "expected VpnNotFound for {missing_uuid}, got {missing_error:?}"
        );

        let get_secrets = async {
            let profile = nmrs::raw::zbus::Proxy::new(
                nm.dbus_connection(),
                "org.freedesktop.NetworkManager",
                profile_path.clone(),
                "org.freedesktop.NetworkManager.Settings.Connection",
            )
            .await
            .expect("failed to create the saved-profile D-Bus proxy");
            let reply = profile
                .call_method("GetSecrets", &("wireguard",))
                .await
                .expect("NetworkManager failed to route GetSecrets to the registered agent");
            reply
                .body()
                .deserialize::<HashMap<String, HashMap<String, OwnedValue>>>()
                .expect("NetworkManager returned a malformed GetSecrets reply")
        };
        let secret_exchange = async {
            let request = bounded(
                "receive NetworkManager's saved-profile GetSecrets request",
                DBUS_TIMEOUT,
                requests.next(),
            )
            .await
            .expect("the secret-agent request stream closed during activation");
            assert_eq!(request.connection_uuid, profile_uuid);
            assert_eq!(request.connection_id, profile_id);
            assert_eq!(request.connection_type, "wireguard");
            assert_eq!(request.connection_path, profile_path);
            assert!(
                matches!(request.setting, SecretSetting::Other(ref name) if name == "wireguard"),
                "expected a wireguard secret request, got {:?}",
                request.setting
            );
            assert_eq!(
                request.flags,
                SecretAgentFlags::USER_REQUESTED,
                "saved-profile GetSecrets used unexpected request flags: {:?}",
                request.flags,
            );
            assert!(request.hints.is_empty());
            assert!(request.existing_secrets.is_empty());

            let mut reply = HashMap::new();
            reply.insert(
                "private-key".into(),
                OwnedValue::from(nmrs::raw::zvariant::Str::from(private_key)),
            );
            request
                .responder
                .raw("wireguard", reply)
                .await
                .expect("failed to route the WireGuard secret reply to NetworkManager");
        };
        let (returned_secrets, ()) = tokio::join!(get_secrets, secret_exchange);
        let returned_private_key = <&str>::try_from(
            returned_secrets
                .get("wireguard")
                .and_then(|setting| setting.get("private-key"))
                .expect("the GetSecrets reply omitted wireguard.private-key"),
        )
        .expect("wireguard.private-key was not returned as a string");
        assert_eq!(returned_private_key, private_key);

        let mut wireguard_overlay = HashMap::new();
        wireguard_overlay.insert(
            "private-key".into(),
            OwnedValue::from(nmrs::raw::zvariant::Str::from(returned_private_key)),
        );
        wireguard_overlay.insert("private-key-flags".into(), OwnedValue::from(0u32));
        let mut overlay = HashMap::new();
        overlay.insert("wireguard".into(), wireguard_overlay);
        let mut patch = SettingsPatch::default();
        patch.raw_overlay = Some(overlay);
        bounded(
            "persist the agent-provided WireGuard private key",
            DBUS_TIMEOUT,
            nm.update_saved_connection(&profile_uuid, patch),
        )
        .await
        .expect("failed to persist the agent-provided WireGuard private key");

        bounded(
            "activate the configured WireGuard profile",
            WIFI_TIMEOUT,
            #[allow(deprecated)] nm.connect_vpn_by_uuid(&profile_uuid),
        )
        .await
        .expect("WireGuard activation failed after persisting the agent-provided key");

        let raw_active = bounded(
            "inspect the active WireGuard connection over D-Bus",
            DBUS_TIMEOUT,
            raw_active_connection(&nm, &profile_uuid),
        )
        .await
        .expect("failed to inspect active connections over D-Bus")
        .expect("NetworkManager omitted the activated WireGuard connection");
        assert_ne!(raw_active.path.as_str(), "/");
        assert_eq!(raw_active.connection_path, profile_path);
        assert_eq!(raw_active.id, profile_id);
        assert_eq!(raw_active.connection_type, "wireguard");
        assert_eq!(raw_active.state, 2, "raw active state was not Activated");

        let mut last_active = Vec::new();
        let active_vpn = timeout(EVENT_TIMEOUT, async {
            loop {
                last_active = active_connections(&nm).await;
                if let Some(vpn) = last_active.iter().find_map(|connection| match connection {
                    ActiveConnection::Vpn(vpn)
                        if vpn.uuid == profile_uuid
                            && vpn.state == ActiveConnectionState::Activated
                            && vpn.interface.as_deref() == Some("wg-nmrs-agent")
                            && vpn
                                .ip4_address
                                .as_deref()
                                .is_some_and(|address| address.starts_with("10.207.0.2/")) =>
                    {
                        Some(vpn.clone())
                    }
                    _ => None,
                }) {
                    break vpn;
                }
                sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .unwrap_or_else(|_| {
            panic!(
                "typed active connections never exposed the configured WireGuard state: {last_active:?}"
            )
        });
        assert_eq!(active_vpn.id, profile_id);
        assert_eq!(active_vpn.state, ActiveConnectionState::Activated);
        assert_eq!(active_vpn.interface.as_deref(), Some("wg-nmrs-agent"));
        assert!(
            active_vpn
                .ip4_address
                .as_deref()
                .is_some_and(|address| address.starts_with("10.207.0.2/")),
            "typed VPN connection omitted its configured address: {active_vpn:?}"
        );

        bounded(
            "deactivate the WireGuard VPN",
            DBUS_TIMEOUT,
            #[allow(deprecated)] nm.disconnect_vpn_by_uuid(&profile_uuid),
        )
        .await
        .expect("failed to deactivate the WireGuard VPN");
        timeout(EVENT_TIMEOUT, async {
            loop {
                let raw_absent = raw_active_paths(&nm)
                    .await
                    .expect("failed to inspect D-Bus state after VPN deactivation")
                    .iter()
                    .all(|path| path != &raw_active.path);
                if raw_absent {
                    let typed_absent =
                        !active_connections(&nm).await.iter().any(|connection| {
                            matches!(connection, ActiveConnection::Vpn(vpn) if vpn.uuid == profile_uuid)
                        });
                    if typed_absent {
                        break;
                    }
                }
                sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .expect("WireGuard remained active after D-Bus deactivation");

        bounded(
            "delete the agent-owned WireGuard profile",
            DBUS_TIMEOUT,
            nm.delete_saved_connection(&profile_uuid),
        )
        .await
        .expect("failed to delete the agent-owned WireGuard profile");

        let primary = active_handle
            .take()
            .expect("the primary agent handle disappeared before unregister");
        bounded(
            "unregister the first secret agent",
            DBUS_TIMEOUT,
            primary.unregister(),
        )
        .await
        .expect("failed to unregister the first secret agent");
        assert!(
            bounded(
                "wait for the first request stream to close",
                DBUS_TIMEOUT,
                requests.next(),
            )
            .await
            .is_none(),
            "secret request stream remained open after unregister"
        );

        let (replacement, mut replacement_requests) = bounded(
            "re-register the released secret-agent identifier",
            DBUS_TIMEOUT,
            SecretAgent::builder()
                .with_identifier(&identifier)
                .register(),
        )
        .await
        .expect("the identifier was not released after unregister");
        active_handle = Some(replacement);
        let replacement = active_handle
            .take()
            .expect("the replacement agent handle disappeared before unregister");
        bounded(
            "unregister the replacement secret agent",
            DBUS_TIMEOUT,
            replacement.unregister(),
        )
        .await
        .expect("failed to unregister the replacement secret agent");
        assert!(
            bounded(
                "wait for the replacement request stream to close",
                DBUS_TIMEOUT,
                replacement_requests.next(),
            )
            .await
            .is_none(),
            "replacement request stream remained open after unregister"
        );
    })
    .catch_unwind()
    .await;

    let mut cleanup_failures = cleanup_vpn_profile(&nm, &profile_uuid).await;
    if let Some(handle) = active_handle.take()
        && let Some(failure) = cleanup_secret_agent(handle).await
    {
        cleanup_failures.push(failure);
    }
    finish_after_cleanup(outcome, cleanup_failures);
}

/// Restarts NetworkManager under an agent built with `with_auto_reregister`
/// and checks the new daemon holds the agent's registration.
#[tokio::test]
#[serial]
#[ignore = "requires NMRS_REQUIRE_NETWORKMANAGER_RESTART=1 and the isolated harness's restart command"]
async fn nm_restart_reregisters_secret_agent() {
    required_capability("NMRS_REQUIRE_NETWORKMANAGER");
    required_capability("NMRS_REQUIRE_NETWORKMANAGER_RESTART");
    let restart = required_env("NMRS_RESTART_NETWORKMANAGER");

    let identifier = format!(
        "com.nmrs.integration.RestartAgent{}",
        Uuid::new_v4().simple()
    );
    let (mut handle, _requests) = bounded(
        "register a secret agent that re-registers on its own",
        DBUS_TIMEOUT,
        SecretAgent::builder()
            .with_identifier(&identifier)
            .with_auto_reregister(true)
            .register(),
    )
    .await
    .expect("failed to register the secret agent");

    let outcome = AssertUnwindSafe(async {
        let status = bounded(
            "restart NetworkManager",
            RESTART_TIMEOUT,
            tokio::process::Command::new(&restart).status(),
        )
        .await
        .expect("failed to run the NetworkManager restart command");
        assert!(status.success(), "NetworkManager restart failed: {status}");

        // The new daemon can own its bus name before it serves AgentManager,
        // so early attempts may fail and be retried.
        bounded(
            "wait for the agent to re-register",
            RESTART_TIMEOUT,
            async {
                loop {
                    match handle.next_event().await {
                        Some(SecretAgentEvent::Registration(
                            SecretRegistrationEvent::Reregistered,
                        )) => break,
                        Some(SecretAgentEvent::Registration(
                            SecretRegistrationEvent::Failed { error },
                        )) => {
                            eprintln!("re-registration attempt failed: {error}");
                        }
                        // Cancellation and store events are not under test here.
                        Some(_) => {}
                        None => panic!("secret agent event streams ended"),
                    }
                }
            },
        )
        .await;

        let duplicate_error = match bounded(
            "register the same identifier with the restarted NetworkManager",
            DBUS_TIMEOUT,
            SecretAgent::builder()
                .with_identifier(&identifier)
                .register(),
        )
        .await
        {
            Err(error) => error,
            Ok((duplicate, _duplicate_requests)) => {
                bounded(
                    "unregister unexpectedly accepted duplicate agent",
                    DBUS_TIMEOUT,
                    duplicate.unregister(),
                )
                .await
                .expect("failed to clean up unexpectedly accepted duplicate agent");
                panic!("the restarted NetworkManager does not hold agent {identifier:?}");
            }
        };
        assert!(
            matches!(duplicate_error, ConnectionError::AgentAlreadyRegistered),
            "expected AgentAlreadyRegistered from the restarted NetworkManager, got {duplicate_error:?}"
        );
    })
    .catch_unwind()
    .await;

    let cleanup_failures = cleanup_secret_agent(handle).await.into_iter().collect();
    finish_after_cleanup(outcome, cleanup_failures);
}

/// Exercises a deterministic veth/DHCP wired connection without touching the
/// container's Docker-provided `eth0` interface.
#[tokio::test]
#[serial]
#[ignore = "requires NMRS_REQUIRE_WIRED=1 and the isolated veth harness"]
async fn wired_connection_lifecycle() {
    required_capability("NMRS_REQUIRE_WIRED");
    let interface = required_env("NMRS_WIRED_INTERFACE");
    let nm = network_manager().await;

    let outcome = AssertUnwindSafe(async {
        let devices = bounded("list wired devices", DBUS_TIMEOUT, nm.list_wired_devices())
            .await
            .expect("failed to list wired devices");
        let device = devices
            .iter()
            .find(|device| device.interface == interface)
            .unwrap_or_else(|| {
                panic!("managed veth interface {interface:?} was missing: {devices:?}")
        });
        assert_eq!(device.managed, Some(true));
        assert_eq!(device.autoconnect, Some(true));
        assert!(!device.path.is_empty());

        let missing_interface = "nmrs-missing-interface";
        let error = bounded(
            "reject autoconnect changes for a missing interface",
            DBUS_TIMEOUT,
            nm.set_device_autoconnect(missing_interface, false),
        )
        .await
        .expect_err("missing interface unexpectedly accepted an autoconnect change");
        assert!(matches!(error, ConnectionError::InterfaceNotFound(name) if name == missing_interface));
        let error = bounded(
            "reject managed-state changes for a missing interface",
            DBUS_TIMEOUT,
            nm.set_device_managed(missing_interface, false),
        )
        .await
        .expect_err("missing interface unexpectedly accepted a managed-state change");
        assert!(matches!(error, ConnectionError::InterfaceNotFound(name) if name == missing_interface));

        let details = bounded(
            "list detailed wired devices",
            DBUS_TIMEOUT,
            nm.list_wired_device_details(),
        )
        .await
        .expect("failed to list detailed wired devices");
        let detail = details
            .iter()
            .find(|device| device.interface == interface)
            .expect("managed veth was absent from detailed wired devices");
        assert!(!detail.path.is_empty());
        assert!(!detail.hw_address.is_empty());
        assert!(detail.active_connection_id.is_none());

        bounded(
            "connect the managed veth client",
            WIFI_TIMEOUT,
            nm.connect_wired(),
        )
        .await
        .expect("wired activation or DHCP failed");
        let saved_uuid = bounded(
            "resolve the wired profile UUID",
            DBUS_TIMEOUT,
            nm.get_saved_connection_uuid(&interface),
        )
        .await
        .expect("failed to resolve the wired profile UUID")
        .expect("wired activation did not create a saved profile");

        let active = active_connections(&nm).await;
        let active_wired = active
            .iter()
            .find_map(|connection| match connection {
                ActiveConnection::Wired(wired)
                    if wired.interface.as_deref() == Some(interface.as_str()) =>
                {
                    Some(wired.clone())
                }
                _ => None,
            })
            .unwrap_or_else(|| {
                panic!("typed active connections omitted the veth connection: {active:?}")
            });
        assert_eq!(active_wired.id, interface);
        assert_eq!(active_wired.uuid, saved_uuid);
        assert_eq!(active_wired.state, ActiveConnectionState::Activated);
        assert!(
            active_wired
                .ip4_address
                .as_deref()
                .is_some_and(|address| address.starts_with("192.168.251.")),
            "typed wired connection omitted its DHCP address"
        );

        let connected_details = bounded(
            "read connected wired details",
            DBUS_TIMEOUT,
            nm.list_wired_device_details(),
        )
        .await
        .expect("failed to read connected wired details");
        let connected = connected_details
            .iter()
            .find(|device| device.interface == interface)
            .expect("connected veth was absent from detailed wired devices");
        assert_eq!(connected.state, DeviceState::Activated);
        assert_eq!(
            connected.active_connection_id.as_deref(),
            Some(interface.as_str())
        );
        assert!(
            connected
                .ip4_address
                .as_deref()
                .is_some_and(|address| address.starts_with("192.168.251."))
        );

        bounded(
            "disable autoconnect on the active veth client",
            DBUS_TIMEOUT,
            nm.set_device_autoconnect(&interface, false),
        )
        .await
        .expect("failed to disable device autoconnect");
        let devices = bounded("refresh devices", DBUS_TIMEOUT, nm.list_wired_devices())
            .await
            .expect("failed to refresh wired devices");
        let device = devices
            .iter()
            .find(|device| device.interface == interface)
            .expect("veth disappeared after disabling autoconnect");
        assert_eq!(device.autoconnect, Some(false));
        assert!(active_connections(&nm).await.iter().any(
            |connection| matches!(connection, ActiveConnection::Wired(wired) if wired.uuid == saved_uuid)
        ));

        bounded(
            "make the active veth client unmanaged",
            DBUS_TIMEOUT,
            nm.set_device_managed(&interface, false),
        )
        .await
        .expect("failed to make device unmanaged");
        timeout(EVENT_TIMEOUT, async {
            loop {
                let devices = bounded("refresh unmanaged device", DBUS_TIMEOUT, nm.list_devices())
                    .await
                    .expect("failed to refresh devices after changing managed state");
                let device = devices
                    .iter()
                    .find(|device| device.interface == interface)
                    .expect("veth disappeared after changing managed state");
                let connection_is_active = active_connections(&nm).await.iter().any(
                    |connection| matches!(connection, ActiveConnection::Wired(wired) if wired.uuid == saved_uuid),
                );
                if device.managed == Some(false)
                    && device.state == DeviceState::Unmanaged
                    && !connection_is_active
                {
                    break;
                }
                sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .expect("managed=false did not deactivate the veth connection");

        bounded(
            "restore the managed veth client",
            DBUS_TIMEOUT,
            nm.set_device_managed(&interface, true),
        )
        .await
        .expect("failed to restore managed state");
        // Remanaging clears the autoconnect block that an explicit disconnect
        // leaves behind, so NetworkManager reactivates the saved profile as soon
        // as the device is ready. Keep device autoconnect off until the profile
        // is deleted and wait for the device to settle; otherwise that
        // reactivation races the disconnect assertions below.
        timeout(EVENT_TIMEOUT, async {
            loop {
                let devices = bounded("refresh remanaged device", DBUS_TIMEOUT, nm.list_devices())
                    .await
                    .expect("failed to refresh devices after restoring managed state");
                let device = devices
                    .iter()
                    .find(|device| device.interface == interface)
                    .expect("veth disappeared after restoring managed state");
                if device.managed == Some(true) && device.state == DeviceState::Disconnected {
                    break;
                }
                sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .expect("the remanaged veth never settled to Disconnected");

        bounded(
            "disconnect the managed veth client",
            DBUS_TIMEOUT,
            disconnect_device(&nm, &interface),
        )
        .await
        .expect("failed to disconnect the managed veth client");
        timeout(EVENT_TIMEOUT, async {
            loop {
                if !active_connections(&nm).await.iter().any(|connection| {
                    matches!(connection, ActiveConnection::Wired(wired) if wired.uuid == saved_uuid)
                }) {
                    break;
                }
                sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .expect("typed wired connection remained active after disconnect");

        let disconnected_details = bounded(
            "read disconnected wired details",
            DBUS_TIMEOUT,
            nm.list_wired_device_details(),
        )
        .await
        .expect("failed to read disconnected wired details");
        let disconnected = disconnected_details
            .iter()
            .find(|device| device.interface == interface)
            .expect("disconnected veth was absent from detailed wired devices");
        assert_eq!(disconnected.state, DeviceState::Disconnected);
        assert!(disconnected.active_connection_id.is_none());

        bounded(
            "connect the managed veth client by uuid",
            DBUS_TIMEOUT,
            nm.connect_by_uuid(&saved_uuid, ConnectByUuidConfig::default()),
        )
        .await
        .expect("activation by uuid failed");
        let active = active_connections(&nm).await;
        let active_wired = active
            .iter()
            .find_map(|connection| match connection {
                ActiveConnection::Wired(wired) if wired.uuid == saved_uuid => Some(wired.clone()),
                _ => None,
            })
            .unwrap_or_else(|| {
                panic!("typed active connections omitted the veth connection: {active:?}")
            });
        assert_eq!(active_wired.state, ActiveConnectionState::Activated);

        bounded(
            "disconnect the managed veth client by uuid",
            DBUS_TIMEOUT,
            nm.disconnect_by_uuid(&saved_uuid),
        )
        .await
        .expect("deactivation by uuid failed");
        let disconnected_details = bounded(
            "read disconnected wired details",
            DBUS_TIMEOUT,
            nm.list_wired_device_details(),
        )
        .await
        .expect("failed to read disconnected wired details");

        let disconnected = disconnected_details
            .iter()
            .find(|device| device.interface == interface)
            .expect("disconnected veth was absent from detailed wired devices");
        assert_eq!(disconnected.state, DeviceState::Disconnected);
        assert!(disconnected.active_connection_id.is_none());

        bounded(
            "delete the wired profile",
            DBUS_TIMEOUT,
            nm.delete_saved_connection(&saved_uuid),
        )
        .await
        .expect("failed to delete the wired profile");
        assert!(
            bounded(
                "resolve wired profile after deletion",
                DBUS_TIMEOUT,
                nm.get_saved_connection_uuid(&interface),
            )
            .await
            .expect("failed to resolve wired profile after deletion")
            .is_none()
        );

        bounded(
            "restore autoconnect on the managed veth client",
            DBUS_TIMEOUT,
            nm.set_device_autoconnect(&interface, true),
        )
        .await
        .expect("failed to restore device autoconnect");
        let devices = bounded(
            "read restored autoconnect",
            DBUS_TIMEOUT,
            nm.list_wired_devices(),
        )
        .await
        .expect("failed to refresh wired devices");
        let device = devices
            .iter()
            .find(|device| device.interface == interface)
            .expect("veth disappeared after restoring autoconnect");
        assert_eq!(device.autoconnect, Some(true));
    })
    .catch_unwind()
    .await;

    let cleanup_failures = cleanup_wired_profile(&nm, &interface).await;
    finish_after_cleanup(outcome, cleanup_failures);
}

/// Proves WPA3-Personal (SAE) authentication against the SAE-only hwsim BSS.
///
/// The regression this guards (issue #486): `WifiSecurity::WpaPsk` emits
/// `key-mgmt=wpa-psk`, which NetworkManager rejects outright on an access point
/// advertising SAE without PSK, with
/// `802-11-wireless-security.key-mgmt: Access point does not support PSK but
/// setting requires it`. Connecting must succeed and must leave behind a
/// profile NetworkManager stored as SAE, not merely a profile that connected.
#[tokio::test]
#[serial]
#[ignore = "requires the isolated mac80211_hwsim WiFi harness"]
async fn wifi_sae_only_access_point_accepts_psk_and_sae_credentials() {
    required_capability("NMRS_REQUIRE_WIFI_SAE");
    let interface = required_env("NMRS_WIFI_INTERFACE");
    let ssid = required_env("NMRS_EXPECT_WIFI_SAE_SSID");
    let password = required_env("NMRS_WIFI_SAE_PASSWORD");

    let nm = network_manager().await;
    let initial_wifi_enabled = bounded(
        "read the initial WiFi radio state",
        DBUS_TIMEOUT,
        nm.wifi_state(),
    )
    .await
    .expect("failed to capture the WiFi radio state before the test")
    .enabled;
    let wifi = nm.wifi(&interface);

    let outcome = AssertUnwindSafe(async {
        bounded(
            "enable the WiFi radio",
            DBUS_TIMEOUT,
            nm.set_wireless_enabled(true),
        )
        .await
        .expect("the harness declared WiFi available, but enabling it failed");
        bounded(
            "wait for the WiFi device to become ready",
            DBUS_TIMEOUT,
            nm.wait_for_wifi_ready(),
        )
        .await
        .expect("the harness WiFi device did not become ready");
        bounded(
            "remove any stale SAE test profile",
            DBUS_TIMEOUT,
            wifi.forget(&ssid),
        )
        .await
        .expect("failed to remove a stale SAE test profile");

        // Pin the harness precondition: without this, a PSK-capable AP would
        // let the WpaPsk connect below pass for the wrong reason.
        bounded("scan for the SAE network", WIFI_TIMEOUT, wifi.scan())
            .await
            .expect("failed to scan for the SAE network");
        // A single scan often reports nothing yet, so poll as the WPA test does.
        let network = timeout(Duration::from_secs(15), async {
            loop {
                let networks = wifi
                    .list_networks()
                    .await
                    .expect("listing WiFi scan results failed");
                if let Some(network) = networks.into_iter().find(|network| network.ssid == ssid) {
                    return network;
                }
                sleep(Duration::from_millis(500)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("the SAE harness network {ssid:?} was not discovered"));
        assert_eq!(network.device, interface);
        assert!(
            network.security_features.sae,
            "the harness AP must advertise SAE: {:?}",
            network.security_features
        );
        assert!(
            !network.security_features.psk,
            "the harness AP must not advertise PSK, or this test proves nothing: {:?}",
            network.security_features
        );
        assert_eq!(
            network.security_features.preferred_connect_type(),
            ConnectType::Sae
        );

        // 1. PSK credentials against an SAE-only AP: the reported failure.
        bounded(
            "connect to the SAE-only AP with WpaPsk credentials",
            WIFI_TIMEOUT,
            wifi.connect(
                &ssid,
                WifiSecurity::WpaPsk {
                    psk: password.clone(),
                },
            ),
        )
        .await
        .expect("WpaPsk credentials must reach an SAE-only AP, not be rejected by NetworkManager");
        assert!(
            bounded(
                "check the SAE connection state",
                DBUS_TIMEOUT,
                nm.is_connected(&ssid),
            )
            .await
            .expect("failed to query the SAE connection state")
        );
        assert_eq!(
            saved_wifi_key_mgmt(&nm, &ssid).await,
            WifiKeyMgmt::Sae,
            "PSK credentials on an SAE-only AP must be stored as SAE, not wpa-psk"
        );

        // 2. The same network requested explicitly as SAE.
        bounded(
            "forget the upgraded SAE profile",
            WIFI_TIMEOUT,
            wifi.forget(&ssid),
        )
        .await
        .expect("failed to forget the upgraded SAE profile");
        bounded(
            "connect with explicit SAE credentials",
            WIFI_TIMEOUT,
            wifi.connect(
                &ssid,
                WifiSecurity::Sae {
                    psk: password.clone(),
                },
            ),
        )
        .await
        .expect("explicit SAE credentials failed against the SAE-only AP");
        assert_eq!(saved_wifi_key_mgmt(&nm, &ssid).await, WifiKeyMgmt::Sae);

        let saved_uuid = bounded(
            "resolve the saved SAE UUID",
            DBUS_TIMEOUT,
            nm.get_saved_connection_uuid(&ssid),
        )
        .await
        .expect("failed to resolve the saved SAE UUID")
        .expect("a successful SAE connection had no saved UUID");
        let active = active_connections(&nm).await;
        let typed_wifi = active
            .iter()
            .find_map(|connection| match connection {
                ActiveConnection::Wifi(wifi) if wifi.ssid == ssid => Some(wifi.clone()),
                _ => None,
            })
            .unwrap_or_else(|| {
                panic!("typed active connections omitted the SAE network: {active:?}")
            });
        assert_eq!(typed_wifi.uuid, saved_uuid);
        assert_eq!(typed_wifi.interface.as_deref(), Some(interface.as_str()));
        assert_eq!(typed_wifi.state, ActiveConnectionState::Activated);
        assert!(
            typed_wifi
                .ip4_address
                .as_deref()
                .is_some_and(|address| address.starts_with("192.168.252.")),
            "the SAE connection did not complete DHCP on the SAE BSS: {:?}",
            typed_wifi.ip4_address
        );

        // 3. An empty SAE passphrase reuses the secret NetworkManager stored.
        bounded(
            "disconnect from the SAE network",
            DBUS_TIMEOUT,
            wifi.disconnect(),
        )
        .await
        .expect("failed to disconnect from the SAE network");
        bounded(
            "reconnect with the stored SAE secret",
            WIFI_TIMEOUT,
            wifi.connect(&ssid, WifiSecurity::Sae { psk: String::new() }),
        )
        .await
        .expect("stored-secret SAE reconnect failed");
        assert!(
            bounded(
                "check the stored-secret SAE reconnect",
                DBUS_TIMEOUT,
                nm.is_connected(&ssid),
            )
            .await
            .expect("failed to query the stored-secret SAE reconnect")
        );
        assert_eq!(saved_wifi_key_mgmt(&nm, &ssid).await, WifiKeyMgmt::Sae);
    })
    .catch_unwind()
    .await;

    let mut cleanup_failures = cleanup_wifi_profile(&wifi, &ssid).await;
    match timeout(DBUS_TIMEOUT, nm.set_wireless_enabled(initial_wifi_enabled)).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => cleanup_failures.push(format!(
            "restore WiFi radio enabled={initial_wifi_enabled}: {error}"
        )),
        Err(_) => cleanup_failures.push(format!(
            "restore WiFi radio enabled={initial_wifi_enabled}: timed out"
        )),
    }
    finish_after_cleanup(outcome, cleanup_failures);
}

/// Proves discovery, WPA authentication, DHCP, saved-secret reuse, and cleanup
/// against the deterministic mac80211_hwsim access point.
#[tokio::test]
#[serial]
#[ignore = "requires the isolated mac80211_hwsim WiFi harness"]
async fn wifi_wpa_saved_connection_lifecycle() {
    required_capability("NMRS_REQUIRE_WIFI");
    let interface = required_env("NMRS_WIFI_INTERFACE");
    let ssid = required_env("NMRS_EXPECT_WIFI_SSID");
    let absent_ssid = format!("{ssid}-absent");
    let password = required_env("NMRS_WIFI_PASSWORD");
    assert!(
        (8..=63).contains(&password.len()),
        "NMRS_WIFI_PASSWORD must be a valid WPA passphrase"
    );

    let nm = network_manager().await;
    let initial_wifi_enabled = bounded(
        "read the initial WiFi radio state",
        DBUS_TIMEOUT,
        nm.wifi_state(),
    )
    .await
    .expect("failed to capture the WiFi radio state before the test")
    .enabled;
    let wifi = nm.wifi(&interface);
    let device_callback_count = Arc::new(AtomicUsize::new(0));
    let callback_count = Arc::clone(&device_callback_count);
    let network_callback_count = Arc::new(AtomicUsize::new(0));
    let network_callback = Arc::clone(&network_callback_count);
    let mut device_monitor = None;
    let mut network_monitor = None;

    let outcome = AssertUnwindSafe(async {
        device_monitor = Some(
            bounded(
                "start the WiFi device callback monitor",
                DBUS_TIMEOUT,
                nm.monitor_device_changes(move || {
                    callback_count.fetch_add(1, Ordering::SeqCst);
                }),
            )
            .await
            .expect("the WiFi device callback monitor did not become ready"),
        );
        network_monitor = Some(
            bounded(
                "start the WiFi network callback monitor",
                DBUS_TIMEOUT,
                nm.monitor_network_changes(move || {
                    network_callback.fetch_add(1, Ordering::SeqCst);
                }),
            )
            .await
            .expect("the WiFi network callback monitor did not become ready"),
        );

        bounded(
            "enable the WiFi radio",
            DBUS_TIMEOUT,
            nm.set_wireless_enabled(true),
        )
        .await
        .expect("the harness declared WiFi available, but enabling it failed");
        bounded(
            "wait for the WiFi device to become ready",
            DBUS_TIMEOUT,
            nm.wait_for_wifi_ready(),
        )
        .await
        .expect("the harness WiFi device did not become ready");

        let devices = bounded(
            "list wireless devices",
            DBUS_TIMEOUT,
            nm.list_wireless_devices(),
        )
        .await
        .expect("failed to list wireless devices");
        let device = devices
            .iter()
            .find(|device| device.interface == interface)
            .unwrap_or_else(|| {
                panic!("harness WiFi interface {interface:?} was not managed: {devices:?}")
            });
        assert!(!device.path.is_empty());
        assert_eq!(device.managed, Some(true));

        bounded(
            "remove any stale test profile",
            DBUS_TIMEOUT,
            wifi.forget(&ssid),
        )
        .await
        .expect("failed to remove a stale test profile");
        bounded(
            "remove any stale absent-network profile",
            DBUS_TIMEOUT,
            wifi.forget(&absent_ssid),
        )
        .await
        .expect("failed to remove a stale absent-network profile");

        let absent_error = bounded(
            "reject an absent SSID",
            WIFI_TIMEOUT,
            wifi.connect(
                &absent_ssid,
                WifiSecurity::WpaPsk {
                    psk: password.clone(),
                },
            ),
        )
        .await
        .expect_err("connecting to an absent SSID must fail");
        assert!(
            matches!(absent_error, ConnectionError::NotFound),
            "expected NotFound for absent SSID, got {absent_error:?}"
        );
        assert!(
            !bounded(
                "check absent SSID profile",
                DBUS_TIMEOUT,
                nm.has_saved_connection(&absent_ssid),
            )
            .await
            .expect("failed to check the absent SSID profile"),
            "an absent SSID created a saved profile"
        );

        bounded("scan for the harness AP", DBUS_TIMEOUT, wifi.scan())
            .await
            .expect("the harness WiFi scan failed");
        let network = timeout(Duration::from_secs(15), async {
            loop {
                let networks = wifi
                    .list_networks()
                    .await
                    .expect("listing WiFi scan results failed");
                if let Some(network) = networks.into_iter().find(|network| network.ssid == ssid) {
                    return network;
                }
                sleep(Duration::from_millis(500)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("the expected access point {ssid:?} was not discovered"));
        assert_eq!(network.device, interface);
        assert!(network.secured);
        assert!(network.is_psk);
        assert!(!network.is_eap);
        assert!(!network.best_bssid.is_empty());
        assert!(
            network
                .bssids
                .iter()
                .any(|bssid| bssid == &network.best_bssid)
        );

        network_callback_count.store(0, Ordering::SeqCst);
        bounded(
            "disable WiFi to remove the monitored access point",
            DBUS_TIMEOUT,
            nm.set_wireless_enabled(false),
        )
        .await
        .expect("failed to disable WiFi for the network-monitor contract");
        timeout(EVENT_TIMEOUT, async {
            while network_callback_count.load(Ordering::SeqCst) == 0 {
                sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .expect("network callback was not delivered when the access point disappeared");
        bounded(
            "re-enable WiFi after the network-monitor contract",
            DBUS_TIMEOUT,
            nm.set_wireless_enabled(true),
        )
        .await
        .expect("failed to re-enable WiFi after the network-monitor contract");
        // After an rfkill cycle the device object may be destroyed and
        // re-created at a new path; retry until NM settles.
        bounded(
            "wait for WiFi after the network-monitor contract",
            DBUS_TIMEOUT,
            async {
                loop {
                    match nm.wait_for_wifi_ready().await {
                        Ok(()) => break,
                        Err(_) => sleep(Duration::from_millis(100)).await,
                    }
                }
            },
        )
        .await;
        bounded(
            "rescan after the network-monitor contract",
            DBUS_TIMEOUT,
            wifi.scan(),
        )
        .await
        .expect("the post-monitor WiFi scan failed");
        let access_point = timeout(Duration::from_secs(15), async {
            loop {
                let access_points = wifi
                    .list_access_points()
                    .await
                    .expect("listing per-BSSID access points failed");
                if let Some(access_point) = access_points
                    .into_iter()
                    .find(|access_point| access_point.ssid == ssid)
                {
                    return access_point;
                }
                sleep(Duration::from_millis(500)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("the access point {ssid:?} did not return after re-enabling"));
        assert_eq!(access_point.interface, interface);
        assert_eq!(access_point.ssid_bytes, ssid.as_bytes());
        assert!(!access_point.bssid.is_empty());
        assert!(access_point.frequency_mhz > 0);
        assert!(access_point.security.psk);
        let expected_bssid = access_point.bssid.clone();

        let wrong_psk_error = bounded(
            "reject an incorrect WPA passphrase",
            WIFI_TIMEOUT,
            wifi.connect(
                &ssid,
                WifiSecurity::WpaPsk {
                    psk: "nmrs-definitely-wrong-password".into(),
                },
            ),
        )
        .await
        .expect_err("an incorrect WPA passphrase must fail");
        assert!(
            matches!(wrong_psk_error, ConnectionError::AuthFailed),
            "expected AuthFailed for an incorrect WPA passphrase, got {wrong_psk_error:?}"
        );
        assert!(
            !bounded(
                "check state after rejected WPA authentication",
                DBUS_TIMEOUT,
                nm.is_connected(&ssid),
            )
            .await
            .expect("failed to query state after rejected WPA authentication")
        );
        assert!(
            !active_connections(&nm)
                .await
                .iter()
                .any(|active| matches!(active, ActiveConnection::Wifi(wifi) if wifi.ssid == ssid)),
            "rejected WPA authentication left an active WiFi connection"
        );
        assert!(
            !bounded(
                "check profile after rejected WPA authentication",
                DBUS_TIMEOUT,
                nm.has_saved_connection(&ssid),
            )
            .await
            .expect("failed to query profile after rejected WPA authentication"),
            "rejected WPA authentication left a saved bad profile"
        );

        device_callback_count.store(0, Ordering::SeqCst);
        bounded(
            "connect to the WPA access point",
            WIFI_TIMEOUT,
            wifi.connect(
                &ssid,
                WifiSecurity::WpaPsk {
                    psk: password.clone(),
                },
            ),
        )
        .await
        .expect("WPA authentication or DHCP activation failed");
        timeout(EVENT_TIMEOUT, async {
            while device_callback_count.load(Ordering::SeqCst) == 0 {
                sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .expect("device callback was not delivered during WiFi activation");
        assert!(
            bounded(
                "check connected state",
                DBUS_TIMEOUT,
                nm.is_connected(&ssid)
            )
            .await
            .expect("failed to query connected state")
        );
        let current_ssid = bounded("read the current SSID", DBUS_TIMEOUT, nm.current_ssid()).await;
        assert_eq!(current_ssid.as_deref(), Some(ssid.as_str()));

        let active = bounded(
            "read the active WiFi network",
            DBUS_TIMEOUT,
            nm.current_network(),
        )
        .await
        .expect("failed to read the active WiFi network")
        .expect("connect returned success without an active WiFi network");
        assert_eq!(active.ssid, ssid);
        assert_eq!(active.device, interface);
        assert!(active.is_active);
        let ip4_address = active
            .ip4_address
            .as_deref()
            .expect("successful activation did not acquire an IPv4 DHCP lease");
        assert!(
            ip4_address.starts_with("192.168.250."),
            "unexpected DHCP address {ip4_address:?}"
        );

        assert!(
            bounded(
                "check for the saved WiFi profile",
                DBUS_TIMEOUT,
                nm.has_saved_connection(&ssid),
            )
            .await
            .expect("failed to query the saved WiFi profile")
        );
        let saved_path = bounded(
            "resolve the saved WiFi path",
            DBUS_TIMEOUT,
            nm.get_saved_connection_path(&ssid),
        )
        .await
        .expect("failed to resolve the saved WiFi path")
        .expect("successful WPA connection did not create a saved profile");
        assert_ne!(saved_path.as_str(), "/");
        let saved_uuid = bounded(
            "resolve the saved WiFi UUID",
            DBUS_TIMEOUT,
            nm.get_saved_connection_uuid(&ssid),
        )
        .await
        .expect("failed to resolve the saved WiFi UUID")
        .expect("successful WPA connection had no saved UUID");
        let saved = bounded(
            "decode the saved WiFi profile",
            DBUS_TIMEOUT,
            nm.get_saved_connection(&saved_uuid),
        )
        .await
        .expect("failed to decode the saved WiFi profile");
        assert_eq!(saved.id, ssid);
        assert_eq!(saved.connection_type, "802-11-wireless");
        match saved.summary {
            SettingsSummary::Wifi {
                ssid: saved_ssid,
                security: Some(security),
                ..
            } => {
                assert_eq!(saved_ssid, ssid);
                assert_eq!(security.key_mgmt, WifiKeyMgmt::WpaPsk);
            }
            other => panic!("expected a WPA WiFi settings summary, got {other:?}"),
        }

        let active = active_connections(&nm).await;
        let typed_wifi = active
            .iter()
            .find_map(|connection| match connection {
                ActiveConnection::Wifi(wifi) if wifi.ssid == ssid => Some(wifi.clone()),
                _ => None,
            })
            .unwrap_or_else(|| {
                panic!("typed active connections omitted the connected WiFi network: {active:?}")
            });
        assert_eq!(typed_wifi.id, ssid);
        assert_eq!(typed_wifi.uuid, saved_uuid);
        assert_eq!(typed_wifi.ssid, ssid);
        assert_eq!(typed_wifi.interface.as_deref(), Some(interface.as_str()));
        assert_eq!(typed_wifi.bssid.as_deref(), Some(expected_bssid.as_str()));
        assert!(typed_wifi.strength.is_some());
        assert_eq!(typed_wifi.state, ActiveConnectionState::Activated);
        assert!(
            typed_wifi
                .ip4_address
                .as_deref()
                .is_some_and(|address| address.starts_with("192.168.250.")),
            "typed active WiFi connection omitted its DHCP address"
        );

        bounded(
            "disconnect the WiFi device",
            DBUS_TIMEOUT,
            wifi.disconnect(),
        )
        .await
        .expect("failed to disconnect after the initial WPA connection");
        assert!(
            !bounded(
                "check disconnected state",
                DBUS_TIMEOUT,
                nm.is_connected(&ssid),
            )
            .await
            .expect("failed to query disconnected state")
        );
        assert!(
            !active_connections(&nm).await.iter().any(
                |active| matches!(active, ActiveConnection::Wifi(wifi) if wifi.uuid == saved_uuid)
            ),
            "typed active WiFi connection remained after disconnect"
        );

        bounded(
            "reconnect with NetworkManager's saved PSK",
            WIFI_TIMEOUT,
            wifi.connect(&ssid, WifiSecurity::WpaPsk { psk: String::new() }),
        )
        .await
        .expect("saved-credential WPA reconnect failed");
        assert!(
            bounded(
                "check saved-credential reconnect",
                DBUS_TIMEOUT,
                nm.is_connected(&ssid),
            )
            .await
            .expect("failed to query the saved-credential reconnect")
        );

        bounded(
            "forget the active WiFi profile",
            WIFI_TIMEOUT,
            wifi.forget(&ssid),
        )
        .await
        .expect("failed to disconnect and forget the WiFi profile");
        assert!(
            !bounded(
                "check profile removal",
                DBUS_TIMEOUT,
                nm.has_saved_connection(&ssid),
            )
            .await
            .expect("failed to query profile removal")
        );
        assert!(
            bounded(
                "resolve path after forgetting",
                DBUS_TIMEOUT,
                nm.get_saved_connection_path(&ssid),
            )
            .await
            .expect("failed to resolve the profile path after forgetting")
            .is_none()
        );
        assert!(
            bounded(
                "resolve UUID after forgetting",
                DBUS_TIMEOUT,
                nm.get_saved_connection_uuid(&ssid),
            )
            .await
            .expect("failed to resolve the profile UUID after forgetting")
            .is_none()
        );

        let error = bounded(
            "reject an empty PSK without saved credentials",
            DBUS_TIMEOUT,
            wifi.connect(&ssid, WifiSecurity::WpaPsk { psk: String::new() }),
        )
        .await
        .expect_err("an empty PSK without a saved profile must fail");
        assert!(
            matches!(error, ConnectionError::MissingPassword),
            "expected MissingPassword after forgetting saved credentials, got {error:?}"
        );
    })
    .catch_unwind()
    .await;

    let mut cleanup_failures = cleanup_wifi_profile(&wifi, &ssid).await;
    match timeout(WIFI_TIMEOUT, wifi.forget(&absent_ssid)).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => cleanup_failures.push(format!("forget {absent_ssid:?}: {error}")),
        Err(_) => cleanup_failures.push(format!("forget {absent_ssid:?}: timed out")),
    }
    if let Some(handle) = device_monitor.take()
        && let Some(failure) = stop_monitor("WiFi device callback monitor", handle).await
    {
        cleanup_failures.push(failure);
    }
    if let Some(handle) = network_monitor.take()
        && let Some(failure) = stop_monitor("WiFi network callback monitor", handle).await
    {
        cleanup_failures.push(failure);
    }
    match timeout(DBUS_TIMEOUT, nm.set_wireless_enabled(initial_wifi_enabled)).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => cleanup_failures.push(format!(
            "restore WiFi radio enabled={initial_wifi_enabled}: {error}"
        )),
        Err(_) => cleanup_failures.push(format!(
            "restore WiFi radio enabled={initial_wifi_enabled}: timed out"
        )),
    }
    finish_after_cleanup(outcome, cleanup_failures);
}
