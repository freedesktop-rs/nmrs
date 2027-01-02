//! Decode and manage NetworkManager saved connection settings.

use std::collections::HashMap;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::str::FromStr;
use std::sync::Arc;

use futures::stream::{self, StreamExt};
use log::warn;
use zbus::Connection;
use zvariant::{Dict, OwnedObjectPath, OwnedValue, Str, Value};

use crate::Result;
use crate::api::models::property::unbox_value;
use crate::api::models::{
    ConnectionError, FromSetting, IpAddress, IpMethod, IpRoute, IpSettings, SavedConnection,
    SavedConnectionBrief, SettingsPatch, SettingsSummary, VpnSecretFlags, WifiKeyMgmt,
    WifiSecuritySummary,
};
use crate::api::settings::{SECRET_KEYS, unmodeled_attributes, with_attributes};
use crate::dbus::{NMSettingsConnectionProxy, NMSettingsProxy};
use crate::util::utils::decode_ssid_or_empty;

/// Builds the `a{sa{sv}}` delta for [`SettingsPatch`] (unit-tested).
pub(crate) fn build_settings_patch_delta(
    patch: &SettingsPatch,
) -> HashMap<String, HashMap<String, OwnedValue>> {
    let mut delta: HashMap<String, HashMap<String, OwnedValue>> = HashMap::new();

    if let Some(v) = patch.autoconnect {
        delta
            .entry("connection".to_string())
            .or_default()
            .insert("autoconnect".to_string(), OwnedValue::from(v));
    }
    if let Some(v) = patch.autoconnect_priority {
        delta
            .entry("connection".to_string())
            .or_default()
            .insert("autoconnect-priority".to_string(), OwnedValue::from(v));
    }
    if let Some(ref s) = patch.id {
        delta
            .entry("connection".to_string())
            .or_default()
            .insert("id".to_string(), OwnedValue::from(Str::from(s.as_str())));
    }
    if let Some(Some(name)) = &patch.interface_name {
        delta.entry("connection".to_string()).or_default().insert(
            "interface-name".to_string(),
            OwnedValue::from(Str::from(name.as_str())),
        );
    }
    if let Some(ref overlay) = patch.raw_overlay {
        for (sec, entries) in overlay {
            let e = delta.entry(sec.clone()).or_default();
            for (k, v) in entries {
                e.insert(k.clone(), v.clone());
            }
        }
    }

    delta
}

/// Merges the delta into the fetched settings.
///
/// A key the delta sets displaces its deprecated counterpart, see
/// [`legacy_key_for`], unless the delta sets that one as well.
fn merge_settings_patch_delta(
    settings: &mut HashMap<String, HashMap<String, OwnedValue>>,
    delta: HashMap<String, HashMap<String, OwnedValue>>,
) {
    for (section, entries) in delta {
        let target = settings.entry(section.clone()).or_default();
        for key in entries.keys() {
            if let Some(legacy) = legacy_key_for(&section, key)
                && !entries.contains_key(legacy)
            {
                target.remove(legacy);
            }
        }
        target.extend(entries);
    }
}

/// Applies `SettingsPatch::remove` entries after the delta merge.
///
/// An empty key removes the whole section. Removing `address-data`,
/// `route-data`, or `dns-data` also drops NetworkManager's legacy
/// `addresses` / `routes` / `dns` fallback (and vice versa), removing
/// `gateway` drops the legacy `addresses` that repeat it, and sections left
/// without keys are pruned because NetworkManager rejects empty sections.
/// Absent sections and keys are ignored.
fn apply_settings_patch_removals(
    settings: &mut HashMap<String, HashMap<String, OwnedValue>>,
    patch: &SettingsPatch,
) {
    let clear_interface_name = matches!(patch.interface_name, Some(None));
    if patch.remove.is_empty() && !clear_interface_name {
        return;
    }

    if clear_interface_name && let Some(entries) = settings.get_mut("connection") {
        entries.remove("interface-name");
    }

    for (section, key) in &patch.remove {
        if key.is_empty() {
            settings.remove(section);
        } else if let Some(entries) = settings.get_mut(section) {
            entries.remove(key);
            let other = legacy_key_for(section, key).or_else(|| current_key_for(section, key));
            if let Some(other) = other {
                entries.remove(other);
            }
        }
    }

    settings.retain(|_, entries| !entries.is_empty());
}

/// The deprecated key NetworkManager still sends next to `key`.
///
/// When a profile carries both, the daemon reads the deprecated key and
/// ignores its replacement, so that a client knowing only the old key can
/// still edit a profile. A change to the replacement is therefore thrown away
/// unless the deprecated key is left out of the profile sent back. The legacy
/// `addresses` array repeats the gateway, which ties `gateway` to it as well.
fn legacy_key_for(section: &str, key: &str) -> Option<&'static str> {
    match (section, key) {
        ("ipv4" | "ipv6", "address-data" | "gateway") => Some("addresses"),
        ("ipv4" | "ipv6", "route-data") => Some("routes"),
        ("ipv4" | "ipv6", "dns-data") => Some("dns"),
        ("802-3-ethernet" | "802-11-wireless", "assigned-mac-address") => {
            Some("cloned-mac-address")
        }
        _ => None,
    }
}

/// The key that replaced the deprecated `key`. Removing only the deprecated
/// one would hand the setting back to its replacement instead of clearing it.
fn current_key_for(section: &str, key: &str) -> Option<&'static str> {
    match (section, key) {
        ("ipv4" | "ipv6", "addresses") => Some("address-data"),
        ("ipv4" | "ipv6", "routes") => Some("route-data"),
        ("ipv4" | "ipv6", "dns") => Some("dns-data"),
        _ => None,
    }
}

/// Rejects removals that would strip the profile's identity before any D-Bus
/// work is attempted.
fn validate_settings_patch_removals(patch: &SettingsPatch) -> Result<()> {
    for (section, key) in &patch.remove {
        let protected = matches!(
            (section.as_str(), key.as_str()),
            ("connection", "")
                | ("connection", "uuid")
                | ("connection", "id")
                | ("connection", "type")
        );
        if protected {
            let reason = if key.is_empty() {
                format!("cannot remove the '{section}' section")
            } else {
                format!("cannot remove protected key '{section}.{key}'")
            };
            return Err(ConnectionError::InvalidInput {
                field: "SettingsPatch::remove".into(),
                reason,
            });
        }
    }
    Ok(())
}

fn owned_to_str(v: &OwnedValue) -> Option<String> {
    String::from_setting(v)
}

fn owned_to_bool(v: &OwnedValue) -> Option<bool> {
    bool::from_setting(v)
}

fn owned_to_u32(v: &OwnedValue) -> Option<u32> {
    u32::from_setting(v)
}

fn owned_to_i32(v: &OwnedValue) -> Option<i32> {
    i32::from_setting(v)
}

fn owned_to_u64(v: &OwnedValue) -> Option<u64> {
    u64::from_setting(v)
}

fn owned_to_bytes(v: &OwnedValue) -> Option<Vec<u8>> {
    Vec::<u8>::from_setting(v)
}

fn take_str(m: &HashMap<String, OwnedValue>, key: &str) -> Option<String> {
    m.get(key).and_then(owned_to_str)
}

fn take_bool(m: &HashMap<String, OwnedValue>, key: &str) -> Option<bool> {
    m.get(key).and_then(owned_to_bool)
}

fn take_u32(m: &HashMap<String, OwnedValue>, key: &str) -> Option<u32> {
    m.get(key).and_then(owned_to_u32)
}

fn take_i32(m: &HashMap<String, OwnedValue>, key: &str) -> Option<i32> {
    m.get(key).and_then(owned_to_i32)
}

fn take_u64(m: &HashMap<String, OwnedValue>, key: &str) -> Option<u64> {
    m.get(key).and_then(owned_to_u64)
}

fn take_str_vec(m: &HashMap<String, OwnedValue>, key: &str) -> Vec<String> {
    m.get(key)
        .and_then(Vec::<String>::from_setting)
        .unwrap_or_default()
}

/// Decodes a full [`SavedConnection`] from `GetSettings` output.
pub(crate) fn decode_saved(
    path: OwnedObjectPath,
    unsaved: bool,
    filename: Option<String>,
    settings: HashMap<String, HashMap<String, OwnedValue>>,
) -> Result<SavedConnection> {
    let Some(conn) = settings.get("connection") else {
        return Err(ConnectionError::MalformedSavedConnection(
            "missing 'connection' section".into(),
        ));
    };

    let uuid = take_str(conn, "uuid").ok_or_else(|| {
        ConnectionError::MalformedSavedConnection("missing connection.uuid".into())
    })?;
    let id = take_str(conn, "id")
        .ok_or_else(|| ConnectionError::MalformedSavedConnection("missing connection.id".into()))?;
    let connection_type = take_str(conn, "type").ok_or_else(|| {
        ConnectionError::MalformedSavedConnection("missing connection.type".into())
    })?;

    let interface_name = take_str(conn, "interface-name").filter(|s| !s.is_empty());
    let autoconnect = take_bool(conn, "autoconnect").unwrap_or(true);
    let autoconnect_priority = take_i32(conn, "autoconnect-priority").unwrap_or(0);
    let timestamp_unix = take_u64(conn, "timestamp").unwrap_or(0);
    let permissions = take_str_vec(conn, "permissions");

    let summary = decode_summary(&connection_type, &settings);
    let ipv4 = settings
        .get("ipv4")
        .map(|section| decode_ip(path.as_str(), section));
    let ipv6 = settings
        .get("ipv6")
        .map(|section| decode_ip(path.as_str(), section));

    Ok(SavedConnection {
        settings: Arc::new(settings),
        path,
        uuid,
        id,
        connection_type,
        interface_name,
        autoconnect,
        autoconnect_priority,
        timestamp_unix,
        permissions,
        unsaved,
        filename,
        summary,
        ipv4,
        ipv6,
    })
}

/// Brief row without building [`SettingsSummary`].
pub(crate) fn decode_saved_brief(
    path: OwnedObjectPath,
    settings: &HashMap<String, HashMap<String, OwnedValue>>,
) -> Result<SavedConnectionBrief> {
    let Some(conn) = settings.get("connection") else {
        return Err(ConnectionError::MalformedSavedConnection(
            "missing 'connection' section".into(),
        ));
    };
    let uuid = take_str(conn, "uuid").ok_or_else(|| {
        ConnectionError::MalformedSavedConnection("missing connection.uuid".into())
    })?;
    let id = take_str(conn, "id")
        .ok_or_else(|| ConnectionError::MalformedSavedConnection("missing connection.id".into()))?;
    let connection_type = take_str(conn, "type").ok_or_else(|| {
        ConnectionError::MalformedSavedConnection("missing connection.type".into())
    })?;

    Ok(SavedConnectionBrief {
        path,
        uuid,
        id,
        connection_type,
    })
}

fn decode_summary(
    conn_type: &str,
    settings: &HashMap<String, HashMap<String, OwnedValue>>,
) -> SettingsSummary {
    match conn_type {
        "802-11-wireless" => decode_wifi(settings),
        "802-3-ethernet" => decode_ethernet(settings),
        "wireguard" => decode_wireguard(settings),
        "vpn" => {
            if is_wireguard_vpn_service(settings) {
                decode_wireguard(settings)
            } else {
                decode_vpn(settings)
            }
        }
        "gsm" => decode_gsm(settings),
        "cdma" => decode_cdma(settings),
        "bluetooth" => decode_bluetooth(settings),
        _ => SettingsSummary::Other {
            sections: settings.keys().cloned().collect(),
        },
    }
}

fn is_wireguard_vpn_service(settings: &HashMap<String, HashMap<String, OwnedValue>>) -> bool {
    let Some(vpn) = settings.get("vpn") else {
        return false;
    };
    let Some(st) = take_str(vpn, "service-type") else {
        return false;
    };
    st.contains("wireguard")
}

