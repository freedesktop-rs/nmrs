# Settings Module

The `nmrs::settings` module has a typed, editable struct for each kind of saved
profile. A struct is loaded from a profile, changed through its fields, and
turned into a [`SettingsPatch`](./models.md#settingspatch) that holds what
changed. [Typed, Editable Settings](../guide/settings.md) is the guide; this
page lists the types.

## Loading and Saving

| Call | Description |
|------|-------------|
| [`NetworkManager::settings::<T>(uuid)`](./network-manager.md#connection-profile-methods) | Fetch a profile and parse it as `T` |
| [`SavedConnection::parse_settings::<T>()`](./models.md#savedconnection) | Parse a profile that is already loaded, with no D-Bus call |
| `T::from_raw_dict(raw)` | Parse the dictionary `get_saved_connection_raw` returns |
| `profile.to_patch()` | Build a `SettingsPatch` with the changes since the load |
| `profile.to_owned_dict()` | Serialize every key the type models, including defaults |
| [`NetworkManager::update_saved_connection(uuid, patch)`](./network-manager.md#connection-profile-methods) | Merge the patch into the saved profile |

Use `to_patch()` to save. `to_owned_dict()` leaves out the keys the type does
not model, so it is not a replacement for the profile.

## TypedSettings

Every profile type implements `TypedSettings`, which is the bound on
`NetworkManager::settings` and `SavedConnection::parse_settings`:

```rust
pub trait TypedSettings: Sized {
    const CONNECTION_TYPE: &'static str;

    fn from_raw_dict(
        settings: HashMap<String, HashMap<String, OwnedValue>>,
    ) -> nmrs::Result<Self>;

    fn to_patch(&self) -> nmrs::Result<SettingsPatch>;
}
```

## Profile Types

Each type loads profiles of one `connection.type`. Its own sections are fields
named as in the table. A section typed `Option` is `None` when the profile does
not have it.

| Type | `connection.type` | Fields for its own sections |
|------|-------------------|-----------------------------|
| `WiFiSettings` | `802-11-wireless` | `wifi: WirelessSection`, `wifi_security: Option<WirelessSecuritySection>`, `ieee_auth: Option<IeeeAuthSection>` |
| `EthernetSettings` | `802-3-ethernet` | `ethernet: EthernetSection` |
| `WireGuardSettings` | `wireguard` | `wireguard: WireGuardSection` |
| `VpnSettings` | `vpn` | `vpn: VpnSection` |
| `BluetoothSettings` | `bluetooth` | `bluetooth: BluetoothSection` |
| `BondSettings` | `bond` | `bond: BondSection` |
| `BridgeSettings` | `bridge` | `bridge: BridgeSection` |
| `VlanSettings` | `vlan` | `vlan: VlanSection`, `ethernet: Option<EthernetSection>` |
| `GsmSettings` | `gsm` | `gsm: GsmSection` |
| `CdmaSettings` | `cdma` | `cdma: CdmaSection` |

Every type also has the shared sections:

| Field | Type | Section |
|-------|------|---------|
| `connection` | `ConnectionSection` | `connection` |
| `ipv4` | `Option<IpV4Section>` | `ipv4` |
| `ipv6` | `Option<IpV6Section>` | `ipv6` |
| `proxy` | `Option<ProxySection>` | `proxy` |

`ipv4` and `ipv6` are `None` on profiles NetworkManager gives no IP
configuration, such as bond and bridge ports.

## Section Types

| Module | Types |
|--------|-------|
| `nmrs::settings::common` | `ConnectionSection`, `IpV4Section`, `IpV6Section`, `ProxySection`, the address, route, and routing-rule entries, `IpMethod`, `BoolWithDefault` |
| `nmrs::settings::wifi` | `WirelessSection`, `WirelessSecuritySection`, `IeeeAuthSection`, and their enums |
| `nmrs::settings::ethernet` | `EthernetSection` |
| `nmrs::settings::wireguard` | `WireGuardSection`, `WireGuardPeerEntry` |
| `nmrs::settings::vpn` | `VpnSection`, `OpenVpnOptions` |
| `nmrs::settings::bluetooth` | `BluetoothSection`, `BluetoothType` |
| `nmrs::settings::bond` | `BondSection` |
| `nmrs::settings::bridge` | `BridgeSection`, `BridgeVlan` |
| `nmrs::settings::vlan` | `VlanSection`, `VlanProtocol` |
| `nmrs::settings::mobile` | `GsmSection`, `CdmaSection` |

`nmrs::settings` re-exports the contents of `common`, every `*Settings` type,
and most section types. `IeeeAuthSection`, `BridgeVlan`, and the Wi-Fi enums
are only in their own module.

A section has one public field per key. A key NetworkManager leaves out of a
profile is at its default: fields typed `Option` read `None` for it, and the
others read the default value. Secret fields, such as
`WirelessSecuritySection::psk` and `WireGuardSection::private_key`, are `None`
after a load, because NetworkManager does not return secrets when a profile is
read.

`VpnSettings::openvpn_options()` returns the `vpn.data` map of an OpenVPN
profile as `OpenVpnOptions`, and `None` for another VPN plugin.

## Errors

Loading returns
[`ConnectionError::SettingsParse`](./errors.md) when the profile is of another
connection type, a required section or key is missing, or a value does not have
the expected type. `NetworkManager::settings` also returns
`SavedConnectionNotFound` for a UUID NetworkManager does not have.

## Full API Reference

See [docs.rs/nmrs::settings](https://docs.rs/nmrs/latest/nmrs/settings/index.html)
for every field of every section.
