# Typed, Editable Settings

The `nmrs::settings` module mirrors NetworkManager's `a{sa{sv}}` settings
dictionary with strongly typed Rust structs. Unlike the read-only decode in
[`SavedConnection`](../api/models.md#savedconnection), these structs are
*editable*: you can load a profile, mutate individual fields, and write a merge
patch back.

Every connection type has a corresponding `*Settings` struct:

| Type | Struct | `connection.type` |
|------|--------|-------------------|
| Wi-Fi | `WiFiSettings` | `802-11-wireless` |
| Ethernet | `EthernetSettings` | `802-3-ethernet` |
| WireGuard | `WireGuardSettings` | `wireguard` |
| VPN, OpenVPN included | `VpnSettings` | `vpn` |
| Bluetooth | `BluetoothSettings` | `bluetooth` |
| Bond | `BondSettings` | `bond` |
| Bridge | `BridgeSettings` | `bridge` |
| VLAN | `VlanSettings` | `vlan` |
| GSM / CDMA | `GsmSettings` / `CdmaSettings` | `gsm` / `cdma` |

## Loading and editing

```rust
use nmrs::NetworkManager;
use nmrs::settings::common::{IpMethod, Ipv4AddressData};
use nmrs::settings::WiFiSettings;

#[tokio::main]
async fn main() -> nmrs::Result<()> {
    let nm = NetworkManager::new().await?;

    let saved = nm
        .list_saved_connections()
        .await?
        .into_iter()
        .find(|s| s.id == "HomeWiFi")
        .expect("profile exists");

    // Fetch and parse in one call:
    let mut wifi: WiFiSettings = nm.settings(&saved.uuid).await?;

    wifi.connection.autoconnect = false;
    if let Some(ipv4) = wifi.ipv4.as_mut() {
        ipv4.method = IpMethod::Manual;
        ipv4.address_data
            .push(Ipv4AddressData::new("192.168.1.42".parse().unwrap(), 24));
    }

    // Build a merge patch and apply it.
    nm.update_saved_connection(&saved.uuid, wifi.to_patch()?).await?;
    Ok(())
}
```

`to_patch()` returns a [`SettingsPatch`](../api/models.md#settingspatch) that only contains
the keys you touched; NetworkManager preserves everything else in the saved
profile.

## Parsing from an already-loaded profile

If you have already fetched a [`SavedConnection`](../api/models.md#savedconnection),
reuse its cached raw settings to avoid an extra D-Bus round trip:

```rust
use nmrs::settings::WiFiSettings;

let wifi: WiFiSettings = saved.parse_settings()?;
```

## Error handling

All settings methods return `nmrs::Result`. Parse failures surface as
[`ConnectionError::SettingsParse`](../api/errors.md).

## IP configuration

Both the editable `IpV4Section` / `IpV6Section` and the decoded
[`IpSettings`](../api/models.md#savedconnection) share the `nmrs::IpMethod`
enum. You can move between the two representations:

```rust
use nmrs::IpSettings;
use nmrs::settings::IpV4Section;
use std::net::Ipv4Addr;

let decoded: IpSettings<Ipv4Addr> = some_section.clone().into();
let editable: IpV4Section = decoded.into();
```

## Examples

The repository ships four runnable examples: Wi-Fi and Ethernet profile
inspection, plus Wi-Fi and Ethernet edits. The edit examples print the exact
changes and require typing `yes` before they update the saved profile.

## Next Steps

- [Connection Profiles](./profiles.md) – the rest of the saved-connection API
- [Models Module](../api/models.md) – the read-only `SavedConnection` decode
- [Error Handling](./error-handling.md) – handling connection errors
