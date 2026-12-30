# Typed, Editable Settings

The `nmrs::settings` module mirrors NetworkManager's `a{sa{sv}}` settings
dictionary with strongly typed Rust structs. Unlike the read-only decode in
[`SavedConnection`](../api/models.md#savedconnection), these structs are
*editable*: you can load a profile, mutate individual fields, and write a merge
patch back.

A saved connection profile is a set of sections, such as `connection`, `ipv4`,
and `802-11-wireless`, and each section is a set of keys. Every section has a
struct with one field per key, and a `*Settings` struct has one field per
section of the profiles it loads. All of them are listed in the
[API docs](https://docs.rs/nmrs/latest/nmrs/settings/).

Each `*Settings` struct loads profiles of one `connection.type`:

| Type | Struct | `connection.type` |
|------|--------|-------------------|
| Wi-Fi | `WiFiSettings` | `802-11-wireless` |
| Ethernet | `EthernetSettings` | `802-3-ethernet` |
| WireGuard | `WireGuardSettings` | `wireguard` |
| VPN plugins such as OpenVPN | `VpnSettings` | `vpn` |
| Bluetooth | `BluetoothSettings` | `bluetooth` |
| Bond | `BondSettings` | `bond` |
| Bridge | `BridgeSettings` | `bridge` |
| VLAN | `VlanSettings` | `vlan` |
| GSM / CDMA | `GsmSettings` / `CdmaSettings` | `gsm` / `cdma` |

A profile only loads as the struct for its own type. Asking for another one
fails with [`ConnectionError::SettingsParse`](../api/errors.md). For a type that
is not in the table, `nm.get_saved_connection_raw(uuid)` returns the settings as
the raw dictionary.

## Loading and editing

```rust
use nmrs::NetworkManager;
use nmrs::settings::common::{IpMethod, Ipv4AddressData};
use nmrs::settings::WiFiSettings;

#[tokio::main]
async fn main() -> nmrs::Result<()> {
    let nm = NetworkManager::new().await?;

    let uuid = nm
        .get_saved_connection_uuid("HomeWiFi")
        .await?
        .expect("profile exists");

    // Fetch and parse in one call:
    let mut wifi: WiFiSettings = nm.settings(&uuid).await?;

    wifi.connection.autoconnect = false;
    if let Some(ipv4) = wifi.ipv4.as_mut() {
        ipv4.method = IpMethod::Manual;
        ipv4.address_data
            .push(Ipv4AddressData::new("192.168.1.42".parse().unwrap(), 24));
    }

    // Build a merge patch and apply it.
    nm.update_saved_connection(&uuid, wifi.to_patch()?).await?;
    Ok(())
}
```

The struct remembers the settings it was loaded with. `to_patch()` compares
them with the fields as they are now and returns the difference as a
[`SettingsPatch`](../api/models.md#settingspatch). Keys whose value changed go
in its `raw_overlay` field. Keys that were cleared, such as a gateway set to
`None`, go in its `remove` field, and so does a section set to `None`. A struct
that was not edited gives an empty patch.

[`update_saved_connection`](./profiles.md#updating-a-profile) reads the profile
again and merges the patch into it, so every key the edit left alone keeps the
value NetworkManager has for it, including keys these structs do not model.

Saving changes the stored profile. A device that is already connected with it
keeps its configuration until the profile is activated again, except for
`connection.zone` and `connection.metered`, which NetworkManager applies at
once.

## Secrets

NetworkManager does not return secrets when a profile is read, so fields such
as `wifi_security.psk`, `ieee_auth.password`, and `wireguard.private_key` load
as `None`. A field that is still `None` when the profile is saved is not a
change, so the saved secret stays.

Setting a secret is the one edit that does not leave the other keys alone. When
an update carries any secret, NetworkManager replaces all of the profile's
secrets with the ones in that update. To change one and keep the rest, load the
profile with `nm.settings_with_secrets(uuid)`: `to_patch()` then sends the
others back unchanged. Clearing every secret of a profile removes none of them,
because the update then carries no secrets.

If a secret agent is registered and doesn't supply anything, a setting can load
without the secrets NetworkManager stores for it. This is most likely on a VPN
profile. Check that the secrets you want to keep were loaded before saving.

## Parsing a `SavedConnection` you already have

A [`SavedConnection`](../api/models.md#savedconnection) from
`list_saved_connections` or `get_saved_connection` keeps the settings it was
decoded from. `parse_settings` reads those, so it makes no D-Bus call, where
`nm.settings(uuid)` would fetch the profile again:

```rust
use nmrs::settings::WiFiSettings;

for saved in nm.list_saved_connections().await? {
    if saved.connection_type == "802-11-wireless" {
        let wifi: WiFiSettings = saved.parse_settings()?;
        println!("{}: {}", saved.id, wifi.wifi.ssid_lossy());
    }
}
```

## Error handling

All settings methods return `nmrs::Result`, whose error type is
[`ConnectionError`](../api/errors.md). A profile that does not load as the
requested struct gives `ConnectionError::SettingsParse`. Its `field` names the
key that is missing, has an unexpected D-Bus type, or holds a value the struct
cannot represent, and its `reason` says which. `nm.settings(uuid)` also returns
`SavedConnectionNotFound` when NetworkManager has no profile with that UUID.

## Converting to and from `IpSettings`

A [`SavedConnection`](../api/models.md#savedconnection) carries its IP
configuration as the decoded `IpSettings`, in its `ipv4` and `ipv6` fields. The
editable `IpV4Section` / `IpV6Section` convert into that type and back. Both
sides use the same `IpMethod` enum, which `nmrs::settings` re-exports from the
crate root:

```rust
use nmrs::IpSettings;
use nmrs::settings::IpV4Section;
use std::net::Ipv4Addr;

let section: IpV4Section = wifi.ipv4.clone().unwrap_or_default();
let decoded: IpSettings<Ipv4Addr> = section.into();
let editable: IpV4Section = decoded.into();
```

`IpSettings` holds the method, addresses, gateway, DNS servers and search
domains, routes, and the `never-default` and `ignore-auto-dns` flags. Converting
a section into it drops every other key, such as the DHCP options, `may-fail`,
and the routing rules, and converting back fills them with NetworkManager's
defaults. Edit the section itself when the profile has to keep them.

## Examples

The repository ships four runnable examples in `examples/`:

| Example | What it does |
|---------|--------------|
| `settings_inspect_wifi_settings` | Prints every saved Wi-Fi profile |
| `settings_inspect_ethernet_settings` | Prints every saved Ethernet profile |
| `settings_edit_wifi_settings` | Turns autoconnect off and adds a static IPv4 address |
| `settings_edit_ethernet_settings` | Changes a few Ethernet options |

Run one with `cargo run --example settings_inspect_wifi_settings`. The edit
examples take the profile name as an argument, print the exact changes, and
require typing `yes` before they update the saved profile.

## Next Steps

- [Connection Profiles](./profiles.md) – the rest of the saved-connection API
- [Settings Module](../api/settings.md) – the profile types and their sections
- [Models Module](../api/models.md) – the read-only `SavedConnection` decode
- [Error Handling](./error-handling.md) – handling connection errors