fn decode_wifi(settings: &HashMap<String, HashMap<String, OwnedValue>>) -> SettingsSummary {
    let w = settings.get("802-11-wireless").cloned().unwrap_or_default();
    let ssid_bytes = w.get("ssid").and_then(owned_to_bytes).unwrap_or_default();
    let ssid = decode_ssid_or_empty(&ssid_bytes).into_owned();
    let mode = take_str(&w, "mode");
    let band = take_str(&w, "band");
    let channel = take_u32(&w, "channel");
    let bssid = take_str(&w, "bssid");
    let hidden = take_bool(&w, "hidden").unwrap_or(false);
    let mac_randomization = take_str(&w, "mac-address-randomization");

    let has_sec_key = w
        .get("security")
        .map(|v| owned_to_str(v).is_some())
        .unwrap_or(false);
    let security = if has_sec_key
        || settings.contains_key("802-11-wireless-security")
        || settings.contains_key("802-1x")
    {
        Some(decode_wifi_security(settings))
    } else {
        None
    };

    SettingsSummary::Wifi {
        ssid,
        mode,
        security,
        band,
        channel,
        bssid,
        hidden,
        mac_randomization,
    }
}

fn decode_wifi_security(
    settings: &HashMap<String, HashMap<String, OwnedValue>>,
) -> WifiSecuritySummary {
    let ws = settings
        .get("802-11-wireless-security")
        .cloned()
        .unwrap_or_default();
    let eap = settings.get("802-1x").cloned().unwrap_or_default();

    let key_mgmt_str = take_str(&ws, "key-mgmt").unwrap_or_default();
    let key_mgmt = match key_mgmt_str.as_str() {
        "none" => WifiKeyMgmt::None,
        "" if !eap.is_empty() => WifiKeyMgmt::WpaEap,
        "" => WifiKeyMgmt::None,
        "ieee8021x" => WifiKeyMgmt::WpaEap,
        "wpa-none" => WifiKeyMgmt::Wep,
        "wpa-psk" | "wpa-psk-sha256" => WifiKeyMgmt::WpaPsk,
        "wpa-eap" | "wpa-eap-suite-b-192" | "wpa-eap-sha256" => WifiKeyMgmt::WpaEap,
        "sae" | "sae-ext" => WifiKeyMgmt::Sae,
        "owe" => WifiKeyMgmt::Owe,
        "owe-transition-mode" => WifiKeyMgmt::OweTransitionMode,
        s if s.contains("wep") => WifiKeyMgmt::Wep,
        _ if !eap.is_empty() => WifiKeyMgmt::WpaEap,
        _ => WifiKeyMgmt::None,
    };

    let has_psk_field = ws.contains_key("psk");
    let psk_flags = take_u32(&ws, "psk-flags").unwrap_or(0);
    let psk_agent_owned = VpnSecretFlags(psk_flags).agent_owned();

    let eap_methods = take_str_vec(&eap, "eap");

    WifiSecuritySummary {
        key_mgmt,
        has_psk_field,
        psk_agent_owned,
        eap_methods,
    }
}

fn decode_ethernet(settings: &HashMap<String, HashMap<String, OwnedValue>>) -> SettingsSummary {
    let e = settings.get("802-3-ethernet").cloned().unwrap_or_default();
    SettingsSummary::Ethernet {
        mac_address: take_str(&e, "mac-address"),
        auto_negotiate: take_bool(&e, "auto-negotiate"),
        speed_mbps: take_u32(&e, "speed"),
        mtu: take_u32(&e, "mtu"),
    }
}

fn decode_vpn(settings: &HashMap<String, HashMap<String, OwnedValue>>) -> SettingsSummary {
    let v = settings.get("vpn").cloned().unwrap_or_default();
    let service_type = take_str(&v, "service-type").unwrap_or_default();
    let user_name = take_str(&v, "user-name");
    let password_flags = VpnSecretFlags(take_u32(&v, "password-flags").unwrap_or(0));
    let persistent = take_bool(&v, "persistent").unwrap_or(false);

    let mut data_keys = Vec::new();
    if let Some(data_v) = v.get("data")
        && let Ok(dict) = zvariant::Dict::try_from(data_v.clone())
    {
        for (k, _) in dict.iter() {
            if let Ok(key) = Str::try_from(k.clone()) {
                data_keys.push(key.to_string());
            }
        }
    }
    data_keys.sort();

    SettingsSummary::Vpn {
        service_type,
        user_name,
        password_flags,
        data_keys,
        persistent,
    }
}

fn decode_wireguard(settings: &HashMap<String, HashMap<String, OwnedValue>>) -> SettingsSummary {
    let wg = settings.get("wireguard").cloned().unwrap_or_default();
    let listen_port = take_u32(&wg, "listen-port").and_then(|p| u16::try_from(p).ok());
    let mtu = take_u32(&wg, "mtu");
    let fwmark = take_u32(&wg, "fwmark");

    let mut peer_count = 0usize;
    let mut first_peer_endpoint = None;

    if let Some(peers_v) = wg.get("peers")
        && let Ok(arr) = zvariant::Array::try_from(peers_v.clone())
    {
        peer_count = arr.len();
        if let Some(first) = arr.iter().next()
            && let zvariant::Value::Dict(dict) = unbox_value(first)
        {
            for (k, val) in dict.iter() {
                if let zvariant::Value::Str(key) = unbox_value(k)
                    && key.as_str() == "endpoint"
                    && let zvariant::Value::Str(endpoint) = unbox_value(val)
                {
                    first_peer_endpoint = Some(endpoint.to_string());
                    break;
                }
            }
        }
    }

    SettingsSummary::WireGuard {
        listen_port,
        mtu,
        fwmark,
        peer_count,
        first_peer_endpoint,
    }
}

fn decode_gsm(settings: &HashMap<String, HashMap<String, OwnedValue>>) -> SettingsSummary {
    let g = settings.get("gsm").cloned().unwrap_or_default();
    SettingsSummary::Gsm {
        apn: take_str(&g, "apn"),
        user_name: take_str(&g, "username"),
        password_flags: take_u32(&g, "password-flags").unwrap_or(0),
        pin_flags: take_u32(&g, "pin-flags").unwrap_or(0),
    }
}

fn decode_cdma(settings: &HashMap<String, HashMap<String, OwnedValue>>) -> SettingsSummary {
    let c = settings.get("cdma").cloned().unwrap_or_default();
    SettingsSummary::Cdma {
        number: take_str(&c, "number"),
        user_name: take_str(&c, "username"),
        password_flags: take_u32(&c, "password-flags").unwrap_or(0),
    }
}

fn decode_bluetooth(settings: &HashMap<String, HashMap<String, OwnedValue>>) -> SettingsSummary {
    let b = settings.get("bluetooth").cloned().unwrap_or_default();
    let bdaddr = take_str(&b, "bdaddr").unwrap_or_default();
    let bt_type = take_str(&b, "type").unwrap_or_else(|| "panu".into());
    SettingsSummary::Bluetooth { bdaddr, bt_type }
}

/// Per-family hooks for [`decode_ip`]: the section name used in warnings,
/// the largest valid prefix length, and the encoding of the legacy `dns`
/// array (`au` for IPv4, `aay` for IPv6).
trait IpFamily: FromStr + Sized {
    const SECTION: &'static str;
    const MAX_PREFIX: u8;

    /// Decodes the legacy binary `dns` property. A value of the wrong type
    /// decodes as empty, like every other typed accessor here.
    fn legacy_dns(value: &OwnedValue) -> Vec<Self>;
}

impl IpFamily for Ipv4Addr {
    const SECTION: &'static str = "ipv4";
    const MAX_PREFIX: u8 = 32;

    /// Each `u32`'s in-memory bytes are the octets in order (`in_addr_t`),
    /// the inverse of `ConnectionBuilder::ipv4_dns`.
    fn legacy_dns(value: &OwnedValue) -> Vec<Self> {
        Vec::<u32>::try_from(value.clone())
            .unwrap_or_default()
            .into_iter()
            .map(|raw| Ipv4Addr::from(raw.to_ne_bytes()))
            .collect()
    }
}

impl IpFamily for Ipv6Addr {
    const SECTION: &'static str = "ipv6";
    const MAX_PREFIX: u8 = 128;

    fn legacy_dns(value: &OwnedValue) -> Vec<Self> {
        Vec::<Vec<u8>>::try_from(value.clone())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|octets| <[u8; 16]>::try_from(octets).ok())
            .map(Ipv6Addr::from)
            .collect()
    }
}

/// Decodes one `ipv4`/`ipv6` section into typed settings.
///
/// Absent keys take NetworkManager's documented defaults. Entries that do not
/// parse for family `A` are dropped with a warning naming the profile at
/// `path`, so one bad address never fails the whole profile.
fn decode_ip<A: IpFamily>(path: &str, settings: &HashMap<String, OwnedValue>) -> IpSettings<A> {
    let section = A::SECTION;
    let method = take_str(settings, "method").map_or(IpMethod::Auto, IpMethod::from);

    let addresses = take_dicts(settings, "address-data")
        .filter_map(|dict| {
            decode_address(dict)
                .inspect_err(|reason| {
                    warn!(
                        "saved connection {path}: dropping malformed {section}.address-data entry: {reason}"
                    );
                })
                .ok()
        })
        .collect();

    let gateway = take_str(settings, "gateway").and_then(|raw| {
        parse_address::<A>(&raw)
            .inspect_err(|reason| {
                warn!("saved connection {path}: dropping malformed {section}.gateway: {reason}");
            })
            .ok()
    });

    let dns = match settings.get("dns-data") {
        Some(_) => take_str_vec(settings, "dns-data")
            .iter()
            .filter_map(|raw| {
                parse_address::<A>(dns_server_address(raw))
                    .inspect_err(|reason| {
                        warn!(
                            "saved connection {path}: dropping malformed {section}.dns-data entry {raw:?}: {reason}"
                        );
                    })
                    .ok()
            })
            .collect(),
        // Daemons that predate `dns-data` only send the legacy binary array.
        None => settings.get("dns").map(A::legacy_dns).unwrap_or_default(),
    };

    let routes = take_dicts(settings, "route-data")
        .filter_map(|dict| {
            decode_route(dict)
                .inspect_err(|reason| {
                    warn!(
                        "saved connection {path}: dropping malformed {section}.route-data entry: {reason}"
                    );
                })
                .ok()
        })
        .collect();

    IpSettings {
        method,
        addresses,
        gateway,
        dns,
        dns_search: take_str_vec(settings, "dns-search"),
        routes,
        never_default: take_bool(settings, "never-default").unwrap_or(false),
        ignore_auto_dns: take_bool(settings, "ignore-auto-dns").unwrap_or(false),
    }
}

/// Iterates the `a{sv}` entries of an `aa{sv}` value such as `address-data`.
fn take_dicts<'a>(
    m: &'a HashMap<String, OwnedValue>,
    key: &str,
) -> impl Iterator<Item = &'a Dict<'static, 'static>> {
    m.get(key)
        .and_then(|value| match unbox_value(value) {
            Value::Array(array) => Some(array),
            _ => None,
        })
        .into_iter()
        .flat_map(|array| array.iter())
        .filter_map(|entry| match unbox_value(entry) {
            Value::Dict(dict) => Some(dict),
            _ => None,
        })
}

/// Looks up `key` in an `a{sv}` dict, unwrapping the variant box around the
/// value. `Dict::get` ties the key borrow to the returned value, which rules
/// out a `&str` parameter.
fn dict_value<'d, 'v>(dict: &'d Dict<'_, 'v>, key: &str) -> Option<&'d Value<'v>> {
    dict.iter().find_map(|(k, v)| match unbox_value(k) {
        Value::Str(name) if name.as_str() == key => Some(unbox_value(v)),
        _ => None,
    })
}

fn dict_str<'d>(dict: &'d Dict<'_, '_>, key: &str) -> Option<&'d str> {
    match dict_value(dict, key)? {
        Value::Str(value) => Some(value.as_str()),
        _ => None,
    }
}

fn dict_u32(dict: &Dict<'_, '_>, key: &str) -> Option<u32> {
    match dict_value(dict, key)? {
        Value::U32(value) => Some(*value),
        _ => None,
    }
}

