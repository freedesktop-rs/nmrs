# Changelog

All notable changes to the `nmrs` crate will be documented in this file.

## [Unreleased]
### Added

- Opt into the Tokio backend for `zbus` with `default-features = false` and
  `features = ["tokio"]`. ([#686](https://github.com/freedesktop-rs/nmrs/pull/686))
- Bridges: `BridgeBuilder` and `BridgePortBuilder`, saved with `add_connection`.
  ([#630](https://github.com/freedesktop-rs/nmrs/pull/630))
- `DeviceType::Bridge` and `Device::is_bridge()`.
  ([#630](https://github.com/freedesktop-rs/nmrs/pull/630))
- Bonds: `BondBuilder` and `BondPortBuilder`, saved with `add_connection`, and
  `BondMode`. ([#636](https://github.com/freedesktop-rs/nmrs/pull/636))
- `DeviceType::Bond` and `Device::is_bond()`.
  ([#633](https://github.com/freedesktop-rs/nmrs/pull/633))
- `nmrs::settings`: typed, editable sections for saved profiles, ported from
  the `energija` crate. `WiFiSettings`, `EthernetSettings`, `VlanSettings`,
  `BridgeSettings`, `BondSettings`, `BluetoothSettings`, `GsmSettings`,
  `CdmaSettings`, `VpnSettings`, and `WireGuardSettings` load from the
  dictionary `get_saved_connection_raw` returns. `to_patch` builds a
  `SettingsPatch` for `update_saved_connection` that carries only the keys
  changed since the load and removes the ones that were cleared.
  ([#601](https://github.com/freedesktop-rs/nmrs/pull/601))
- `IpMethod` implements `Display`, and `IpAddress`, `IpMethod`, `IpRoute`, and
  `IpSettings` are re-exported at the crate root.
  ([#601](https://github.com/freedesktop-rs/nmrs/pull/601))
- `ConnectionError::SettingsParse`, for a saved-profile key that is missing or
  has an unexpected type.
  ([#601](https://github.com/freedesktop-rs/nmrs/pull/601))
- `NetworkManager::settings::<T>()` loads a saved profile by UUID as one of
  the `nmrs::settings` types, and `SavedConnection::parse_settings::<T>()` does
  the same for a profile that is already loaded. Both fail with
  `ConnectionError::SettingsParse`, naming the two types, when the profile is of
  another connection type than `T`.
  ([#602](https://github.com/freedesktop-rs/nmrs/pull/602))
- Examples for `nmrs::settings`: `settings_inspect_wifi_settings` and
  `settings_inspect_ethernet_settings` print saved profiles, and
  `settings_edit_wifi_settings` and `settings_edit_ethernet_settings` edit one
  after asking for confirmation.
  ([#604](https://github.com/freedesktop-rs/nmrs/pull/604))
- `NetworkManager::list_bond_devices` and `BondDevice`: active bonds with their
  state, carrier, and port interfaces. ([#638](https://github.com/freedesktop-rs/nmrs/pull/638))
- `SecretAgentBuilder::with_auto_reregister`: opt-in re-registration of the
  secret agent whenever NetworkManager's D-Bus name gets a new owner, retried
  with capped backoff. `SecretAgentHandle::registration_events` reports each
  attempt as a `SecretRegistrationEvent`.
  ([#656](https://github.com/freedesktop-rs/nmrs/pull/656))
- `SecretAgentHandle::next_event` and `SecretAgentEvent`: the next event from
  the cancellation, store, or re-registration stream, so all three can be
  awaited in one `select!` arm next to the request stream.
  ([#664](https://github.com/freedesktop-rs/nmrs/pull/664))
- `NetworkManager::get_saved_connection_secrets` reads one setting's secrets
  through `GetSecrets`, and `NetworkManager::settings_with_secrets::<T>()`
  loads a profile with its secrets filled in.
  ([#672](https://github.com/freedesktop-rs/nmrs/pull/672))

### Changed

- Device type 13 is now `DeviceType::Bridge`, not `Other(13)`. Code that matches
  on that `Other` value needs updating.
  ([#630](https://github.com/freedesktop-rs/nmrs/pull/630))
- Device type 10 is now `DeviceType::Bond`, not `Other(10)`. Code that matches
  on that `Other` value needs updating. ([#633](https://github.com/freedesktop-rs/nmrs/pull/633))
- `to_patch` sends every secret the profile was loaded with when one changes or
  is cleared, since NetworkManager replaces all of a profile's secrets on an
  update that carries any.
  ([#672](https://github.com/freedesktop-rs/nmrs/pull/672))

### Fixed

- The device type registry mapped bond to code 12, which is ADSL. Bond is 10, and
  `Other(12)` no longer displays as "Bond" or reports connection type `bond`.
  ([#633](https://github.com/freedesktop-rs/nmrs/pull/633))
- `NetworkManager::network_events` no longer keeps a signal stream, proxy and match rule alive for every access point and device NetworkManager has removed, which grew memory without bound in long-running consumers.
  ([#635](https://github.com/freedesktop-rs/nmrs/pull/635))
- A `SettingsPatch` that set `address-data`, `gateway`, `route-data`, or
  `dns-data` through `raw_overlay` was ignored. NetworkManager returns the
  legacy `addresses`, `routes`, and `dns` keys next to them and reads the
  legacy key when an update carries both. `update_saved_connection` now drops
  the legacy key when a patch sets or removes its replacement, and drops
  `cloned-mac-address` when a patch sets `assigned-mac-address`.
  ([#601](https://github.com/freedesktop-rs/nmrs/pull/601))
- VPN credential and OpenVPN validation accepted IPv4 addresses with leading
  zeros or a `+` sign, such as `01.02.03.04`. Addresses and CIDRs are now parsed
  with `std::net`, matching `WireGuardBuilder`.
  ([#651](https://github.com/freedesktop-rs/nmrs/pull/651))
- An OpenVPN profile with a TLS-auth key failed to activate with
  `property "tls-auth" invalid or not supported`. The key file is now written
  to `vpn.data` as `ta`, the name NetworkManager-openvpn accepts. A profile
  saved by an earlier release keeps the rejected key and has to be imported
  again.
  ([#658](https://github.com/freedesktop-rs/nmrs/pull/658))

## [3.5.13] - 2026-11-18
### Added

- `DeviceType::Tun` and `DeviceType::WireGuard`, with `Device::is_tun()` and
  `Device::is_wireguard()`. `Device::tun_mode` tells TUN from TAP.
  ([#624](https://github.com/freedesktop-rs/nmrs/pull/624))

### Changed

- Device types 16 and 29 are now `DeviceType::Tun` and `DeviceType::WireGuard`,
  not `Other(16)` and `Other(29)`. Code that matches on those `Other` values
  needs updating. ([#624](https://github.com/freedesktop-rs/nmrs/pull/624))

### Fixed

- OpenVPN profiles without the `redirect_gateway` setting (including imported `.ovpn`
  files missing that directive) now automatically configure `ipv4.never-default = true`
  ([#627](https://github.com/freedesktop-rs/nmrs/pull/627))

## [3.5.12] - 2026-11-11
### Fixed

- Futures from `list_vpn_connections`, `forget`, `forget_vpn`,
  `has_saved_connection`, `get_saved_connection_path` and the Wi-Fi `connect`
  methods are `Send` for every lifetime again, so they can be passed to
  `tokio::spawn`. In 3.5.10 and 3.5.11 spawning them failed to compile with
  "implementation of `Send` is not general enough", because the saved-profile
  scan awaited an async closure.
  ([#612](https://github.com/freedesktop-rs/nmrs/pull/612))

## [3.5.11] - 2026-11-11
### Added

- `WireGuardBuilder::from_conf_file` and `WireGuardBuilder::from_conf_str`
  pre-populate the builder from a WireGuard `.conf` file in the wg-quick
  format: `PrivateKey`, `Address`, `DNS`, and `MTU` from `[Interface]`, and
  `PublicKey`, `Endpoint`, `AllowedIPs`, `PresharedKey`, and
  `PersistentKeepalive` from each `[Peer]`. Other wg-quick keys are skipped,
  and search domains in `DNS` are dropped. A malformed line returns
  `ConnectionError::InvalidInput` with its line number.
  ([#611](https://github.com/freedesktop-rs/nmrs/pull/611))
- `WireGuardBuilder::add_address` gives the interface more than one address,
  so a profile can carry an IPv4 and an IPv6 address. `address` still sets a
  single one. ([#611](https://github.com/freedesktop-rs/nmrs/pull/611))

## [3.5.10] - 2026-11-11
### Added

- `SettingsPatch::remove` deletes individual `(section, key)` entries from a
  saved profile after the patch is merged, or removes the whole section when
  the key is empty. Removing `address-data`, `route-data`, or `dns-data` also
  removes the legacy `addresses` / `routes` / `dns` fallback (and vice versa),
  empty sections are pruned, and `interface_name = Some(None)` now removes
  `connection.interface-name`.
  Removals of `connection` and its `uuid`, `id`, or `type` keys are rejected
  with `ConnectionError::InvalidInput` before any D-Bus call. This allows
  reverting e.g. `ipv4.method` to `auto` without leaving stale `gateway`,
  `address-data`, or `dns` keys behind.
  ([#594](https://github.com/freedesktop-rs/nmrs/pull/594))

### Changed

- Every saved-profile scan (finding a profile by name or SSID, forgetting
  connections and VPNs, listing VPNs) now goes through one helper that skips
  profiles the caller cannot read, such as those restricted to other users via
  `connection.permissions`. A new scan can no longer fail on a
  `Settings.PermissionDenied` profile by hand-rolling the loop. Behaviour for
  readable profiles is unchanged.
  ([#597](https://github.com/freedesktop-rs/nmrs/pull/597))
- Minimum dependency versions raised: `zvariant` 5.15.1
  ([#580](https://github.com/freedesktop-rs/nmrs/pull/580)), `tokio` 1.54.0
  ([#590](https://github.com/freedesktop-rs/nmrs/pull/590)), `log` 0.4.35
  ([#592](https://github.com/freedesktop-rs/nmrs/pull/592)) and `uuid` 1.29.2
  ([#591](https://github.com/freedesktop-rs/nmrs/pull/591),
  [#596](https://github.com/freedesktop-rs/nmrs/pull/596),
  [#599](https://github.com/freedesktop-rs/nmrs/pull/599)).
- The repository is no longer a workspace: the crate moved from `nmrs/` to the
  repository root. ([#587](https://github.com/freedesktop-rs/nmrs/pull/587))
- CI checks the library on the declared MSRV and builds rustdoc with warnings
  denied. The aarch64 build job and the system package installs are gone; the
  dependency tree is pure Rust.
  ([#607](https://github.com/freedesktop-rs/nmrs/pull/607))

### Fixed

- The docs for `NetworkManager::set_wireless_enabled` no longer call
  `set_wifi_enabled` deprecated. They now describe `set_wireless_enabled` as
  the global switch for every Wi-Fi radio and point to `set_wifi_enabled` for
  a single interface.
  ([#600](https://github.com/freedesktop-rs/nmrs/pull/600))

## [3.5.7] - 2026-10-17
### Added

- `OpenVpnConfig::crl_verify_dir` / `with_crl_verify_dir()` and
  `OpenVpnBuilder::crl_verify_dir()` set `crl-verify-dir`, OpenVPN's
  `crl-verify DIR dir` form. ([#581](https://github.com/freedesktop-rs/nmrs/pull/581))

### Fixed

- `.ovpn` arguments now decode backslash escapes the way OpenVPN does, in
  double-quoted and unquoted arguments: `My\ VPN` and `"My\ VPN"` are both
  `My VPN`, and `C:\\dir` is `C:\dir`. The backslash was kept, so a name like
  `verify-x509-name "My\ VPN" name` never matched the server. Single quotes
  stay literal, and escapes OpenVPN rejects keep their backslash as before.
  ([#585](https://github.com/freedesktop-rs/nmrs/pull/585))
- Importing a `.ovpn` file now keeps `remote-cert-tls`, `verify-x509-name`, and
  `crl-verify` (including an inline `<crl-verify>` block, stored like the other
  inline certificates). They were dropped, so an imported profile skipped those
  server certificate checks.
  ([#581](https://github.com/freedesktop-rs/nmrs/pull/581))
- `verify_x509_name` and `crl_verify` are now written to `vpn.data` under the
  keys NetworkManager-openvpn accepts: `verify-x509-name` as `type:name`, and
  `crl-verify-file`. The old `verify-x509-type` and `crl-verify` keys don't
  exist in the plugin, which rejects unknown keys, so these profiles failed to
  activate. ([#581](https://github.com/freedesktop-rs/nmrs/pull/581))
- `.ovpn` arguments in single or double quotes are now kept together, so
  `verify-x509-name 'C=US, O=Example, CN=vpn' subject` parses as one name.
  ([#581](https://github.com/freedesktop-rs/nmrs/pull/581))
- `SecretAgentHandle::unregister()` now removes the agent object from the
  D-Bus object server even when NetworkManager's `Unregister` call fails or
  the daemon is unreachable, so the object path can be reused by a later
  registration. The `Unregister` error is still returned.
  ([#530](https://github.com/freedesktop-rs/nmrs/pull/530))
- `PermHwAddress` is now read from NetworkManager's `Device.Wired` and
  `Device.Wireless` interfaces instead of the base `Device` interface, where it
  does not exist. `WifiDevice::permanent_hw_address` and
  `WiredDevice::permanent_hw_address` are no longer always `None`, and
  `DeviceIdentity::permanent_mac` is the factory address instead of a copy of
  the current one. Device types without a permanent address are no longer
  queried for it. ([#562](https://github.com/freedesktop-rs/nmrs/pull/562))

## [3.5.6] - 2026-10-07
### Fixed

- Wi-Fi `connect()` and `connect_to_bssid()` now find a saved profile by its
  `802-11-wireless.ssid` instead of `connection.id`, so profiles created by
  other tools or renamed by the user are reused with their stored secret
  instead of failing with `MissingPassword`. Hotspot (`mode = ap`) profiles are
  not matched.
- Connecting with a new password to a network that already has a saved profile
  now deletes the old profile once the new one activates, instead of leaving a
  duplicate. If activation fails, the old profile is kept.
  ([#560](https://github.com/freedesktop-rs/nmrs/pull/560))

## [3.5.5] - 2026-09-30
### Fixed

- `.ovpn` files that use `auth-user-pass` without an inline username now
  import. `OpenVpnBuilder::build()` and `validate_openvpn_config()` no longer
  require a username for `Password` and `PasswordTls` auth; an unset username
  is asked for at connect time. A username that is set but blank is still
  rejected by `validate_openvpn_config()`.
  ([#558](https://github.com/freedesktop-rs/nmrs/pull/558))

## [3.5.4] - 2026-09-27
### Added

- `SavedConnection::ipv4` and `SavedConnection::ipv6` expose a profile's IP
  configuration as `IpSettings<Ipv4Addr>` / `IpSettings<Ipv6Addr>`: method,
  addresses, gateway, name servers, search domains, routes, `never-default`,
  and `ignore-auto-dns`, using the new typed `IpAddress<A>` and `IpRoute<A>`.
  Entries NetworkManager stores in a form that does not parse are dropped with
  a warning. ([#524](https://github.com/freedesktop-rs/nmrs/issues/524),
  [#534](https://github.com/freedesktop-rs/nmrs/pull/534))
- `SavedConnection::get_property()` reads any `section.key` of a profile as a
  typed value (`Property<T>` + `FromSetting`), with named constants under
  `nmrs::models::properties` for the sections nmrs already decodes.
  `sections()` and `has_section()` list what the profile contains. The raw
  `GetSettings` map is kept privately and shared between clones.
  ([#524](https://github.com/freedesktop-rs/nmrs/issues/524))
- `StateReason` now covers every `NMDeviceStateReason` code (0 through 79),
  including `NoSecrets`, `ConfigFailed`, `IpConfigUnavailable`, the
  `Unmanaged*` family, and `NetworkingOff`.
  ([#555](https://github.com/freedesktop-rs/nmrs/issues/555))

### Deprecated

- `StateReason::UserDisconnected`, `DeviceDisconnected`, `ModeSetFailed`,
  `ModemConnectionFailed`, `Carrier`, and `ParentUnreachable` have no
  NetworkManager counterpart and are never produced any more. They remain
  as deprecated variants so existing matches keep compiling; use
  `UserRequested`, `CarrierChanged`, and the `Modem*` variants instead.
  ([#555](https://github.com/freedesktop-rs/nmrs/issues/555))

### Fixed

- `StateReason::from(u32)` decoded almost every device reason code to the
  wrong variant: codes 2 through 65 were shifted or swapped relative to
  NetworkManager's `NMDeviceStateReason`, so for example `SSID_NOT_FOUND`
  came back as `DeviceRemoved` and `SUPPLICANT_FAILED` as
  `SupplicantTimeout`. The table is rebuilt from `nm-dbus-interface.h`, and
  `reason_to_error()` maps the corrected variants (`NoSecrets`,
  `SupplicantDisconnected`, `SupplicantFailed`, `GsmPinCheckFailed`,
  `SimPinIncorrect` to `AuthFailed`; `SsidNotFound` to `NotFound`; DHCP and
  IP configuration failures to `DhcpFailed`). Callers matching on a specific
  `StateReason` or `DeviceFailed(..)` value will see the variant
  NetworkManager actually means for the same code.
  ([#555](https://github.com/freedesktop-rs/nmrs/issues/555))
- A failed activation could surface as `DeviceFailed(None)` instead of the
  real reason (most visibly `AuthFailed` for a wrong WPA passphrase). The
  device's `StateReason` property was read only after the active connection
  had deactivated, by which point NetworkManager had already moved the
  device from `FAILED` to `DISCONNECTED` with reason `NONE`. Activation now
  subscribes to each device's `StateChanged` signal and records the reason
  given on the transition into `FAILED`; the property is only consulted
  when no such signal was seen.
  ([#555](https://github.com/freedesktop-rs/nmrs/issues/555))

## [3.5.3] - 2026-09-21
### Added

- Device snapshots now expose per-device autoconnect state, and
  `NetworkManager::set_device_autoconnect()` / `set_device_managed()` provide
  high-level control of both writable properties. ([#541](https://github.com/freedesktop-rs/nmrs/issues/541))
- `NetworkManager::global_dns_configuration()` /
  `set_global_dns_configuration()` read and write the manager
  `GlobalDnsConfiguration` property. An empty value clears the
  override. ([#540](https://github.com/freedesktop-rs/nmrs/issues/540))


### Fixed

- WireGuard peers with a preshared key now emit `preshared-key-flags = 0`.
  NetworkManager defaults new peers to `NOT_REQUIRED` and drops not-required
  secrets when saving the profile, so the preshared key was silently discarded
  and the tunnel failed the handshake.
  ([#550](https://github.com/freedesktop-rs/nmrs/issues/550))
- `wired_connection_lifecycle` restored device autoconnect immediately after
  remanaging the veth, which let NetworkManager reactivate the saved profile and
  race the disconnect assertions that follow. Autoconnect is now restored once
  the profile is deleted, and the test waits for the remanaged device to settle.
  ([#547](https://github.com/freedesktop-rs/nmrs/pull/547))
- Peers with a PSK now get `preshared-key-flags = 0`. Peers without one are left
  alone so they keep the default. `build_wireguard_connection()` delegates to
  the builder, so it picks up the same fix. ([#551](https://github.com/freedesktop-rs/nmrs/pull/551))

## [3.5.2] - 2026-09-05
### Fixed
- `#[deprecated(since = ...)]` on `connect_vpn_by_uuid()` and `disconnect_vpn_by_uuid()` said `3.6.0`; corrected to `3.5.1`, the release that actually deprecated them.([#544](https://github.com/freedesktop-rs/nmrs/pull/544))
- `disconnect()` no longer fails with `org.freedesktop.NetworkManager.Device.NotActive` when the device finishes deactivating between the state check and the `Disconnect` call. The error is treated as already-disconnected and the call still waits for the device to settle. ([#544](https://github.com/freedesktop-rs/nmrs/pull/544))
- Saved-profile lookups (`get_saved_connection_path()`, `get_saved_connection_uuid()`, `has_saved_connection()`, and the Wi-Fi/wired/VPN/Bluetooth connect paths built on them) no longer fail when a profile restricted to another user via `connection.permissions` exists. `GetSettings` returns `Settings.PermissionDenied` for those; they are now skipped instead of aborting the whole scan, which previously made known networks prompt for a password and then fail to connect. ([#545](https://github.com/freedesktop-rs/nmrs/pull/545))

## [3.5.1] - 2026-09-02
### Added

- `WifiSecurity::Sae` and `WifiConnectionBuilder::sae()` emit
  `key-mgmt=sae` for WPA3-Personal access points, plus `WifiSecurity::is_sae()`
  to distinguish them from WPA-PSK. ([#486](https://github.com/freedesktop-rs/nmrs/issues/486))
- `connect_by_uuid()` and `disconnect_by_uuid()` activate and deactivate any
  saved connection by UUID, not just VPN profiles. `connect_by_uuid()` takes a
  `ConnectByUuidConfig` so the interface stored in the profile can be
  overridden. ([#531](https://github.com/freedesktop-rs/nmrs/pull/531))

### Deprecated

- `connect_vpn_by_uuid()` and `disconnect_vpn_by_uuid()` in favour of
  `connect_by_uuid()` and `disconnect_by_uuid()`. Neither carried VPN-specific
  logic. Both keep their existing signatures and error behaviour, so no
  existing code breaks. ([#531](https://github.com/freedesktop-rs/nmrs/pull/531))

### Fixed

- Connecting with `WifiSecurity::WpaPsk` to a WPA3-Personal access point that
  advertises SAE without PSK no longer fails with
  `802-11-wireless-security.key-mgmt: Access point does not support PSK but
  setting requires it`. `connect()` reads the target access point's security
  flags and emits `key-mgmt=sae` for SAE-only APs; transition-mode APs that
  still advertise PSK are unchanged.
  ([#486](https://github.com/freedesktop-rs/nmrs/issues/486))
- `disconnect_vpn_by_uuid()` again returns `Ok(())` when no saved connection
  matches the UUID. Delegating to `disconnect_by_uuid()` leaked that case out
  as `ConnectionError::SavedConnectionNotFound`, which callers of the
  deprecated method had no reason to expect.
  ([#531](https://github.com/freedesktop-rs/nmrs/pull/531))

## [3.5.0] - 2026-08-19
### Added

- `try_build_wifi_connection()`, `WifiConnectionBuilder::try_wpa_eap()`, and
  `WifiConnectionBuilder::try_wpa3_eap_192_bit()` report conflicting EAP
  certificate path/blob inputs as `ConnectionError::InvalidInput`.
  ([#478](https://github.com/freedesktop-rs/nmrs/issues/478))

### Deprecated

- `build_wifi_connection()`, `WifiConnectionBuilder::wpa_eap()`, and
  `WifiConnectionBuilder::wpa3_eap_192_bit()` in favour of their `try_`
  counterparts. They keep their existing infallible signatures, so no
  existing code breaks. ([#478](https://github.com/freedesktop-rs/nmrs/issues/478))

### Fixed

- Supplying an EAP certificate or key as both a path and a blob no longer
  panics. The `try_` builders return `ConnectionError::InvalidInput`; the
  deprecated infallible builders use the path and log a warning.
  ([#478](https://github.com/freedesktop-rs/nmrs/issues/478))

- `get_vpn_info()` no longer surfaces a raw D-Bus error (e.g. "a VPN interface
  does not exist") when a VPN is disconnected externally while it is being read.
  The active connection and its device can vanish mid-read; missing-object
  reads are now treated as the VPN no longer being active (`NoVpnConnection`),
  and the interface/IP details degrade gracefully.
  ([#523](https://github.com/freedesktop-rs/nmrs/issues/523))

## [3.4.2] - 2026-07-27
### Changed

- Credential-bearing Wi-Fi, EAP, OpenVPN, and WireGuard types now redact
  passwords and private keys from debug output, and connection tracing no
  longer logs raw settings, without changing public field types. ([#508](https://github.com/freedesktop-rs/nmrs/pull/508))
- Non-palindromic IPv4 DNS server addresses are no longer rejected by the
  OpenVPN and WireGuard builders. ([#519](https://github.com/freedesktop-rs/nmrs/pull/519))

### Fixed

- Classify an active VPN as `ActiveConnection::Vpn` even when NetworkManager
  parents it on the physical device it tunnels over, so OpenVPN-style tunnels
  over Ethernet are no longer reported as
  `ActiveConnection::Wired`. ([#520](https://github.com/freedesktop-rs/nmrs/pull/520))
- Resolve Bluetooth devices through the BlueZ adapter that owns their address
  instead of assuming the adapter is `hci0`. ([#501](https://github.com/freedesktop-rs/nmrs/pull/501))

## [3.4.1] - 2026-07-19

### Added

- Isolated NetworkManager integration contracts now cover saved-profile events,
  secret-agent registration, wired DHCP activation, and virtual WPA Wi-Fi
  discovery/authentication/reconnection without touching developer profiles. ([#505](https://github.com/freedesktop-rs/nmrs/pull/505))
- Expanded unit coverage for exact D-Bus settings payloads, activation races,
  monitor lifecycle behavior, secret-agent concurrency, saved-profile decoding,
  validation boundaries, OpenVPN parsing, and certificate storage cleanup. ([#505](https://github.com/freedesktop-rs/nmrs/pull/505))

### Changed

- Network, device, and settings monitors now return only after their initial
  D-Bus subscriptions are installed, so a mutation immediately after startup
  cannot race the subscription task. ([#505](https://github.com/freedesktop-rs/nmrs/pull/505))
- Supplying a non-empty PSK or EAP configuration for an existing Wi-Fi profile
  now applies the fresh credentials; an empty PSK continues to request the
  stored secret. ([#505](https://github.com/freedesktop-rs/nmrs/pull/505))

### Fixed

- Preserve complete OpenVPN, VLAN, WireGuard, Bluetooth, Wi-Fi, and access-point
  settings when constructing or decoding NetworkManager payloads. ([#505](https://github.com/freedesktop-rs/nmrs/pull/505))
- Preserve saved Wi-Fi profiles when stored-secret activation fails, while
  removing newly created profiles whose fresh authentication fails. ([#505](https://github.com/freedesktop-rs/nmrs/pull/505))
- Recheck active-connection state at timeout boundaries and retain typed
  NetworkManager failure reasons instead of reporting false timeouts. ([#505](https://github.com/freedesktop-rs/nmrs/pull/505))
- Keep active-connection snapshots usable when NetworkManager removes an
  enumerated connection object while its properties are being read. ([#505](https://github.com/freedesktop-rs/nmrs/pull/505))
- Retain the discovering interface on inactive Wi-Fi scan results, matching
  the documented `Network::device` contract. ([#505](https://github.com/freedesktop-rs/nmrs/pull/505))
- Wait through NetworkManager's transient `Unavailable` state while a managed
  Wi-Fi radio recovers from a rfkill transition. ([#505](https://github.com/freedesktop-rs/nmrs/pull/505))
- Map secret-agent registration conflicts to the documented typed errors and
  handle concurrent same-key requests, cancellation, closed responders, and
  bounded-queue backpressure without false cancellation or hangs. ([#505](https://github.com/freedesktop-rs/nmrs/pull/505))
- Ignore unmanaged interfaces during automatic device selection and recognize
  NetworkManager veth devices as wired Ethernet for selection and reporting. ([#505](https://github.com/freedesktop-rs/nmrs/pull/505))
- Harden IPv6, WireGuard, OpenVPN, rfkill, and certificate-storage validation,
  decoding, error reporting, and temporary-file cleanup. ([#505](https://github.com/freedesktop-rs/nmrs/pull/505))

## [3.4.0] - 2026-07-08

### Added

- Expose existing secrets on SecretRequest for re-auth prefill ([#460](https://github.com/freedesktop-rs/nmrs/pull/460))
- `MonitorHandle` returned by `monitor_network_changes` and `monitor_device_changes` for graceful shutdown ([#461](https://github.com/freedesktop-rs/nmrs/pull/461))
- `NetworkManager::dbus_connection()` and `nmrs::raw` (`zbus` / `zvariant` re-exports) for advanced builder workflows ([#462](https://github.com/freedesktop-rs/nmrs/pull/464))
- `NetworkManager::add_connection()` and `NetworkManager::add_and_activate_connection()` for submitting builder output without custom zbus proxies ([#260](https://github.com/freedesktop-rs/nmrs/issues/260), [#465](https://github.com/freedesktop-rs/nmrs/pull/465))
- mdbook docs for builder submission workflow, `add_connection()`, and `add_and_activate_connection()` ([#462](https://github.com/freedesktop-rs/nmrs/pull/464))

### Fixed

- `monitor_network_changes` now detects hotplugged Wi-Fi devices instead of only monitoring devices present at startup ([#461](https://github.com/freedesktop-rs/nmrs/pull/461))
- Monitors return `Ok(())` on clean shutdown instead of always returning `Err(Stuck(...))` ([#461](https://github.com/freedesktop-rs/nmrs/pull/461))

### Changed

- **Breaking:** `monitor_network_changes` and `monitor_device_changes` now return `Result<MonitorHandle>` instead of `Result<()>` ([#461](https://github.com/freedesktop-rs/nmrs/pull/461))

## [3.3.0] - 2026-06-30

### Added

- `Device::speed_mbps` and `NetworkManager::list_wired_device_details()` expose
  Ethernet link speed, active connection id, MAC addresses, state, and IPs for
  wired-device UI rows. ([#454](https://github.com/freedesktop-rs/nmrs/pull/454))
- `NetworkEvent`, `SettingsChange`, `NetworkManager::network_events()`, and
  `NetworkManager::settings_events()` provide stream-based refresh triggers for
  GUI network applets. ([#455](https://github.com/freedesktop-rs/nmrs/pull/455))
- `NetworkSnapshot`, typed `ActiveConnection` models,
  `NetworkManager::snapshot()`, and `NetworkManager::list_active_connections()`
  provide point-in-time state reads for applet refreshes after `NetworkEvent`. ([#456](https://github.com/freedesktop-rs/nmrs/pull/456))
- `NetworkSnapshot::wifi_groups()`, `known_wifi_by_ssid()`, `saved_vpn_map()`,
  and `applet_summary()` derive applet-ready Wi-Fi and VPN rows from snapshot
  data without additional D-Bus calls. ([#458](https://github.com/freedesktop-rs/nmrs/pull/458))
- Secret-agent lifecycle docs now recommend one long-lived applet registration,
  keeping `SecretAgentHandle` alive, and calling
  `SecretAgentHandle::reregister()` after NetworkManager restarts. ([#454](https://github.com/freedesktop-rs/nmrs/pull/454))

## [3.2.2] - 2026-06-30

### Fixed

- `SecretAgent` now registers without owning a policy-controlled system bus
  name and serves the standard NetworkManager secret-agent object path, so
  credential prompts can reach the registered agent ([#451](https://github.com/freedesktop-rs/nmrs/issues/451))

### Fixed

- `SecretAgent` now registers without owning a policy-controlled system bus name and serves the standard NetworkManager secret-agent object path, so credential prompts can reach the registered agent. ([#452](https://github.com/freedesktop-rs/nmrs/pull/452))

## [3.2.1] - 2026-06-16

### Added

- `NetworkManager::get_saved_connection_uuid()` — resolve a profile UUID from `connection.id` (usually the Wi-Fi SSID) for use with `update_saved_connection` ([#442](https://github.com/freedesktop-rs/nmrs/issues/442))
- `DeviceState::is_enabled()`, `Device.frequency`, and `WifiDevice.active_frequency_mhz` expose device usability and active Wi-Fi AP frequency without requiring separate AP lookups ([#445](https://github.com/freedesktop-rs/nmrs/pull/445))

### Fixed

- `NetworkManager::update_saved_connection()` now merges `SettingsPatch` into the full existing settings map before calling NetworkManager `Update`, avoiding missing required fields such as `connection.type` ([#446](https://github.com/freedesktop-rs/nmrs/pull/446))

## [3.2.0] - 2026-05-31

### Added

- Add EAP-TLS support for WPA-Enterprise Wi-Fi, including TLS certificate/key path or blob configuration on `EapOptions` and `EapMethod::Tls` ([#434](https://github.com/freedesktop-rs/nmrs/pull/434))
- Add WPA3-Enterprise 192-bit Wi-Fi support via `WifiSecurity::Wpa3Eap192bit` and `WifiConnectionBuilder::wpa3_eap_192_bit()` ([#434](https://github.com/freedesktop-rs/nmrs/pull/434))
- Add race-free `try_connect` and `try_connect_to_bssid` APIs for `NetworkManager` and `WifiScope`, plus `ConnectionError::ConnectionInProgress` ([#427](https://github.com/freedesktop-rs/nmrs/pull/427))

### Changed

- Send EAP certificate and private-key file paths to NetworkManager as NUL-terminated byte arrays, matching NetworkManager's D-Bus settings format ([#434](https://github.com/freedesktop-rs/nmrs/pull/434))

### Fixed

- Guard connect operations with async mutex to prevent TOCTOU race between `is_connecting()` and `connect()` ([#427](https://github.com/freedesktop-rs/nmrs/pull/427))
- Make `EapOptionsBuilder::build()` reject EAP-TLS configs missing a private key or client certificate ([#436](https://github.com/freedesktop-rs/nmrs/pull/436))
- Switch saved connection lookup to use `validate_connection_name()` instead of `validate_ssid()`, allowing VPN profile names longer than Wi-Fi SSIDs ([#426](https://github.com/freedesktop-rs/nmrs/pull/426))

## [3.1.5] - 2026-05-20

### Fixed

- Replace futures::executor::block_on with .await in VPN active connection map to prevent panic
  when called from an existing async runtime [#423](https://github.com/freedesktop-rs/nmrs/pull/423))

## [3.1.4] - 2026-05-17

### Fixed

- WireGuard builder now sets `service-type` property correctly ([#421](https://github.com/freedesktop-rs/nmrs/pull/421))

## [3.1.3] - 2026-05-14

### Fixed

- Add `process` feature to tokio to fix build error on some systems
- `set_bluetooth_radio_enabled` now toggles kernel rfkill before BlueZ adapter `Powered`, fixing airplane-mode state desync with rfkill-based consumers ([#418](https://github.com/freedesktop-rs/nmrs/issues/418))

## [3.1.1] - 2026-05-13

### Fixed

- `set_airplane_mode` now treats `BluetoothToggleFailed` as a non-fatal
  warning (like missing BlueZ) when the aggregate airplane toggle has already
  toggled Wi-Fi/WWAN successfully. This avoids reporting total failure after
  those radios were disabled, preventing UI/state divergence where airplane
  mode appears to fail while radios remain disabled. On hosts with no
  Wi-Fi/WWAN device detected, `set_airplane_mode` can still return
  `BluetoothToggleFailed`. ([#417](https://github.com/freedesktop-rs/nmrs/issues/417))

## [3.1.0] - 2026-05-08

- Implement loopback support ([#391](https://github.com/freedesktop-rs/nmrs/issues/391))
- Implement add VLAN (802.1Q) device support with VlanConfig model and connection builder([#392](https://github.com/freedesktop-rs/nmrs/issues/392))

### Added

- `RadioState::present` indicates whether a controllable instance of the radio
  exists on the host. `RadioState::with_presence(enabled, hardware_enabled,
present)` constructor; `RadioState::new` keeps existing behavior and defaults
  `present = true`. ([#396](https://github.com/freedesktop-rs/nmrs/issues/396))

### Fixed

- `NetworkManager::wifi_state` and `wwan_state` now set `RadioState::present`
  from NetworkManager device enumeration (with `present = true` when
  enumeration is incomplete), instead of always reporting present. ([#396](https://github.com/freedesktop-rs/nmrs/pull/396))
- `AirplaneModeState::is_airplane_mode` no longer returns `false` on hosts
  without Bluetooth/WWAN. Radios reported with `present = false` are now
  ignored when computing both `is_airplane_mode` and `any_hardware_killed`. ([#396](https://github.com/freedesktop-rs/nmrs/pull/396))
- `set_airplane_mode` no longer returns `BluezUnavailable` (and therefore no
  longer leaves Wi-Fi soft-killed while reporting failure to the caller) when
  the host has no Bluetooth stack. A missing BlueZ is treated as a successful
  no-op for the Bluetooth leg of the toggle. ([#396](https://github.com/freedesktop-rs/nmrs/pull/396))
- `set_bluetooth_radio_enabled` waits up to 2s overall for adapters' `Powered`
  property to actually flip before returning, so a read-after-write of
  `airplane_mode_state()` no longer observes the pre-toggle Bluetooth state
  and concludes that airplane mode failed to engage. ([#396](https://github.com/freedesktop-rs/nmrs/pull/396))

## [3.0.1] - 2026-04-25

### Changed

- Lower MSRV from 1.94.0 to 1.90.0

## [3.0.0] - 2026-04-24

### Added

- `ConnectionError::IncompleteBuilder` for builders missing required fields ([#350](https://github.com/freedesktop-rs/nmrs/issues/350))
- `nmrs::agent` module: NetworkManager secret agent for credential prompting over D-Bus (`SecretAgent`, `SecretAgentBuilder`, `SecretAgentHandle`, `SecretRequest`, `SecretResponder`, `SecretSetting`, `SecretAgentFlags`, `SecretAgentCapabilities`, `CancelReason`, `SecretStoreEvent`) ([#370](https://github.com/freedesktop-rs/nmrs/pull/370))
- `AccessPoint` model preserving per-AP BSSID, frequency, security flags, and device state; `list_access_points(interface)` for full AP enumeration ([#373](https://github.com/freedesktop-rs/nmrs/pull/373))
- Airplane-mode surface: `RadioState`, `AirplaneModeState`, `wifi_state()`, `wwan_state()`, `bluetooth_radio_state()`, `airplane_mode_state()`, `set_wireless_enabled()`, `set_wwan_enabled()`, `set_bluetooth_radio_enabled()`, `set_airplane_mode()` ([#372](https://github.com/freedesktop-rs/nmrs/pull/372))
- Kernel rfkill awareness: hardware kill switch state via `/sys/class/rfkill` ([#372](https://github.com/freedesktop-rs/nmrs/pull/372))
- `HardwareRadioKilled` and `BluezUnavailable` error variants ([#372](https://github.com/freedesktop-rs/nmrs/pull/372))
- Per-Wi-Fi-device scoping: `WifiDevice` model, `list_wifi_devices()`, `wifi_device_by_interface()`, `WifiScope` builder via `nm.wifi("wlan1")`, `set_wifi_enabled(interface, bool)` for per-radio enable/disable ([#375](https://github.com/freedesktop-rs/nmrs/pull/375))
- `WifiInterfaceNotFound` and `NotAWifiDevice` error variants ([#375](https://github.com/freedesktop-rs/nmrs/pull/375))
- Saved profile enumeration: `SavedConnection`, `SavedConnectionBrief`, `SettingsSummary`, `SettingsPatch`, `WifiSecuritySummary`, `WifiKeyMgmt`, `VpnSecretFlags`; `list_saved_connections()`, `list_saved_connections_brief()`, `list_saved_connection_ids()`, `get_saved_connection()`, `get_saved_connection_raw()`, `delete_saved_connection()`, `update_saved_connection()`, `reload_saved_connections()`; D-Bus proxies `NMSettingsProxy` / `NMSettingsConnectionProxy`; example `saved_list` ([#376](https://github.com/freedesktop-rs/nmrs/pull/376))
- Connectivity state surface: `ConnectivityState`, `ConnectivityReport`, `connectivity()`, `check_connectivity()`, `connectivity_report()`, `captive_portal_url()`; `ConnectivityCheckDisabled` error variant ([#377](https://github.com/freedesktop-rs/nmrs/pull/377))
- Generic VPN support: `VpnType` now carries protocol-specific metadata for OpenVPN, OpenConnect, strongSwan, PPTP, L2TP, and a `Generic` catch-all; `VpnKind` (Plugin vs WireGuard); `VpnConnection` enriched with `uuid`, `active`, `user_name`, `password_flags`, `service_type`; `connect_vpn_by_uuid()`, `connect_vpn_by_id()`, `disconnect_vpn_by_uuid()`, `active_vpn_connections()` ([#378](https://github.com/freedesktop-rs/nmrs/pull/378))

### Changed

- `VpnCredentialsBuilder::build()` and `EapOptionsBuilder::build()` return `Result` (no panics on missing fields); `VpnCredentialsBuilder` may return `ConnectionError::InvalidPeers` when no peers are set ([#350](https://github.com/freedesktop-rs/nmrs/issues/350))
- `VpnType` is now a data-carrying enum; the old tag enum is renamed to `VpnKind`. `VpnConfig::vpn_type()` renamed to `vpn_kind()`. `VpnConnectionInfo.vpn_type` renamed to `vpn_kind`. ([#378](https://github.com/freedesktop-rs/nmrs/pull/378))
- `list_saved_connections()` now returns `Vec<SavedConnection>` (full decode + summaries). Use `list_saved_connection_ids()` for the previous `Vec<String>` behavior (connection `id` names only). ([#376](https://github.com/freedesktop-rs/nmrs/pull/376))
- `connect`, `connect_to_bssid`, `disconnect`, `scan_networks`, and `list_networks` now take an `interface: Option<&str>` parameter. Pass `None` to preserve previous behavior, or `Some("wlan1")` to scope to a specific Wi-Fi interface. For an ergonomic per-interface API, use `nm.wifi("wlan1")` to obtain a `WifiScope`. ([#375](https://github.com/freedesktop-rs/nmrs/pull/375))
- `set_wifi_enabled` now requires an `interface: &str` argument and toggles only that radio (via `Device.Autoconnect` + `Device.Disconnect()`). For the global wireless killswitch use `set_wireless_enabled(bool)`. ([#375](https://github.com/freedesktop-rs/nmrs/pull/375))
- `VpnConfig` trait and `WireGuardConfig`; `NetworkManager::connect_vpn` accepts `VpnConfig` implementors; `VpnCredentials` deprecated with compatibility bridges ([#303](https://github.com/freedesktop-rs/nmrs/pull/303))
- Introduce `VpnConfig` trait and refactor `connect_vpn` signature ([#303](https://github.com/freedesktop-rs/nmrs/pull/303))
- OpenVPN connection settings model expansion ([#309](https://github.com/freedesktop-rs/nmrs/pull/309))
- Multi-VPN plumbing: `detect_vpn_type()`, `VpnType::OpenVpn`, and shared detection across connect, disconnect, and list VPN flows ([#311](https://github.com/freedesktop-rs/nmrs/pull/311))
- `.ovpn` profile lexer/parser and auth-user-pass inference for translating OpenVPN configs toward NetworkManager ([#314](https://github.com/freedesktop-rs/nmrs/pull/314), [#340](https://github.com/freedesktop-rs/nmrs/pull/340))
- Unit tests and parser refactors for `.ovpn` parsing ([#316](https://github.com/freedesktop-rs/nmrs/pull/316))
- OpenVPN builder, validation, compression, proxy, routing, resilience, TLS hardening, import, cert-store, and `VpnDetails` support ([#315](https://github.com/freedesktop-rs/nmrs/pull/315), [#323](https://github.com/freedesktop-rs/nmrs/pull/323), [#326](https://github.com/freedesktop-rs/nmrs/pull/326), [#345](https://github.com/freedesktop-rs/nmrs/pull/345), [#346](https://github.com/freedesktop-rs/nmrs/pull/346), [#347](https://github.com/freedesktop-rs/nmrs/pull/347), [#348](https://github.com/freedesktop-rs/nmrs/pull/348), [#349](https://github.com/freedesktop-rs/nmrs/pull/349))
- `VpnConfiguration` to dispatch WireGuard vs OpenVPN; `connect_vpn` wired to the OpenVPN builder ([#322](https://github.com/freedesktop-rs/nmrs/pull/322))
- Support for specifying Bluetooth adapter in `BluetoothIdentity` ([#267](https://github.com/freedesktop-rs/nmrs/pull/267))

### Fixed

- Wi-Fi `ensure_disconnected` no longer deactivates every active connection (VPN, wired, other radios); only the target Wi-Fi device is torn down. VPN disconnect, Wi-Fi/Bluetooth `Device::Disconnect` D-Bus failures propagate instead of being swallowed ([#351](https://github.com/freedesktop-rs/nmrs/issues/351))
- OpenVPN settings decoding now uses D-Bus `Dict` values for `vpn.data` / `vpn.secrets` and extracts gateways from `vpn.data` correctly ([#337](https://github.com/freedesktop-rs/nmrs/pull/337), [#344](https://github.com/freedesktop-rs/nmrs/pull/344))
- Line-accurate source locations for `.ovpn` directives and blocks ([#318](https://github.com/freedesktop-rs/nmrs/pull/318))
- `key_direction` when nested under `tls_auth` and as a standalone directive ([#320](https://github.com/freedesktop-rs/nmrs/pull/320))

## [2.4.0] - 2026-04-24

### Fixed

- `list_networks` fills `device`, `ip4_address`, and `ip6_address` for the access point currently in use on each Wi-Fi interface ([#368](https://github.com/freedesktop-rs/nmrs/pull/368))
- `monitor_network_changes` now fires for Wi-Fi access point signal strength changes, not only access point additions and removals ([#367](https://github.com/freedesktop-rs/nmrs/pull/367))
- Add `Send` bound to monitoring stream trait objects so `monitor_network_changes` and `monitor_device_changes` work with `tokio::spawn` ([#359](https://github.com/freedesktop-rs/nmrs/pull/359))

## [2.3.0] - 2026-04-10

### Added

- `is_hotspot` method for networks in AP mode 3 ([#324](https://github.com/freedesktop-rs/nmrs/pull/324))

### Fixed

- Add `Send` bound to `for_each_access_point` callback future ([#330](https://github.com/freedesktop-rs/nmrs/pull/330))
- Removed stale `nmrs-aur` submodule gitlink ([#331](https://github.com/freedesktop-rs/nmrs/pull/331))

## [2.2.0] - 2026-03-17

### Added

- Concurrency protection ([#268](https://github.com/freedesktop-rs/nmrs/pull/268))
- Expose `WirelessHardwareEnabled` in API to reflect rkfill state ([#284](https://github.com/freedesktop-rs/nmrs/pull/284))
- `#[must_use]` attributes across public API: constructors, builder methods, and pure functions ([#220](https://github.com/freedesktop-rs/nmrs/issues/220))

### Changed

- Convert BDADDR to BlueZ device path via `bluez_device_path` helper ([#266](https://github.com/freedesktop-rs/nmrs/pull/266))

### Fixed

- Let NetworkManager negotiate mixed-mode (WPA1+WPA2) security ([#271](https://github.com/freedesktop-rs/nmrs/pull/271))

## [2.0.1] - 2026-02-25

### Changed

- Completed IPv6 support ([#208](https://github.com/freedesktop-rs/nmrs/pull/208))
- Replace magic number with named constant for device states ([#230](https://github.com/freedesktop-rs/nmrs/pull/230))
- Replaced hardcoded root paths with `Default` impl ([#224](https://github.com/freedesktop-rs/nmrs/pull/224))
- Add context to D-Bus operation errors ([#240](https://github.com/freedesktop-rs/nmrs/pull/240))
- Replace `println!` with `debug!` ([#234](https://github.com/freedesktop-rs/nmrs/pull/234))
- Idempotence enforcement for `forget_vpn()` ([#232](https://github.com/freedesktop-rs/nmrs/pull/232))

### Added

- validate bluetooth address in `populate_bluez_info` & `BluetoothIdentity::new` ([#215](https://github.com/freedesktop-rs/nmrs/issues/215))
- `WifiMode` enum for WiFi connection mode ([#263](https://github.com/freedesktop-rs/nmrs/issues/263))

## [2.0.0] - 2026-01-19

### Added

- Configurable timeout values for connection and disconnection operations ([#185](https://github.com/freedesktop-rs/nmrs/issues/185))
- Builder pattern for `VpnCredentials` and `EapOptions` ([#188](https://github.com/freedesktop-rs/nmrs/issues/188))
- Bluetooth device support ([#198](https://github.com/freedesktop-rs/nmrs/pull/198))
- Input validation before any D-Bus operations ([#173](https://github.com/freedesktop-rs/nmrs/pull/173))
  ~~- CI: adjust workflow to auto-update nix hashes on PRs ([#182](https://github.com/freedesktop-rs/nmrs/pull/182))~~
- More helpful methods to `network_manager` facade ([#190](https://github.com/freedesktop-rs/nmrs/pull/190))
- Explicitly clean up signal streams to ensure unsubscription ([#197](https://github.com/freedesktop-rs/nmrs/pull/197))

### Fixed

- Better error message for empty passkeys ([#198](https://github.com/freedesktop-rs/nmrs/pull/198))
- Race condition in signal subscription ([#191](https://github.com/freedesktop-rs/nmrs/pull/191))

### Changed

- Various enums and structs marked non-exhaustive ([#198](https://github.com/freedesktop-rs/nmrs/pull/198))
- Expose `NMWiredProxy` and propogate speed through + write in field and display for BT device type ([#198](https://github.com/freedesktop-rs/nmrs/pull/198))

## [1.3.5] - 2026-01-13

### Changed

- Add `Debug` derive to `NetworkManager` ([#171](https://github.com/freedesktop-rs/nmrs/pull/171))

## [1.3.0] - 2026-01-12

### Changed

- Dedupe DBus proxy construction across connection logic ([#165](https://github.com/freedesktop-rs/nmrs/pull/165))
- Added contextual logging throughout VPN, connection, and device operations to preserve error context and improve debugging capabilities ([#168](https://github.com/freedesktop-rs/nmrs/pull/168))

### Fixed

- VPN operations no longer silently swallow D-Bus errors - now log warnings when proxy creation or method calls fail ([#168](https://github.com/freedesktop-rs/nmrs/pull/168))
- Connection cleanup operations (disconnect, deactivate, delete) now log failures instead of ignoring them ([#168](https://github.com/freedesktop-rs/nmrs/pull/168))
- VPN error mapping now attempts to extract actual connection state reasons instead of defaulting to `Unknown` ([#168](http://github.com/freedesktop-rs/nmrs/pull/168))
- MAC address retrieval errors are now logged with appropriate context ([#168](https://github.com/freedesktop-rs/nmrs/pull/168))
- Access point property retrieval failures are now logged for better diagnostics ([#168](https://github.com/freedesktop-rs/nmrs/pull/168))

## [1.2.0] - 2026-01-05

### Added

- Docker image for reproducing testing/dev environment ([#159](https://github.com/freedesktop-rs/nmrs/pull/159))

### Fixed

- Change `decode_ssid_or_empty` to return a borrowed slice instead of `String` ([#154](https://github.com/freedesktop-rs/nmrs/pull/154))

### Changed

- Condense device finding logic under one helper: `find_device_by_type` ([#158](https://github.com/freedesktop-rs/nmrs/pull/158))

## [1.1.0] - 2025-12-19

### Fixed

- Native WireGuard profile structure ([#135](https://github.com/freedesktop-rs/nmrs/issues/135))

### Added

- Added WireGuard connection example to docs ([#137](https://github.com/freedesktop-rs/nmrs/pull/137))

## [1.0.1] - 2025-12-15

### Changed

- Update docs for various structs, enums and functions ([#132](https://github.com/freedesktop-rs/nmrs/pull/132))

## [1.0.0] - 2025-12-15

### Added

- Full WireGuard VPN support ([#92](https://github.com/freedesktop-rs/nmrs/issues/92))

## [0.5.0-beta] - 2025-12-15

### Changed

- Refactored connection monitoring from polling to event-driven D-Bus signals for faster response times and lower CPU usage ([#46](https://github.com/freedesktop-rs/nmrs/issues/46))
- Replaced `tokio` with `futures-timer` for runtime-agnostic async support (fixes GTK/glib compatibility)

### Added

- `ActiveConnectionState` and `ConnectionStateReason` enums for detailed connection status tracking ([#46](https://github.com/freedesktop-rs/nmrs/issues/46))
- `monitor_network_changes()` API for real-time network list updates via D-Bus signals
- `NetworkManager` is now `Clone`
- Full support for Ethernet devices ([#88](https://github.com/freedesktop-rs/nmrs/issues/88))

### Fixed

- `forget()` now verifies device is disconnected before deleting saved connections ([#124](https://github.com/freedesktop-rs/nmrs/issues/124))
- `list_networks()` preserves security flags when deduplicating APs ([#123](https://github.com/freedesktop-rs/nmrs/issues/123))
- Fixed race condition in signal subscription where rapid state changes could be missed

## [0.4.0-beta] - 2025-12-11

### Breaking Changes

- Expanded `ConnectionError` enum with new variants (`AuthFailed`, `SupplicantConfigFailed`, `SupplicantTimeout`, `DhcpFailed`, `Timeout`, `Stuck`, `NoWifiDevice`, `WifiNotReady`, `NoSavedConnection`, `Failed(StateReason)`) - exhaustive matches will need a wildcard ([#82](https://github.com/freedesktop-rs/nmrs/issues/82))
- Return types changed from `zbus::Result<T>` to `Result<T, ConnectionError>` for structured error handling
- Renamed crate from `nmrs-core` to `nmrs`

### Added

- `StateReason` enum and `reason_to_error()` for mapping NetworkManager failure codes to typed errors ([#82](https://github.com/freedesktop-rs/nmrs/issues/82), [#85](https://github.com/freedesktop-rs/nmrs/issues/85))
- Comprehensive documentation across all modules ([#82](https://github.com/freedesktop-rs/nmrs/issues/82))
- Logging support via `log` crate facade ([#87](https://github.com/freedesktop-rs/nmrs/issues/87))

### Changed

- Decomposed `connect()` into smaller helper functions ([#81](https://github.com/freedesktop-rs/nmrs/issues/81))
- Extracted disconnect + wait logic to unified helper ([#79](https://github.com/freedesktop-rs/nmrs/issues/79))
- Unified state polling logic ([#80](https://github.com/freedesktop-rs/nmrs/issues/80))
- Eliminated network lookup duplication via shared helper function ([#83](https://github.com/freedesktop-rs/nmrs/issues/83))
- Replaced `eprintln!` with structured logging (`debug!`, `info!`, `warn!`, `error!`) ([#87](https://github.com/freedesktop-rs/nmrs/issues/87))

### Fixed

- Auth error mapping now properly distinguishes supplicant failures, DHCP errors, and timeouts ([#82](https://github.com/freedesktop-rs/nmrs/issues/82), [#85](https://github.com/freedesktop-rs/nmrs/issues/85), [#116](https://github.com/freedesktop-rs/nmrs/issues/116))
- `bitrate` property now fetches real connection speeds ([#110](https://github.com/freedesktop-rs/nmrs/issues/110))

## [0.3.0-beta] - 2025-12-08

### Added

- CI: Automated release workflow ([#105](https://github.com/freedesktop-rs/nmrs/pull/105))

## [0.2.0-beta] - 2025-12-03

### Added

- CI: Nix derivation test ([#57](https://github.com/freedesktop-rs/nmrs/pull/57))
- Prevent multiple instances from running by introducing a file lock ([#65](https://github.com/freedesktop-rs/nmrs/pull/65))
- CI+tests: Cross platform builds, API testing, unit testing and integration testing ([#95](https://github.com/freedesktop-rs/nmrs/pull/96))
- Minor refactors (see issue #77) - ([#91](https://github.com/freedesktop-rs/nmrs/pull/91))

## [0.1.1-beta] - 2025-11-21

### Added

- Added GNOME/GTK dependencies to `flake.nix` for NixOS development ([#53](https://github.com/freedesktop-rs/nmrs/pull/53))

## [0.1.0-beta] - 2025-11-20

### Added

- Initial BETA release of nmrs core library
- WPA/WPA2 network connection support
- EAP connections (initial support)
- Ability to forget previously saved networks
- Authentication-failure handling
- DBus proxy that subscribes directly to NetworkManager signals
- Nix flake for reproducible development environment ([#47](https://github.com/freedesktop-rs/nmrs/pull/47))
- Initial model/builder tests ([#48](https://github.com/freedesktop-rs/nmrs/pull/48))

### Fixed

- Network connection failure states with better error handling ([#52](https://github.com/freedesktop-rs/nmrs/pull/52))
- Network deduplication
- DBus API mismatches ([#49](https://github.com/freedesktop-rs/nmrs/pull/49))
- Saved connections handling

### Known Issues

- EAP connections default to no certificates (advanced certificate management coming in future releases)

[Unreleased]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v3.5.13...HEAD
[3.5.13]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v3.5.12...nmrs-v3.5.13
[3.5.12]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v3.5.11...nmrs-v3.5.12
[3.5.11]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v3.5.10...nmrs-v3.5.11
[3.5.10]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v3.5.7...nmrs-v3.5.10
[3.5.7]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v3.5.6...nmrs-v3.5.7
[3.5.6]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v3.5.5...nmrs-v3.5.6
[3.5.5]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v3.5.4...nmrs-v3.5.5
[3.5.4]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v3.5.3...nmrs-v3.5.4
[3.5.3]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v3.5.2...nmrs-v3.5.3
[3.5.2]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v3.5.1...nmrs-v3.5.2
[3.5.1]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v3.5.0...nmrs-v3.5.1
[3.5.0]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v3.4.2...nmrs-v3.5.0
[3.4.2]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v3.4.1...nmrs-v3.4.2
[3.4.1]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v3.4.0...nmrs-v3.4.1
[3.4.0]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v3.3.0...nmrs-v3.4.0
[3.3.0]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v3.2.2...nmrs-v3.3.0
[3.2.2]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v3.2.1...nmrs-v3.2.2
[3.2.1]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v3.2.0...nmrs-v3.2.1
[3.2.0]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v3.1.5...nmrs-v3.2.0
[3.1.5]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v3.1.4...nmrs-v3.1.5
[3.1.4]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v3.1.3...nmrs-v3.1.4
[3.1.3]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v3.1.1...nmrs-v3.1.3
[3.1.1]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v3.1.0...nmrs-v3.1.1
[3.1.0]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v3.0.1...nmrs-v3.1.0
[3.0.1]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v3.0.0...nmrs-v3.0.1
[3.0.0]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v2.4.0...nmrs-v3.0.0
[2.4.0]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v2.3.0...nmrs-v2.4.0
[2.3.0]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v2.2.0...nmrs-v2.3.0
[2.2.0]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v2.0.1...nmrs-v2.2.0
[2.0.1]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v2.0.0...nmrs-v2.0.1
[2.0.0]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v1.3.5...nmrs-v2.0.0
[1.3.5]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v1.3.0...nmrs-v1.3.5
[1.3.0]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v1.2.0...nmrs-v1.3.0
[1.2.0]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v1.1.0...nmrs-v1.2.0
[1.1.0]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v1.0.1...nmrs-v1.1.0
[1.0.1]: https://github.com/freedesktop-rs/nmrs/compare/nmrs-v1.0.0...nmrs-v1.0.1
[1.0.0]: https://github.com/freedesktop-rs/nmrs/compare/v0.5.0-beta...nmrs-v1.0.0
[0.5.0-beta]: https://github.com/freedesktop-rs/nmrs/compare/v0.4.0-beta...v0.5.0-beta
[0.4.0-beta]: https://github.com/freedesktop-rs/nmrs/compare/v0.3.0-beta...v0.4.0-beta
[0.3.0-beta]: https://github.com/freedesktop-rs/nmrs/compare/v0.2.0-beta...v0.3.0-beta
[0.2.0-beta]: https://github.com/freedesktop-rs/nmrs/compare/v0.1.1-beta...v0.2.0-beta
[0.1.1-beta]: https://github.com/freedesktop-rs/nmrs/compare/v0.1.0-beta...v0.1.1-beta
[0.1.0-beta]: https://github.com/freedesktop-rs/nmrs/releases/tag/v0.1.0-beta