/// Parses an address NetworkManager stored as a string for family `A`,
/// describing the failure for the caller's warning.
fn parse_address<A: IpFamily>(raw: &str) -> std::result::Result<A, String> {
    raw.parse()
        .map_err(|_| format!("{raw:?} is not an {} address", A::SECTION))
}

fn decode_prefix<A: IpFamily>(dict: &Dict<'_, '_>) -> std::result::Result<u8, String> {
    let prefix = dict_u32(dict, "prefix").ok_or("missing 'prefix'")?;
    u8::try_from(prefix)
        .ok()
        .filter(|prefix| *prefix <= A::MAX_PREFIX)
        .ok_or_else(|| format!("prefix {prefix} exceeds /{}", A::MAX_PREFIX))
}

/// Decodes one `address-data` entry (`address` + `prefix`).
fn decode_address<A: IpFamily>(dict: &Dict<'_, '_>) -> std::result::Result<IpAddress<A>, String> {
    let address = dict_str(dict, "address").ok_or("missing 'address'")?;
    Ok(IpAddress::new(
        parse_address(address)?,
        decode_prefix::<A>(dict)?,
    ))
}

/// Decodes one `route-data` entry (`dest` + `prefix`, optional `next-hop`
/// and `metric`).
fn decode_route<A: IpFamily>(dict: &Dict<'_, '_>) -> std::result::Result<IpRoute<A>, String> {
    let dest = dict_str(dict, "dest").ok_or("missing 'dest'")?;
    let dest = IpAddress::new(parse_address(dest)?, decode_prefix::<A>(dict)?);
    let next_hop = dict_str(dict, "next-hop").map(parse_address).transpose()?;
    Ok(IpRoute {
        dest,
        next_hop,
        metric: dict_u32(dict, "metric"),
    })
}

/// Extracts the address from a `dns-data` entry. NetworkManager stores name
/// servers as `ADDRESS`, `ADDRESS#SERVERNAME` (DNS over TLS), or a URI such
/// as `dns+tls://ADDRESS[:PORT][#SERVERNAME]`, where an IPv6 `ADDRESS` in a
/// URI is wrapped in square brackets.
fn dns_server_address(raw: &str) -> &str {
    let server = raw.split_once('#').map_or(raw, |(server, _name)| server);
    let Some((_scheme, authority)) = server.split_once("://") else {
        return server;
    };
    if let Some(bracketed) = authority.strip_prefix('[') {
        return bracketed
            .split_once(']')
            .map_or(bracketed, |(address, _port)| address);
    }
    authority
        .rsplit_once(':')
        .map_or(authority, |(address, _port)| address)
}

async fn fetch_one_full(
    conn: &Connection,
    path: OwnedObjectPath,
) -> Result<Option<SavedConnection>> {
    let proxy = match NMSettingsConnectionProxy::builder(conn)
        .path(path.clone())
        .map_err(ConnectionError::Dbus)?
        .build()
        .await
    {
        Ok(p) => p,
        Err(e) => {
            warn!(
                "saved connection {}: failed to build proxy: {}",
                path.as_str(),
                e
            );
            return Ok(None);
        }
    };

    let unsaved = proxy.unsaved().await.unwrap_or(false);
    let filename = proxy.filename().await.ok().filter(|s| !s.is_empty());

    let settings = match proxy.get_settings().await {
        Ok(s) => s,
        Err(e) => {
            warn!(
                "saved connection {}: GetSettings failed: {}",
                path.as_str(),
                e
            );
            return Ok(None);
        }
    };

    let path_str = path.as_str().to_string();
    match decode_saved(path, unsaved, filename, settings) {
        Ok(c) => Ok(Some(c)),
        Err(ConnectionError::MalformedSavedConnection(msg)) => {
            warn!(
                "skipping malformed saved connection at {}: {}",
                path_str, msg
            );
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

async fn fetch_one_brief(
    conn: &Connection,
    path: OwnedObjectPath,
) -> Result<Option<SavedConnectionBrief>> {
    let proxy = match NMSettingsConnectionProxy::builder(conn)
        .path(path.clone())
        .map_err(ConnectionError::Dbus)?
        .build()
        .await
    {
        Ok(p) => p,
        Err(e) => {
            warn!(
                "saved connection {}: failed to build proxy: {}",
                path.as_str(),
                e
            );
            return Ok(None);
        }
    };

    let settings = match proxy.get_settings().await {
        Ok(s) => s,
        Err(e) => {
            warn!(
                "saved connection {}: GetSettings failed: {}",
                path.as_str(),
                e
            );
            return Ok(None);
        }
    };

    let path_str = path.as_str().to_string();
    match decode_saved_brief(path, &settings) {
        Ok(b) => Ok(Some(b)),
        Err(ConnectionError::MalformedSavedConnection(msg)) => {
            warn!(
                "skipping malformed saved connection at {}: {}",
                path_str, msg
            );
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

/// Lists all saved profiles with full summaries (bounded concurrency).
pub(crate) async fn list_saved_connections(conn: &Connection) -> Result<Vec<SavedConnection>> {
    const IN_FLIGHT: usize = 16;

    let settings =
        NMSettingsProxy::new(conn)
            .await
            .map_err(|e| ConnectionError::DbusOperation {
                context: "failed to create NM Settings proxy".into(),
                source: e,
            })?;

    let paths = settings
        .list_connections()
        .await
        .map_err(|e| ConnectionError::DbusOperation {
            context: "failed to list saved connections".into(),
            source: e,
        })?;

    let conn = conn.clone();
    let mut out: Vec<SavedConnection> = stream::iter(paths)
        .map(|path| {
            let conn = conn.clone();
            async move { fetch_one_full(&conn, path).await }
        })
        .buffer_unordered(IN_FLIGHT)
        .filter_map(|r| async move {
            match r {
                Ok(Some(c)) => Some(c),
                Ok(None) => None,
                Err(e) => {
                    warn!("list_saved_connections: {e}");
                    None
                }
            }
        })
        .collect()
        .await;

    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

/// Lists saved profiles with only `connection` identity fields.
pub(crate) async fn list_saved_connections_brief(
    conn: &Connection,
) -> Result<Vec<SavedConnectionBrief>> {
    const IN_FLIGHT: usize = 16;

    let settings =
        NMSettingsProxy::new(conn)
            .await
            .map_err(|e| ConnectionError::DbusOperation {
                context: "failed to create NM Settings proxy".into(),
                source: e,
            })?;

    let paths = settings
        .list_connections()
        .await
        .map_err(|e| ConnectionError::DbusOperation {
            context: "failed to list saved connections".into(),
            source: e,
        })?;

    let conn = conn.clone();
    let mut out: Vec<SavedConnectionBrief> = stream::iter(paths)
        .map(|path| {
            let conn = conn.clone();
            async move { fetch_one_brief(&conn, path).await }
        })
        .buffer_unordered(IN_FLIGHT)
        .filter_map(|r| async move {
            match r {
                Ok(Some(c)) => Some(c),
                Ok(None) => None,
                Err(e) => {
                    warn!("list_saved_connections_brief: {e}");
                    None
                }
            }
        })
        .collect()
        .await;

    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

pub(crate) async fn resolve_saved_path_by_uuid(
    conn: &Connection,
    uuid: &str,
) -> Result<OwnedObjectPath> {
    let settings =
        NMSettingsProxy::new(conn)
            .await
            .map_err(|e| ConnectionError::DbusOperation {
                context: "failed to create NM Settings proxy".into(),
                source: e,
            })?;

    settings
        .get_connection_by_uuid(uuid)
        .await
        .map_err(|_| ConnectionError::SavedConnectionNotFound(uuid.to_string()))
}

pub(crate) async fn get_saved_connection(conn: &Connection, uuid: &str) -> Result<SavedConnection> {
    let path = resolve_saved_path_by_uuid(conn, uuid).await?;
    fetch_one_full(conn, path)
        .await?
        .ok_or_else(|| ConnectionError::MalformedSavedConnection(uuid.to_string()))
}

pub(crate) async fn get_saved_connection_raw(
    conn: &Connection,
    uuid: &str,
) -> Result<HashMap<String, HashMap<String, OwnedValue>>> {
    let path = resolve_saved_path_by_uuid(conn, uuid).await?;
    let proxy = NMSettingsConnectionProxy::builder(conn)
        .path(path)
        .map_err(ConnectionError::Dbus)?
        .build()
        .await
        .map_err(|e| ConnectionError::DbusOperation {
            context: "failed to build Settings.Connection proxy".into(),
            source: e,
        })?;

    proxy
        .get_settings()
        .await
        .map_err(|e| ConnectionError::DbusOperation {
            context: "GetSettings failed".into(),
            source: e,
        })
}

pub(crate) async fn get_saved_connection_secrets(
    conn: &Connection,
    uuid: &str,
    setting_name: &str,
) -> Result<HashMap<String, HashMap<String, OwnedValue>>> {
    let path = resolve_saved_path_by_uuid(conn, uuid).await?;
    let proxy = NMSettingsConnectionProxy::builder(conn)
        .path(path)
        .map_err(ConnectionError::Dbus)?
        .build()
        .await
        .map_err(|e| ConnectionError::DbusOperation {
            context: "failed to build Settings.Connection proxy".into(),
            source: e,
        })?;

    let mut secrets =
        proxy
            .get_secrets(setting_name)
            .await
            .map_err(|e| ConnectionError::DbusOperation {
                context: format!("GetSecrets failed for '{setting_name}'"),
                source: e,
            })?;
    // NM answers with the secrets of every setting in the profile.
    secrets.retain(|name, _| name == setting_name);
    Ok(secrets)
}

/// `GetSettings` with `GetSecrets` merged in for each setting in
/// [`SECRET_KEYS`] the profile has. A setting that fails with `NoSecrets` is
/// skipped; every other error, including a cancelled request, is returned.
pub(crate) async fn get_saved_connection_raw_with_secrets(
    conn: &Connection,
    uuid: &str,
) -> Result<HashMap<String, HashMap<String, OwnedValue>>> {
    let path = resolve_saved_path_by_uuid(conn, uuid).await?;
    let proxy = NMSettingsConnectionProxy::builder(conn)
        .path(path)
        .map_err(ConnectionError::Dbus)?
        .build()
        .await
        .map_err(|e| ConnectionError::DbusOperation {
            context: "failed to build Settings.Connection proxy".into(),
            source: e,
        })?;

    let mut settings = proxy
        .get_settings()
        .await
        .map_err(|e| ConnectionError::DbusOperation {
            context: "GetSettings failed".into(),
            source: e,
        })?;

    for (setting_name, _) in SECRET_KEYS {
        if !settings.contains_key(*setting_name) {
            continue;
        }
        let secrets = match proxy.get_secrets(setting_name).await {
            Ok(secrets) => secrets,
            // NM asks the agents when a setting has nothing stored or needs
            // more, and fails like this when none answers.
            Err(zbus::Error::MethodError(name, _, _))
                if name.as_str() == "org.freedesktop.NetworkManager.AgentManager.NoSecrets" =>
            {
                continue;
            }
            Err(e) => {
                return Err(ConnectionError::DbusOperation {
                    context: format!("GetSecrets failed for '{setting_name}'"),
                    source: e,
                });
            }
        };
        merge_secrets(&mut settings, secrets)?;
    }

    Ok(settings)
}

/// Merges a `GetSecrets` reply into `GetSettings` output.
///
/// WireGuard's `peers` come back holding only `public-key` and the secrets,
/// so each is folded into the stored peer with the same key instead of
/// replacing the array.
fn merge_secrets(
    settings: &mut HashMap<String, HashMap<String, OwnedValue>>,
    secrets: HashMap<String, HashMap<String, OwnedValue>>,
) -> Result<()> {
    for (section, mut entries) in secrets {
        let target = settings.entry(section.clone()).or_default();
        if section == "wireguard" && target.contains_key("peers") && entries.contains_key("peers") {
            let peers = merge_peer_secrets(target, &entries)?;
            entries.insert("peers".into(), peers);
        }
        target.extend(entries);
    }
    Ok(())
}

fn merge_peer_secrets(
    stored: &HashMap<String, OwnedValue>,
    secrets: &HashMap<String, OwnedValue>,
) -> Result<OwnedValue> {
    let mut by_key = HashMap::new();
    for peer in take_dicts(secrets, "peers") {
        if let Some(public_key) = dict_str(peer, "public-key") {
            by_key.insert(public_key, unmodeled_attributes(peer, &["public-key"])?);
        }
    }

    let mut peers = Vec::new();
    for peer in take_dicts(stored, "peers") {
        let mut entry = unmodeled_attributes(peer, &[])?;
        if let Some(secrets) = dict_str(peer, "public-key").and_then(|key| by_key.remove(key)) {
            entry.extend(secrets);
        }
        peers.push(with_attributes(HashMap::new(), &entry));
    }
    Value::from(peers)
        .try_into_owned()
        .map_err(|e| ConnectionError::Dbus(e.into()))
}

pub(crate) async fn delete_saved_connection(conn: &Connection, uuid: &str) -> Result<()> {
    let path = resolve_saved_path_by_uuid(conn, uuid).await?;
    let proxy = NMSettingsConnectionProxy::builder(conn)
        .path(path)
        .map_err(ConnectionError::Dbus)?
        .build()
        .await
        .map_err(|e| ConnectionError::DbusOperation {
            context: "failed to build Settings.Connection proxy".into(),
            source: e,
        })?;

    proxy
        .delete()
        .await
        .map_err(|e| ConnectionError::DbusOperation {
            context: "Delete failed".into(),
            source: e,
        })
}

pub(crate) async fn update_saved_connection(
    conn: &Connection,
    uuid: &str,
    patch: &SettingsPatch,
) -> Result<()> {
    validate_settings_patch_removals(patch)?;

    let path = resolve_saved_path_by_uuid(conn, uuid).await?;
    let proxy = NMSettingsConnectionProxy::builder(conn)
        .path(path)
        .map_err(ConnectionError::Dbus)?
        .build()
        .await
        .map_err(|e| ConnectionError::DbusOperation {
            context: "failed to build Settings.Connection proxy".into(),
            source: e,
        })?;

    let delta = build_settings_patch_delta(patch);
    if delta.is_empty() && patch.remove.is_empty() && !matches!(patch.interface_name, Some(None)) {
        return Ok(());
    }

    let mut settings = proxy
        .get_settings()
        .await
        .map_err(|e| ConnectionError::DbusOperation {
            context: "GetSettings failed before update".into(),
            source: e,
        })?;
    merge_settings_patch_delta(&mut settings, delta);
    apply_settings_patch_removals(&mut settings, patch);

    let unsaved = proxy
        .unsaved()
        .await
        .map_err(|e| ConnectionError::DbusOperation {
            context: "read unsaved property".into(),
            source: e,
        })?;

    if unsaved {
        proxy
            .update_unsaved(settings)
            .await
            .map_err(|e| ConnectionError::DbusOperation {
                context: "UpdateUnsaved failed".into(),
                source: e,
            })?;
    } else {
        proxy
            .update(settings)
            .await
            .map_err(|e| ConnectionError::DbusOperation {
                context: "Update failed".into(),
                source: e,
            })?;
    }

    Ok(())
}

pub(crate) async fn reload_saved_connections(conn: &Connection) -> Result<()> {
    let settings =
        NMSettingsProxy::new(conn)
            .await
            .map_err(|e| ConnectionError::DbusOperation {
                context: "failed to create NM Settings proxy".into(),
                source: e,
            })?;

    let _ok = settings
        .reload_connections()
        .await
        .map_err(|e| ConnectionError::DbusOperation {
            context: "ReloadConnections failed".into(),
            source: e,
        })?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::models::RawSettings;
    use zvariant::Str;

    fn path(suffix: u32) -> OwnedObjectPath {
        OwnedObjectPath::try_from(format!("/org/freedesktop/NetworkManager/Settings/{suffix}"))
            .expect("valid object path")
    }

    fn owned_string_array(values: &[&str]) -> OwnedValue {
        OwnedValue::try_from(zvariant::Value::from(
            values
                .iter()
                .map(|value| (*value).to_string())
                .collect::<Vec<_>>(),
        ))
        .expect("owned string array")
    }

    fn conn_section(uuid: &str, id: &str, ty: &str) -> HashMap<String, OwnedValue> {
        let mut m = HashMap::new();
        m.insert("uuid".into(), OwnedValue::from(Str::from(uuid)));
        m.insert("id".into(), OwnedValue::from(Str::from(id)));
        m.insert("type".into(), OwnedValue::from(Str::from(ty)));
        m.insert("autoconnect".into(), OwnedValue::from(true));
        m.insert("autoconnect-priority".into(), OwnedValue::from(0i32));
        m.insert("timestamp".into(), OwnedValue::from(0u64));
        m
    }

    #[test]
    fn decode_malformed_required_identity_fields() {
        let cases = [
            (HashMap::new(), "missing 'connection' section"),
            (
                HashMap::from([(
                    "connection".into(),
                    HashMap::from([
                        ("id".into(), OwnedValue::from(Str::from("x"))),
                        (
                            "type".into(),
                            OwnedValue::from(Str::from("802-11-wireless")),
                        ),
                    ]),
                )]),
                "missing connection.uuid",
            ),
            (
                HashMap::from([(
                    "connection".into(),
                    HashMap::from([
                        ("uuid".into(), OwnedValue::from(Str::from("u"))),
                        (
                            "type".into(),
                            OwnedValue::from(Str::from("802-11-wireless")),
                        ),
                    ]),
                )]),
                "missing connection.id",
            ),
            (
                HashMap::from([(
                    "connection".into(),
                    HashMap::from([
                        ("uuid".into(), OwnedValue::from(Str::from("u"))),
                        ("id".into(), OwnedValue::from(Str::from("x"))),
                    ]),
                )]),
                "missing connection.type",
            ),
            (
                HashMap::from([(
                    "connection".into(),
                    HashMap::from([
                        ("uuid".into(), OwnedValue::from(42u32)),
                        ("id".into(), OwnedValue::from(Str::from("x"))),
                        (
                            "type".into(),
                            OwnedValue::from(Str::from("802-11-wireless")),
                        ),
                    ]),
                )]),
                "missing connection.uuid",
            ),
        ];

        for (settings, expected) in cases {
            let result = decode_saved(path(1), false, None, settings);
            assert!(matches!(
                result,
                Err(ConnectionError::MalformedSavedConnection(message)) if message == expected
            ));
        }
    }

    #[test]
    fn decode_wifi_open() {
        let mut settings = HashMap::new();
        settings.insert(
            "connection".into(),
            conn_section("u1", "Coffee", "802-11-wireless"),
        );

        let mut w = HashMap::new();
        w.insert(
            "ssid".into(),
            OwnedValue::try_from(zvariant::Array::from(vec![67u8, 111, 102, 102, 101, 101]))
                .expect("ssid array"),
        );
        settings.insert("802-11-wireless".into(), w);

        let c = decode_saved(
            path(2),
            false,
            Some("/etc/NetworkManager/system-connections/coffee.nmconnection".into()),
            settings,
        )
        .unwrap();

        assert_eq!(c.uuid, "u1");
        assert_eq!(c.id, "Coffee");
        match c.summary {
            SettingsSummary::Wifi {
                ref ssid,
                security: None,
                ..
            } => {
                assert_eq!(ssid, "Coffee");
            }
            _ => panic!("expected wifi summary"),
        }
    }

    #[test]
    fn decode_wifi_psk_security() {
        let mut settings = HashMap::new();
        settings.insert(
            "connection".into(),
            conn_section("u2", "Home", "802-11-wireless"),
        );

        let mut w = HashMap::new();
        w.insert(
            "ssid".into(),
            OwnedValue::try_from(zvariant::Array::from(vec![72u8, 111, 109, 101]))
                .expect("ssid array"),
        );
        w.insert(
            "security".into(),
            OwnedValue::from(Str::from("802-11-wireless-security")),
        );
        settings.insert("802-11-wireless".into(), w);

        let mut sec = HashMap::new();
        sec.insert("key-mgmt".into(), OwnedValue::from(Str::from("wpa-psk")));
        sec.insert("psk-flags".into(), OwnedValue::from(1u32));
        sec.insert(
            "psk".into(),
            OwnedValue::from(Str::from("not-a-secret-in-test")),
        );
        settings.insert("802-11-wireless-security".into(), sec);

        let c = decode_saved(path(3), false, None, settings).unwrap();

        match c.summary {
            SettingsSummary::Wifi {
                security: Some(s), ..
            } => {
                assert_eq!(s.key_mgmt, WifiKeyMgmt::WpaPsk);
                assert!(s.has_psk_field);
                assert!(s.psk_agent_owned);
            }
            _ => panic!("expected wifi with security"),
        }
    }

    #[test]
    fn decode_wifi_eap_security_and_optional_fields() {
        let wireless = HashMap::from([
            (
                "ssid".into(),
                OwnedValue::try_from(zvariant::Value::from(b"Enterprise".to_vec()))
                    .expect("owned SSID"),
            ),
            ("mode".into(), OwnedValue::from(Str::from("infrastructure"))),
            ("band".into(), OwnedValue::from(Str::from("a"))),
            ("channel".into(), OwnedValue::from(36u32)),
            (
                "bssid".into(),
                OwnedValue::from(Str::from("00:11:22:33:44:55")),
            ),
            ("hidden".into(), OwnedValue::from(true)),
            (
                "mac-address-randomization".into(),
                OwnedValue::from(Str::from("always")),
            ),
        ]);
        let eap = HashMap::from([("eap".into(), owned_string_array(&["peap", "ttls"]))]);
        let saved = decode_saved(
            path(11),
            false,
            None,
            HashMap::from([
                (
                    "connection".into(),
                    conn_section("eap-u", "Enterprise", "802-11-wireless"),
                ),
                ("802-11-wireless".into(), wireless),
                ("802-1x".into(), eap),
            ]),
        )
        .unwrap();

        let SettingsSummary::Wifi {
            ssid,
            mode,
            security,
            band,
            channel,
            bssid,
            hidden,
            mac_randomization,
        } = saved.summary
        else {
            panic!("expected Wi-Fi summary")
        };
        assert_eq!(ssid, "Enterprise");
        assert_eq!(mode.as_deref(), Some("infrastructure"));
        assert_eq!(band.as_deref(), Some("a"));
        assert_eq!(channel, Some(36));
        assert_eq!(bssid.as_deref(), Some("00:11:22:33:44:55"));
        assert!(hidden);
        assert_eq!(mac_randomization.as_deref(), Some("always"));
        let security = security.expect("EAP security summary");
        assert_eq!(security.key_mgmt, WifiKeyMgmt::WpaEap);
        assert_eq!(security.eap_methods, ["peap", "ttls"]);
    }

    #[test]
    fn decode_vpn_wireguard_service() {
        let mut settings = HashMap::new();
        settings.insert("connection".into(), conn_section("u3", "wg", "vpn"));

        let mut vpn = HashMap::new();
        vpn.insert(
            "service-type".into(),
            OwnedValue::from(Str::from("org.freedesktop.NetworkManager.wireguard")),
        );
        vpn.insert("password-flags".into(), OwnedValue::from(0u32));
        settings.insert("vpn".into(), vpn);

        let mut wg = HashMap::new();
        wg.insert("listen-port".into(), OwnedValue::from(51820u32));
        settings.insert("wireguard".into(), wg);

        let c = decode_saved(path(4), false, None, settings).unwrap();

        match c.summary {
            SettingsSummary::WireGuard {
                listen_port: Some(51820),
                peer_count: 0,
                first_peer_endpoint: None,
                ..
            } => {}
            ref s => panic!("expected wireguard summary, got {s:?}"),
        }
    }

    #[test]
    fn decode_other_type() {
        let mut settings = HashMap::new();
        settings.insert("connection".into(), conn_section("u4", "tun", "tun"));

        let c = decode_saved(path(5), false, None, settings).unwrap();

        match c.summary {
            SettingsSummary::Other { sections } => {
                assert!(sections.contains(&"connection".to_string()));
            }
            _ => panic!("expected other"),
        }
    }

    #[test]
    fn patch_delta_autoconnect() {
        let patch = SettingsPatch {
            autoconnect: Some(false),
            ..Default::default()
        };
        let d = build_settings_patch_delta(&patch);
        assert_eq!(
            d.get("connection").unwrap().get("autoconnect"),
            Some(&OwnedValue::from(false))
        );
    }

    #[test]
    fn patch_delta_merges_into_full_settings() {
        let mut settings = HashMap::new();
        settings.insert(
            "connection".into(),
            conn_section("u5", "Home", "802-11-wireless"),
        );

        let patch = SettingsPatch {
            autoconnect: Some(false),
            ..Default::default()
        };
        let delta = build_settings_patch_delta(&patch);
        merge_settings_patch_delta(&mut settings, delta);

        let conn = settings.get("connection").unwrap();
        assert_eq!(
            owned_to_str(conn.get("type").unwrap()).as_deref(),
            Some("802-11-wireless")
        );
        assert_eq!(conn.get("autoconnect"), Some(&OwnedValue::from(false)));
    }

    #[test]
    fn patch_delta_overlay_merges_section() {
        let mut overlay = HashMap::new();
        let mut inner = HashMap::new();
        inner.insert("foo".into(), OwnedValue::from(Str::from("bar")));
        overlay.insert("ipv4".into(), inner);

        let patch = SettingsPatch {
            raw_overlay: Some(overlay),
            ..Default::default()
        };
        let d = build_settings_patch_delta(&patch);
        assert_eq!(
            owned_to_str(d.get("ipv4").unwrap().get("foo").unwrap()).as_deref(),
            Some("bar")
        );
    }

    #[test]
    fn decode_saved_brief_reads_identity_and_path() {
        let settings = HashMap::from([(
            "connection".into(),
            conn_section("brief-uuid", "Brief Name", "802-3-ethernet"),
        )]);
        let expected_path = path(6);

        let brief = decode_saved_brief(expected_path.clone(), &settings).unwrap();

        assert_eq!(brief.path, expected_path);
        assert_eq!(brief.uuid, "brief-uuid");
        assert_eq!(brief.id, "Brief Name");
        assert_eq!(brief.connection_type, "802-3-ethernet");
    }

    #[test]
    fn decode_saved_brief_rejects_each_missing_identity_field() {
        for (missing, expected) in [
            ("uuid", "missing connection.uuid"),
            ("id", "missing connection.id"),
            ("type", "missing connection.type"),
        ] {
            let mut connection = conn_section("u", "id", "vpn");
            connection.remove(missing);
            let settings = HashMap::from([("connection".into(), connection)]);
            assert!(matches!(
                decode_saved_brief(path(7), &settings),
                Err(ConnectionError::MalformedSavedConnection(message)) if message == expected
            ));
        }

        assert!(matches!(
            decode_saved_brief(path(7), &HashMap::new()),
            Err(ConnectionError::MalformedSavedConnection(message))
                if message == "missing 'connection' section"
        ));
    }

    #[test]
    fn decode_ethernet_summary_and_connection_metadata() {
        let mut connection = conn_section("eth-u", "Wired", "802-3-ethernet");
        connection.insert(
            "interface-name".into(),
            OwnedValue::from(Str::from("enp1s0")),
        );
        connection.insert("autoconnect".into(), OwnedValue::from(false));
        connection.insert("autoconnect-priority".into(), OwnedValue::from(-10i32));
        connection.insert("timestamp".into(), OwnedValue::from(1234u64));
        connection.insert(
            "permissions".into(),
            owned_string_array(&["user:alice:", "user:bob:"]),
        );
        let ethernet = HashMap::from([
            (
                "mac-address".into(),
                OwnedValue::from(Str::from("00:11:22:33:44:55")),
            ),
            ("auto-negotiate".into(), OwnedValue::from(true)),
            ("speed".into(), OwnedValue::from(1000u32)),
            ("mtu".into(), OwnedValue::from(9000u32)),
        ]);
        let saved = decode_saved(
            path(8),
            true,
            Some("/tmp/wired.nmconnection".into()),
            HashMap::from([
                ("connection".into(), connection),
                ("802-3-ethernet".into(), ethernet),
            ]),
        )
        .unwrap();

        assert_eq!(saved.interface_name.as_deref(), Some("enp1s0"));
        assert!(!saved.autoconnect);
        assert_eq!(saved.autoconnect_priority, -10);
        assert_eq!(saved.timestamp_unix, 1234);
        assert_eq!(saved.permissions, ["user:alice:", "user:bob:"]);
        assert!(saved.unsaved);
        assert_eq!(saved.filename.as_deref(), Some("/tmp/wired.nmconnection"));
        assert!(matches!(
            saved.summary,
            SettingsSummary::Ethernet {
                mac_address: Some(ref mac),
                auto_negotiate: Some(true),
                speed_mbps: Some(1000),
                mtu: Some(9000),
            } if mac == "00:11:22:33:44:55"
        ));
    }

    #[test]
    fn decode_connection_metadata_uses_documented_defaults_for_wrong_types() {
        let mut connection = conn_section("defaults-u", "Defaults", "802-3-ethernet");
        connection.insert("interface-name".into(), OwnedValue::from(Str::from("")));
        connection.insert("autoconnect".into(), OwnedValue::from(1u32));
        connection.insert(
            "autoconnect-priority".into(),
            OwnedValue::from(Str::from("high")),
        );
        connection.insert("timestamp".into(), OwnedValue::from(false));
        connection.insert("permissions".into(), OwnedValue::from(7u32));

        let saved = decode_saved(
            path(13),
            false,
            None,
            HashMap::from([("connection".into(), connection)]),
        )
        .unwrap();

        assert_eq!(saved.interface_name, None);
        assert!(saved.autoconnect);
        assert_eq!(saved.autoconnect_priority, 0);
        assert_eq!(saved.timestamp_unix, 0);
        assert!(saved.permissions.is_empty());
    }

    #[test]
    fn decode_generic_vpn_summary_omits_secret_values() {
        let data = zvariant::Dict::from(HashMap::from([
            ("remote".to_string(), "vpn.example.com".to_string()),
            ("cipher".to_string(), "AES-256-GCM".to_string()),
        ]));
        let vpn = HashMap::from([
            (
                "service-type".into(),
                OwnedValue::from(Str::from("org.freedesktop.NetworkManager.openvpn")),
            ),
            ("user-name".into(), OwnedValue::from(Str::from("alice"))),
            ("password-flags".into(), OwnedValue::from(1u32)),
            ("persistent".into(), OwnedValue::from(true)),
            (
                "data".into(),
                OwnedValue::try_from(zvariant::Value::Dict(data)).expect("owned dict"),
            ),
        ]);
        let saved = decode_saved(
            path(9),
            false,
            None,
            HashMap::from([
                ("connection".into(), conn_section("vpn-u", "VPN", "vpn")),
                ("vpn".into(), vpn),
            ]),
        )
        .unwrap();

        assert!(matches!(
            saved.summary,
            SettingsSummary::Vpn {
                ref service_type,
                user_name: Some(ref user),
                password_flags,
                ref data_keys,
                persistent: true,
            } if service_type == "org.freedesktop.NetworkManager.openvpn"
                && user == "alice"
                && password_flags.agent_owned()
                && data_keys == &["cipher".to_string(), "remote".to_string()]
        ));
    }

    #[test]
    fn decode_native_wireguard_summary_checks_port_range() {
        for (port, expected) in [(51820, Some(51820)), (u32::from(u16::MAX) + 1, None)] {
            let wireguard = HashMap::from([
                ("listen-port".into(), OwnedValue::from(port)),
                ("mtu".into(), OwnedValue::from(1420u32)),
                ("fwmark".into(), OwnedValue::from(7u32)),
            ]);
            let saved = decode_saved(
                path(10),
                false,
                None,
                HashMap::from([
                    (
                        "connection".into(),
                        conn_section("wg-u", "WireGuard", "wireguard"),
                    ),
                    ("wireguard".into(), wireguard),
                ]),
            )
            .unwrap();

            assert!(matches!(
                saved.summary,
                SettingsSummary::WireGuard {
                    listen_port,
                    mtu: Some(1420),
                    fwmark: Some(7),
                    peer_count: 0,
                    first_peer_endpoint: None,
                } if listen_port == expected
            ));
        }
    }

    #[test]
    fn decode_native_wireguard_peer_array() {
        let peer: HashMap<String, zvariant::Value<'static>> = HashMap::from([
            (
                "public-key".into(),
                zvariant::Value::Str("peer-public-key".into()),
            ),
            (
                "endpoint".into(),
                zvariant::Value::Str("vpn.example.com:51820".into()),
            ),
        ]);
        let peers =
            OwnedValue::try_from(zvariant::Value::from(vec![peer])).expect("owned peer array");
        let saved = decode_saved(
            path(12),
            false,
            None,
            HashMap::from([
                (
                    "connection".into(),
                    conn_section("wg-peer-u", "WireGuard peer", "wireguard"),
                ),
                ("wireguard".into(), HashMap::from([("peers".into(), peers)])),
            ]),
        )
        .unwrap();

        let SettingsSummary::WireGuard {
            peer_count,
            first_peer_endpoint,
            ..
        } = saved.summary
        else {
            panic!("expected WireGuard summary")
        };
        assert_eq!(peer_count, 1);
        assert_eq!(
            first_peer_endpoint.as_deref(),
            Some("vpn.example.com:51820")
        );
    }

    #[test]
    fn secrets_merge_into_the_stored_peers_by_public_key() {
        let mut settings = HashMap::from([
            (
                "connection".to_string(),
                conn_section("3d6c1b7e-52a9-4f08-b1c4-9e7a0d5f2c63", "wg0", "wireguard"),
            ),
            (
                "wireguard".to_string(),
                HashMap::from([(
                    "peers".to_string(),
                    dict_array(vec![
                        sv_dict(vec![
                            ("public-key", Value::from("first")),
                            ("endpoint", Value::from("192.0.2.1:51820")),
                        ]),
                        sv_dict(vec![
                            ("public-key", Value::from("second")),
                            ("endpoint", Value::from("192.0.2.2:51820")),
                        ]),
                    ]),
                )]),
            ),
        ]);
        let secrets = HashMap::from([(
            "wireguard".to_string(),
            HashMap::from([
                ("private-key".to_string(), owned_str("private")),
                (
                    "peers".to_string(),
                    dict_array(vec![sv_dict(vec![
                        ("public-key", Value::from("second")),
                        ("preshared-key", Value::from("psk")),
                    ])]),
                ),
            ]),
        )]);

        merge_secrets(&mut settings, secrets).expect("secrets merge");

        let wireguard = crate::settings::WireGuardSettings::from_raw_dict(settings)
            .expect("merged profile parses")
            .wireguard;
        assert_eq!(wireguard.private_key.as_deref(), Some("private"));
        let peers = &wireguard.peers;
        assert_eq!(peers.len(), 2);
        assert_eq!(peers[0].endpoint.as_deref(), Some("192.0.2.1:51820"));
        assert_eq!(peers[0].preshared_key, None);
        assert_eq!(peers[1].endpoint.as_deref(), Some("192.0.2.2:51820"));
        assert_eq!(peers[1].preshared_key.as_deref(), Some("psk"));
    }

    #[test]
    fn secrets_merge_next_to_the_stored_keys() {
        let mut settings = HashMap::from([(
            "802-11-wireless-security".to_string(),
            HashMap::from([("key-mgmt".to_string(), owned_str("wpa-psk"))]),
        )]);
        let secrets = HashMap::from([(
            "802-11-wireless-security".to_string(),
            HashMap::from([("psk".to_string(), owned_str("passphrase"))]),
        )]);

        merge_secrets(&mut settings, secrets).expect("secrets merge");

        assert_eq!(
            settings["802-11-wireless-security"],
            HashMap::from([
                ("key-mgmt".to_string(), owned_str("wpa-psk")),
                ("psk".to_string(), owned_str("passphrase")),
            ])
        );
    }

    #[derive(Debug, zbus::DBusError)]
    #[zbus(prefix = "org.freedesktop.NetworkManager.AgentManager")]
    enum AgentManagerDBusError {
        NoSecrets(String),
        UserCanceled(String),
    }

    struct FakeSettings;

    #[zbus::interface(name = "org.freedesktop.NetworkManager.Settings")]
    impl FakeSettings {
        fn get_connection_by_uuid(&self, _uuid: &str) -> OwnedObjectPath {
            path(1)
        }
    }

    /// A WPA-EAP profile that answers `GetSecrets` through `secrets`.
    struct FakeProfile {
        secrets: fn(&str) -> std::result::Result<RawSettings, AgentManagerDBusError>,
    }

    #[zbus::interface(name = "org.freedesktop.NetworkManager.Settings.Connection")]
    impl FakeProfile {
        fn get_settings(&self) -> RawSettings {
            HashMap::from([
                (
                    "802-11-wireless-security".to_string(),
                    HashMap::from([("key-mgmt".to_string(), owned_str("wpa-eap"))]),
                ),
                (
                    "802-1x".to_string(),
                    HashMap::from([("identity".to_string(), owned_str("user"))]),
                ),
            ])
        }

        fn get_secrets(
            &self,
            setting_name: &str,
        ) -> std::result::Result<RawSettings, AgentManagerDBusError> {
            (self.secrets)(setting_name)
        }
    }

    fn eap_password() -> RawSettings {
        HashMap::from([(
            "802-1x".to_string(),
            HashMap::from([("password".to_string(), owned_str("eap password"))]),
        )])
    }

    /// Connects to a private peer serving one [`FakeProfile`]. The second
    /// connection is the peer, which has to outlive the calls.
    async fn connect_to_profile(
        secrets: fn(&str) -> std::result::Result<RawSettings, AgentManagerDBusError>,
    ) -> (Connection, Connection) {
        #[cfg(not(feature = "tokio"))]
        use std::os::unix::net::UnixStream;
        #[cfg(feature = "tokio")]
        use tokio::net::UnixStream;

        let (client_socket, peer_socket) = UnixStream::pair().expect("socketpair");
        // Serving the objects at build time makes `build()` wait till the
        // peer's object server is listening, so a call can't arrive before it.
        let peer = zbus::connection::Builder::unix_stream(peer_socket)
            .server(zbus::Guid::generate())
            .expect("p2p server guid")
            .p2p()
            .serve_at("/org/freedesktop/NetworkManager/Settings", FakeSettings)
            .expect("serving the settings object")
            .serve_at(path(1), FakeProfile { secrets })
            .expect("serving the profile object")
            .build();
        let client = zbus::connection::Builder::unix_stream(client_socket)
            .p2p()
            .method_timeout(std::time::Duration::from_secs(5))
            .build();
        let (peer, client) = futures::join!(peer, client);
        (
            client.expect("p2p client connection"),
            peer.expect("p2p server connection"),
        )
    }

    /// NetworkManager answers `GetSecrets` with the secrets of every setting
    /// in the profile.
    #[tokio::test(flavor = "multi_thread")]
    async fn reading_one_settings_secrets_leaves_out_the_others() {
        let (conn, _peer) = connect_to_profile(|_| {
            let mut secrets = eap_password();
            secrets.insert(
                "802-11-wireless-security".into(),
                HashMap::from([("psk".to_string(), owned_str("passphrase"))]),
            );
            Ok(secrets)
        })
        .await;

        let secrets = get_saved_connection_secrets(&conn, "uuid", "802-11-wireless-security")
            .await
            .expect("secrets read");

        assert_eq!(
            secrets,
            HashMap::from([(
                "802-11-wireless-security".to_string(),
                HashMap::from([("psk".to_string(), owned_str("passphrase"))]),
            )])
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_setting_without_secrets_does_not_fail_the_load() {
        let (conn, _peer) = connect_to_profile(|setting_name| match setting_name {
            "802-1x" => Ok(eap_password()),
            _ => Err(AgentManagerDBusError::NoSecrets("No agents".into())),
        })
        .await;

        let settings = get_saved_connection_raw_with_secrets(&conn, "uuid")
            .await
            .expect("profile loads");

        assert_eq!(settings["802-1x"]["password"], owned_str("eap password"));
        assert!(!settings["802-11-wireless-security"].contains_key("psk"));
    }

    /// Skipping a cancelled setting would load the profile without its secret,
    /// and the next secret edit would delete it from NetworkManager.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_cancelled_secret_request_fails_the_load() {
        let (conn, _peer) = connect_to_profile(|setting_name| match setting_name {
            "802-1x" => Ok(eap_password()),
            _ => Err(AgentManagerDBusError::UserCanceled("User canceled".into())),
        })
        .await;

        let error = get_saved_connection_raw_with_secrets(&conn, "uuid")
            .await
            .expect_err("a cancelled request must not load the profile");

        assert!(
            matches!(
                &error,
                ConnectionError::DbusOperation {
                    source: zbus::Error::MethodError(name, _, _),
                    ..
                } if name.as_str() == "org.freedesktop.NetworkManager.AgentManager.UserCanceled"
            ),
            "{error:?}"
        );
    }

    #[test]
    fn decode_mobile_and_bluetooth_summaries() {
        let gsm = decode_summary(
            "gsm",
            &HashMap::from([(
                "gsm".into(),
                HashMap::from([
                    ("apn".into(), OwnedValue::from(Str::from("internet"))),
                    ("username".into(), OwnedValue::from(Str::from("mobile"))),
                    ("password-flags".into(), OwnedValue::from(1u32)),
                    ("pin-flags".into(), OwnedValue::from(2u32)),
                ]),
            )]),
        );
        assert!(matches!(
            gsm,
            SettingsSummary::Gsm {
                apn: Some(ref apn),
                user_name: Some(ref user),
                password_flags: 1,
                pin_flags: 2,
            } if apn == "internet" && user == "mobile"
        ));

        let cdma = decode_summary(
            "cdma",
            &HashMap::from([(
                "cdma".into(),
                HashMap::from([
                    ("number".into(), OwnedValue::from(Str::from("#777"))),
                    ("username".into(), OwnedValue::from(Str::from("carrier"))),
                    ("password-flags".into(), OwnedValue::from(1u32)),
                ]),
            )]),
        );
        assert!(matches!(
            cdma,
            SettingsSummary::Cdma {
                number: Some(ref number),
                user_name: Some(ref user),
                password_flags: 1,
            } if number == "#777" && user == "carrier"
        ));

        let bluetooth = decode_summary(
            "bluetooth",
            &HashMap::from([(
                "bluetooth".into(),
                HashMap::from([(
                    "bdaddr".into(),
                    OwnedValue::from(Str::from("00:11:22:33:44:55")),
                )]),
            )]),
        );
        assert!(matches!(
            bluetooth,
            SettingsSummary::Bluetooth { ref bdaddr, ref bt_type }
                if bdaddr == "00:11:22:33:44:55" && bt_type == "panu"
        ));
    }

    #[test]
    fn patch_delta_empty_patch_is_empty() {
        assert!(build_settings_patch_delta(&SettingsPatch::default()).is_empty());
    }

    #[test]
    fn patch_delta_serializes_all_typed_fields_and_interface_name() {
        let patch = SettingsPatch {
            autoconnect: Some(false),
            autoconnect_priority: Some(-42),
            id: Some("Renamed".into()),
            interface_name: Some(Some("wlan9".into())),
            raw_overlay: None,
            remove: Vec::new(),
        };
        let delta = build_settings_patch_delta(&patch);
        let connection = delta.get("connection").unwrap();

        assert_eq!(
            owned_to_bool(connection.get("autoconnect").unwrap()),
            Some(false)
        );
        assert_eq!(
            owned_to_i32(connection.get("autoconnect-priority").unwrap()),
            Some(-42)
        );
        assert_eq!(
            owned_to_str(connection.get("id").unwrap()).as_deref(),
            Some("Renamed")
        );
        assert_eq!(
            owned_to_str(connection.get("interface-name").unwrap()).as_deref(),
            Some("wlan9")
        );
    }

    #[test]
    fn interface_name_none_removes_saved_key() {
        let mut connection = conn_section("iface-u", "Original", "802-3-ethernet");
        connection.insert("interface-name".into(), owned_str("eth0"));
        let mut settings = HashMap::from([("connection".into(), connection)]);
        let patch = SettingsPatch {
            interface_name: Some(None),
            ..Default::default()
        };

        assert!(build_settings_patch_delta(&patch).is_empty());
        apply_settings_patch_removals(&mut settings, &patch);

        assert!(!settings["connection"].contains_key("interface-name"));
        assert_eq!(
            owned_to_str(settings["connection"].get("id").unwrap()).as_deref(),
            Some("Original")
        );
    }

    #[test]
    fn raw_overlay_has_documented_precedence_over_typed_fields() {
        let overlay = HashMap::from([(
            "connection".into(),
            HashMap::from([
                ("autoconnect".into(), OwnedValue::from(true)),
                ("id".into(), OwnedValue::from(Str::from("Overlay Name"))),
            ]),
        )]);
        let patch = SettingsPatch {
            autoconnect: Some(false),
            id: Some("Typed Name".into()),
            raw_overlay: Some(overlay),
            ..Default::default()
        };
        let delta = build_settings_patch_delta(&patch);
        let connection = delta.get("connection").unwrap();

        assert_eq!(
            owned_to_bool(connection.get("autoconnect").unwrap()),
            Some(true)
        );
        assert_eq!(
            owned_to_str(connection.get("id").unwrap()).as_deref(),
            Some("Overlay Name")
        );
    }

    #[test]
    fn merge_patch_creates_missing_sections_without_losing_existing_values() {
        let mut settings = HashMap::from([(
            "connection".into(),
            conn_section("merge-u", "Original", "802-3-ethernet"),
        )]);
        let delta = HashMap::from([(
            "ipv4".into(),
            HashMap::from([("method".into(), OwnedValue::from(Str::from("manual")))]),
        )]);

        merge_settings_patch_delta(&mut settings, delta);

        assert_eq!(
            owned_to_str(settings["connection"].get("id").unwrap()).as_deref(),
            Some("Original")
        );
        assert_eq!(
            owned_to_str(settings["ipv4"].get("method").unwrap()).as_deref(),
            Some("manual")
        );
    }

    fn legacy_and_current_ip_keys() -> HashMap<String, OwnedValue> {
        HashMap::from([
            ("method".into(), owned_str("manual")),
            ("gateway".into(), owned_str("modern")),
            ("address-data".into(), owned_str("modern")),
            ("addresses".into(), owned_str("legacy")),
            ("route-data".into(), owned_str("modern")),
            ("routes".into(), owned_str("legacy")),
            ("dns-data".into(), owned_str("modern")),
            ("dns".into(), owned_str("legacy")),
        ])
    }

    #[test]
    fn setting_a_current_ip_key_drops_the_legacy_key_the_daemon_would_read() {
        for (key, legacy, kept) in [
            ("address-data", "addresses", ["routes", "dns"]),
            ("gateway", "addresses", ["routes", "dns"]),
            ("route-data", "routes", ["addresses", "dns"]),
            ("dns-data", "dns", ["addresses", "routes"]),
        ] {
            for section in ["ipv4", "ipv6"] {
                let mut settings =
                    HashMap::from([(section.to_string(), legacy_and_current_ip_keys())]);
                let delta = HashMap::from([(
                    section.to_string(),
                    HashMap::from([(key.to_string(), owned_str("edited"))]),
                )]);

                merge_settings_patch_delta(&mut settings, delta);

                let merged = &settings[section];
                assert_eq!(
                    owned_to_str(&merged[key]).as_deref(),
                    Some("edited"),
                    "{section}.{key}"
                );
                assert!(!merged.contains_key(legacy), "{section}.{legacy} kept");
                for other in kept {
                    assert!(merged.contains_key(other), "{section}.{other} dropped");
                }
            }
        }
    }

    #[test]
    fn setting_the_assigned_mac_drops_the_cloned_mac_the_daemon_would_read() {
        for section in ["802-3-ethernet", "802-11-wireless"] {
            let mut settings = HashMap::from([(
                section.to_string(),
                HashMap::from([
                    (
                        "assigned-mac-address".to_string(),
                        owned_str("02:00:00:00:00:01"),
                    ),
                    (
                        "cloned-mac-address".to_string(),
                        OwnedValue::try_from(Value::from(vec![2u8, 0, 0, 0, 0, 1])).unwrap(),
                    ),
                ]),
            )]);
            let delta = HashMap::from([(
                section.to_string(),
                HashMap::from([("assigned-mac-address".to_string(), owned_str("random"))]),
            )]);

            merge_settings_patch_delta(&mut settings, delta);

            assert_eq!(
                owned_to_str(&settings[section]["assigned-mac-address"]).as_deref(),
                Some("random")
            );
            assert!(!settings[section].contains_key("cloned-mac-address"));
        }
    }

    #[test]
    fn a_patch_that_sets_the_legacy_key_itself_keeps_it() {
        let mut settings = HashMap::from([("ipv4".to_string(), legacy_and_current_ip_keys())]);
        let delta = HashMap::from([(
            "ipv4".to_string(),
            HashMap::from([
                ("address-data".to_string(), owned_str("edited")),
                ("addresses".to_string(), owned_str("edited legacy")),
            ]),
        )]);

        merge_settings_patch_delta(&mut settings, delta);

        assert_eq!(
            owned_to_str(&settings["ipv4"]["addresses"]).as_deref(),
            Some("edited legacy")
        );
    }

    #[test]
    fn removing_the_gateway_drops_the_legacy_addresses_that_repeat_it() {
        let mut settings = HashMap::from([("ipv4".to_string(), legacy_and_current_ip_keys())]);
        let patch = SettingsPatch {
            remove: vec![("ipv4".into(), "gateway".into())],
            ..Default::default()
        };

        apply_settings_patch_removals(&mut settings, &patch);

        assert!(!settings["ipv4"].contains_key("gateway"));
        assert!(!settings["ipv4"].contains_key("addresses"));
        assert!(settings["ipv4"].contains_key("address-data"));
    }

    #[test]
    fn patch_removals_run_after_merge_and_keep_unrelated_keys() {
        let mut settings = HashMap::from([
            (
                "connection".into(),
                conn_section("remove-u", "Original", "802-3-ethernet"),
            ),
            (
                "ipv4".into(),
                HashMap::from([
                    ("method".into(), owned_str("manual")),
                    ("gateway".into(), owned_str("192.0.2.1")),
                    ("dns".into(), owned_str("192.0.2.53")),
                ]),
            ),
        ]);
        let overlay = HashMap::from([(
            "ipv4".into(),
            HashMap::from([("method".into(), owned_str("auto"))]),
        )]);
        let patch = SettingsPatch {
            raw_overlay: Some(overlay),
            remove: vec![
                ("ipv4".into(), "gateway".into()),
                ("ipv4".into(), "dns".into()),
            ],
            ..Default::default()
        };

        merge_settings_patch_delta(&mut settings, build_settings_patch_delta(&patch));
        apply_settings_patch_removals(&mut settings, &patch);

        assert_eq!(
            owned_to_str(settings["ipv4"].get("method").unwrap()).as_deref(),
            Some("auto")
        );
        assert!(!settings["ipv4"].contains_key("gateway"));
        assert!(!settings["ipv4"].contains_key("dns"));
        assert_eq!(
            owned_to_str(settings["connection"].get("id").unwrap()).as_deref(),
            Some("Original")
        );
    }

    #[test]
    fn patch_removal_with_empty_key_removes_whole_section() {
        let mut settings = HashMap::from([
            (
                "connection".into(),
                conn_section("section-u", "Original", "802-3-ethernet"),
            ),
            (
                "ipv4".into(),
                HashMap::from([("method".into(), owned_str("manual"))]),
            ),
            (
                "ipv6".into(),
                HashMap::from([("method".into(), owned_str("auto"))]),
            ),
        ]);
        let patch = SettingsPatch {
            remove: vec![("ipv4".to_string(), String::new())],
            ..Default::default()
        };

        apply_settings_patch_removals(&mut settings, &patch);

        assert!(!settings.contains_key("ipv4"));
        assert!(settings.contains_key("ipv6"));
        assert!(settings.contains_key("connection"));
    }

    #[test]
    fn patch_removals_ignore_missing_sections_and_keys() {
        let mut settings = HashMap::from([(
            "ipv4".into(),
            HashMap::from([("method".into(), owned_str("auto"))]),
        )]);
        let patch = SettingsPatch {
            remove: vec![
                ("ipv4".into(), "gateway".into()),
                ("ipv6".into(), "dns".into()),
                ("missing".into(), String::new()),
            ],
            ..Default::default()
        };

        apply_settings_patch_removals(&mut settings, &patch);

        assert_eq!(
            owned_to_str(settings["ipv4"].get("method").unwrap()).as_deref(),
            Some("auto")
        );
        assert!(!settings.contains_key("ipv6"));
        assert!(!settings.contains_key("missing"));
    }

    #[test]
    fn patch_removal_takes_precedence_over_overlay() {
        let mut settings = HashMap::from([(
            "ipv4".into(),
            HashMap::from([
                ("method".into(), owned_str("manual")),
                ("gateway".into(), owned_str("192.0.2.1")),
            ]),
        )]);
        let overlay = HashMap::from([(
            "ipv4".into(),
            HashMap::from([("gateway".into(), owned_str("192.0.2.254"))]),
        )]);
        let patch = SettingsPatch {
            raw_overlay: Some(overlay),
            remove: vec![("ipv4".into(), "gateway".into())],
            ..Default::default()
        };

        merge_settings_patch_delta(&mut settings, build_settings_patch_delta(&patch));
        apply_settings_patch_removals(&mut settings, &patch);

        assert!(!settings["ipv4"].contains_key("gateway"));
    }

    #[test]
    fn removing_ip_keys_also_removes_paired_representations() {
        let mut settings = HashMap::from([
            (
                "ipv4".into(),
                HashMap::from([
                    ("method".into(), owned_str("manual")),
                    ("address-data".into(), owned_str("modern")),
                    ("addresses".into(), owned_str("legacy")),
                    ("route-data".into(), owned_str("modern")),
                    ("routes".into(), owned_str("legacy")),
                    ("dns-data".into(), owned_str("modern")),
                    ("dns".into(), owned_str("legacy")),
                ]),
            ),
            (
                "ipv6".into(),
                HashMap::from([
                    ("method".into(), owned_str("manual")),
                    ("address-data".into(), owned_str("modern")),
                    ("addresses".into(), owned_str("legacy")),
                    ("route-data".into(), owned_str("modern")),
                    ("routes".into(), owned_str("legacy")),
                    ("dns-data".into(), owned_str("modern")),
                    ("dns".into(), owned_str("legacy")),
                ]),
            ),
        ]);
        let patch = SettingsPatch {
            remove: vec![
                ("ipv4".into(), "address-data".into()),
                ("ipv4".into(), "dns".into()),
                ("ipv6".into(), "route-data".into()),
                ("ipv6".into(), "dns-data".into()),
            ],
            ..Default::default()
        };

        apply_settings_patch_removals(&mut settings, &patch);

        assert!(!settings["ipv4"].contains_key("address-data"));
        assert!(!settings["ipv4"].contains_key("addresses"));
        assert!(!settings["ipv4"].contains_key("dns-data"));
        assert!(!settings["ipv4"].contains_key("dns"));
        assert!(settings["ipv4"].contains_key("route-data"));
        assert!(settings["ipv4"].contains_key("routes"));
        assert!(settings["ipv6"].contains_key("address-data"));
        assert!(settings["ipv6"].contains_key("addresses"));
        assert!(!settings["ipv6"].contains_key("route-data"));
        assert!(!settings["ipv6"].contains_key("routes"));
        assert!(!settings["ipv6"].contains_key("dns-data"));
        assert!(!settings["ipv6"].contains_key("dns"));
    }

    #[test]
    fn patch_removals_prune_sections_left_empty() {
        let mut settings = HashMap::from([
            (
                "connection".into(),
                conn_section("prune-u", "Original", "802-11-wireless"),
            ),
            (
                "802-11-wireless-security".into(),
                HashMap::from([("key-mgmt".into(), owned_str("wpa-psk"))]),
            ),
            (
                "ipv4".into(),
                HashMap::from([("method".into(), owned_str("manual"))]),
            ),
        ]);
        let patch = SettingsPatch {
            remove: vec![
                ("802-11-wireless-security".into(), "key-mgmt".into()),
                ("ipv4".into(), "method".into()),
            ],
            ..Default::default()
        };

        apply_settings_patch_removals(&mut settings, &patch);

        assert!(settings.contains_key("connection"));
        assert!(!settings.contains_key("802-11-wireless-security"));
        assert!(!settings.contains_key("ipv4"));
    }

    #[test]
    fn protected_connection_removals_are_rejected() {
        for (section, key) in [
            ("connection", ""),
            ("connection", "uuid"),
            ("connection", "id"),
            ("connection", "type"),
        ] {
            let patch = SettingsPatch {
                remove: vec![(section.to_string(), key.to_string())],
                ..Default::default()
            };
            let error = validate_settings_patch_removals(&patch)
                .expect_err("protected connection key removal must fail");

            assert!(
                matches!(
                    error,
                    ConnectionError::InvalidInput { ref field, ref reason }
                        if field == "SettingsPatch::remove" && reason.contains("cannot remove")
                ),
                "expected InvalidInput for {section}.{key}, got {error:?}"
            );
        }
    }

    #[test]
    fn non_structural_connection_removals_are_allowed() {
        let patch = SettingsPatch {
            remove: vec![
                ("connection".into(), "interface-name".into()),
                ("ipv4".into(), "dns".into()),
            ],
            ..Default::default()
        };

        assert!(validate_settings_patch_removals(&patch).is_ok());
    }

    /// Builds an `a{sv}` entry as it arrives from D-Bus: string keys with
    /// variant-boxed values.
    fn sv_dict(entries: Vec<(&str, Value<'static>)>) -> Value<'static> {
        let mut dict = Dict::new(&zvariant::Signature::Str, &zvariant::Signature::Variant);
        for (key, value) in entries {
            dict.append(Value::from(key.to_string()), Value::Value(Box::new(value)))
                .expect("string key with variant value");
        }
        Value::Dict(dict)
    }

    /// Builds an `aa{sv}` array such as `address-data` or `route-data`.
    fn dict_array(entries: Vec<Value<'static>>) -> OwnedValue {
        let element =
            zvariant::Signature::dict(zvariant::Signature::Str, zvariant::Signature::Variant);
        let mut array = zvariant::Array::new(&element);
        for entry in entries {
            array.append(entry).expect("dict entry");
        }
        OwnedValue::try_from(Value::Array(array)).expect("owned dict array")
    }

    fn owned_str(value: &str) -> OwnedValue {
        OwnedValue::from(Str::from(value))
    }

    fn v4(address: &str) -> Ipv4Addr {
        address.parse().expect("IPv4 literal")
    }

    fn v6(address: &str) -> Ipv6Addr {
        address.parse().expect("IPv6 literal")
    }

    fn decode_with_ip(
        ipv4: Option<HashMap<String, OwnedValue>>,
        ipv6: Option<HashMap<String, OwnedValue>>,
    ) -> SavedConnection {
        let mut settings = HashMap::from([(
            "connection".to_string(),
            conn_section("ip-u", "IP settings", "802-3-ethernet"),
        )]);
        if let Some(ipv4) = ipv4 {
            settings.insert("ipv4".into(), ipv4);
        }
        if let Some(ipv6) = ipv6 {
            settings.insert("ipv6".into(), ipv6);
        }
        decode_saved(path(20), false, None, settings).unwrap()
    }

    #[test]
    fn decode_ipv4_settings_reads_typed_addresses_dns_and_routes() {
        let ipv4 = HashMap::from([
            ("method".to_string(), owned_str("manual")),
            (
                "address-data".to_string(),
                dict_array(vec![
                    sv_dict(vec![
                        ("address", Value::from("10.0.0.5")),
                        ("prefix", Value::from(24u32)),
                    ]),
                    sv_dict(vec![
                        ("address", Value::from("192.168.1.2")),
                        ("prefix", Value::from(16u32)),
                    ]),
                ]),
            ),
            ("gateway".to_string(), owned_str("10.0.0.1")),
            (
                "dns-data".to_string(),
                owned_string_array(&["10.0.0.53", "1.1.1.1#one.one.one.one"]),
            ),
            (
                "dns-search".to_string(),
                owned_string_array(&["example.com"]),
            ),
            (
                "route-data".to_string(),
                dict_array(vec![
                    sv_dict(vec![
                        ("dest", Value::from("10.10.0.0")),
                        ("prefix", Value::from(16u32)),
                        ("next-hop", Value::from("10.0.0.254")),
                        ("metric", Value::from(100u32)),
                    ]),
                    sv_dict(vec![
                        ("dest", Value::from("10.20.0.0")),
                        ("prefix", Value::from(24u32)),
                    ]),
                ]),
            ),
            ("never-default".to_string(), OwnedValue::from(true)),
            ("ignore-auto-dns".to_string(), OwnedValue::from(true)),
        ]);

        let saved = decode_with_ip(Some(ipv4), None);
        assert!(saved.ipv6.is_none());
        let ipv4 = saved.ipv4.expect("ipv4 section");

        assert_eq!(ipv4.method, IpMethod::Manual);
        assert_eq!(
            ipv4.addresses,
            vec![
                IpAddress::new(v4("10.0.0.5"), 24),
                IpAddress::new(v4("192.168.1.2"), 16),
            ]
        );
        assert_eq!(ipv4.gateway, Some(v4("10.0.0.1")));
        assert_eq!(ipv4.dns, vec![v4("10.0.0.53"), v4("1.1.1.1")]);
        assert_eq!(ipv4.dns_search, vec!["example.com"]);
        // NM's wire key is `next-hop`; reading `next_hop` silently dropped every gateway.
        assert_eq!(
            ipv4.routes,
            vec![
                IpRoute {
                    dest: IpAddress::new(v4("10.10.0.0"), 16),
                    next_hop: Some(v4("10.0.0.254")),
                    metric: Some(100),
                },
                IpRoute::new(IpAddress::new(v4("10.20.0.0"), 24)),
            ]
        );
        assert!(ipv4.never_default);
        assert!(ipv4.ignore_auto_dns);
    }

    #[test]
    fn decode_ipv6_settings_reads_typed_addresses_dns_and_routes() {
        let ipv6 = HashMap::from([
            ("method".to_string(), owned_str("manual")),
            (
                "address-data".to_string(),
                dict_array(vec![sv_dict(vec![
                    ("address", Value::from("fd00::5")),
                    ("prefix", Value::from(64u32)),
                ])]),
            ),
            ("gateway".to_string(), owned_str("fd00::1")),
            (
                "dns-data".to_string(),
                owned_string_array(&[
                    "fd00::53",
                    "dns+tls://[2606:4700:4700::1111]:853#one.one.one.one",
                ]),
            ),
            (
                "route-data".to_string(),
                dict_array(vec![sv_dict(vec![
                    ("dest", Value::from("fd01::")),
                    ("prefix", Value::from(48u32)),
                    ("next-hop", Value::from("fd00::fe")),
                ])]),
            ),
        ]);

        let saved = decode_with_ip(None, Some(ipv6));
        assert!(saved.ipv4.is_none());
        let ipv6 = saved.ipv6.expect("ipv6 section");

        assert_eq!(ipv6.method, IpMethod::Manual);
        assert_eq!(ipv6.addresses, vec![IpAddress::new(v6("fd00::5"), 64)]);
        assert_eq!(ipv6.gateway, Some(v6("fd00::1")));
        assert_eq!(ipv6.dns, vec![v6("fd00::53"), v6("2606:4700:4700::1111")]);
        assert!(ipv6.dns_search.is_empty());
        assert_eq!(
            ipv6.routes,
            vec![IpRoute {
                dest: IpAddress::new(v6("fd01::"), 48),
                next_hop: Some(v6("fd00::fe")),
                metric: None,
            }]
        );
        assert!(!ipv6.never_default);
        assert!(!ipv6.ignore_auto_dns);
    }

    #[test]
    fn decode_ip_settings_uses_documented_defaults_for_absent_keys() {
        let ipv6 = HashMap::from([("method".to_string(), owned_str("dhcp"))]);
        let saved = decode_with_ip(Some(HashMap::new()), Some(ipv6));

        let ipv4 = saved.ipv4.expect("ipv4 section");
        assert_eq!(ipv4.method, IpMethod::Auto);
        assert!(ipv4.addresses.is_empty());
        assert_eq!(ipv4.gateway, None);
        assert!(ipv4.dns.is_empty());
        assert!(ipv4.dns_search.is_empty());
        assert!(ipv4.routes.is_empty());
        assert!(!ipv4.never_default);
        assert!(!ipv4.ignore_auto_dns);

        assert_eq!(saved.ipv6.expect("ipv6 section").method, IpMethod::Dhcp);
        assert_eq!(
            IpMethod::from("wat".to_string()),
            IpMethod::Other("wat".into())
        );
    }

    #[test]
    fn decode_ip_settings_drops_malformed_entries_and_keeps_the_rest() {
        let ipv4 = HashMap::from([
            ("method".to_string(), owned_str("manual")),
            (
                "address-data".to_string(),
                dict_array(vec![
                    // Not an address at all.
                    sv_dict(vec![
                        ("address", Value::from("300.1.1.1")),
                        ("prefix", Value::from(24u32)),
                    ]),
                    // Wrong family for an ipv4 section.
                    sv_dict(vec![
                        ("address", Value::from("fd00::1")),
                        ("prefix", Value::from(64u32)),
                    ]),
                    // Missing prefix.
                    sv_dict(vec![("address", Value::from("10.0.0.7"))]),
                    // Prefix out of range.
                    sv_dict(vec![
                        ("address", Value::from("10.0.0.8")),
                        ("prefix", Value::from(33u32)),
                    ]),
                    sv_dict(vec![
                        ("address", Value::from("10.0.0.9")),
                        ("prefix", Value::from(24u32)),
                    ]),
                ]),
            ),
            ("gateway".to_string(), owned_str("not-a-gateway")),
            (
                "dns-data".to_string(),
                owned_string_array(&["8.8.8.8", "nope", "dns+tls://[fd00::53]:853"]),
            ),
            (
                "route-data".to_string(),
                dict_array(vec![
                    // Bad next hop drops the whole route.
                    sv_dict(vec![
                        ("dest", Value::from("10.10.0.0")),
                        ("prefix", Value::from(16u32)),
                        ("next-hop", Value::from("bogus")),
                    ]),
                    // Missing dest.
                    sv_dict(vec![("prefix", Value::from(16u32))]),
                    sv_dict(vec![
                        ("dest", Value::from("10.30.0.0")),
                        ("prefix", Value::from(16u32)),
                        ("metric", Value::from(50u32)),
                    ]),
                ]),
            ),
        ]);

        let ipv4 = decode_with_ip(Some(ipv4), None).ipv4.expect("ipv4 section");

        assert_eq!(ipv4.addresses, vec![IpAddress::new(v4("10.0.0.9"), 24)]);
        assert_eq!(ipv4.gateway, None);
        assert_eq!(ipv4.dns, vec![v4("8.8.8.8")]);
        assert_eq!(
            ipv4.routes,
            vec![IpRoute {
                dest: IpAddress::new(v4("10.30.0.0"), 16),
                next_hop: None,
                metric: Some(50),
            }]
        );
    }

    #[test]
    fn decode_ip_settings_falls_back_to_legacy_dns_arrays() {
        // Non-palindromic addresses catch octet reversal (see `ConnectionBuilder::ipv4_dns`).
        let v4_servers = [v4("10.2.0.1"), v4("192.168.10.53")];
        let legacy_v4: Vec<u32> = v4_servers
            .iter()
            .map(|server| u32::from_ne_bytes(server.octets()))
            .collect();
        let v6_servers = [v6("fd00::53"), v6("2001:db8::1")];
        let legacy_v6: Vec<Vec<u8>> = v6_servers
            .iter()
            .map(|server| server.octets().to_vec())
            .collect();

        let ipv4 = HashMap::from([(
            "dns".to_string(),
            OwnedValue::try_from(Value::from(legacy_v4)).expect("owned au"),
        )]);
        let ipv6 = HashMap::from([(
            "dns".to_string(),
            OwnedValue::try_from(Value::from(legacy_v6)).expect("owned aay"),
        )]);

        let saved = decode_with_ip(Some(ipv4), Some(ipv6));
        assert_eq!(saved.ipv4.expect("ipv4 section").dns, v4_servers);
        assert_eq!(saved.ipv6.expect("ipv6 section").dns, v6_servers);
    }

    #[test]
    fn decode_ip_settings_prefers_dns_data_over_legacy_dns() {
        let ipv4 = HashMap::from([
            (
                "dns".to_string(),
                OwnedValue::try_from(Value::from(vec![u32::from_ne_bytes([10, 2, 0, 1])]))
                    .expect("owned au"),
            ),
            ("dns-data".to_string(), owned_string_array(&["10.2.0.2"])),
        ]);

        let ipv4 = decode_with_ip(Some(ipv4), None).ipv4.expect("ipv4 section");
        assert_eq!(ipv4.dns, [v4("10.2.0.2")]);
    }

    #[test]
    fn dns_server_address_keeps_only_the_address() {
        for (raw, expected) in [
            ("1.1.1.1", "1.1.1.1"),
            ("1.1.1.1#one.one.one.one", "1.1.1.1"),
            ("2606:4700:4700::1111", "2606:4700:4700::1111"),
            ("dns+udp://1.1.1.1", "1.1.1.1"),
            ("dns+tls://1.1.1.1:853#one.one.one.one", "1.1.1.1"),
            (
                "dns+tls://[2606:4700:4700::1111]:853#one.one.one.one",
                "2606:4700:4700::1111",
            ),
            ("dns+udp://[fd00::53]", "fd00::53"),
        ] {
            assert_eq!(dns_server_address(raw), expected, "{raw}");
        }
    }

    #[test]
    fn get_property_reads_any_key_with_its_type() {
        use crate::api::models::{Property, properties};

        let mut conn = conn_section("prop-u", "Props", "802-3-ethernet");
        conn.insert("zone".into(), owned_str("home"));
        conn.insert("autoconnect-retries".into(), OwnedValue::from(4i32));
        let ethernet = HashMap::from([
            ("mtu".to_string(), OwnedValue::from(1400u32)),
            ("auto-negotiate".to_string(), OwnedValue::from(true)),
        ]);
        let saved = decode_saved(
            path(30),
            false,
            None,
            HashMap::from([
                ("connection".to_string(), conn),
                ("802-3-ethernet".to_string(), ethernet),
            ]),
        )
        .unwrap();

        assert_eq!(
            saved.get_property(properties::connection::ZONE),
            Some("home".to_string())
        );
        assert_eq!(
            saved.get_property(properties::connection::AUTOCONNECT_RETRIES),
            Some(4)
        );
        assert_eq!(saved.get_property(properties::ethernet::MTU), Some(1400));
        assert_eq!(
            saved.get_property(Property::<bool>::new("802-3-ethernet", "auto-negotiate")),
            Some(true)
        );
        // Absent key, absent section, and wrong type all read as None.
        assert_eq!(saved.get_property(properties::connection::STABLE_ID), None);
        assert_eq!(saved.get_property(properties::wifi::HIDDEN), None);
        assert_eq!(
            saved.get_property(Property::<String>::new("802-3-ethernet", "mtu")),
            None
        );

        assert_eq!(saved.sections(), vec!["802-3-ethernet", "connection"]);
        assert!(saved.has_section("connection"));
        assert!(!saved.has_section("ipv4"));

        // Clones share the raw map instead of copying it.
        let cloned = saved.clone();
        assert!(Arc::ptr_eq(&saved.settings, &cloned.settings));

        // Debug lists section names, not the raw map.
        let debug = format!("{saved:?}");
        assert!(debug.contains("sections: [\"802-3-ethernet\", \"connection\"]"));
        assert!(!debug.contains("home"), "raw zone value leaked into Debug");
    }
}
