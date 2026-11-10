//! Print every saved Wi-Fi profile through the typed settings.
//!
//! Run: `cargo run --example settings_inspect_wifi_settings`
//!
//! `GetSettings` never returns secrets, so the PSK and the 802.1X passwords
//! are not part of what is shown.

use nmrs::NetworkManager;
use nmrs::settings::wifi::WiFiSettings;

/// A MAC address as NetworkManager stores it, six raw bytes, in the usual
/// colon-separated form.
fn mac(bytes: Option<&Vec<u8>>) -> String {
    bytes.map_or_else(
        || "-".into(),
        |bytes| {
            bytes
                .iter()
                .map(|byte| format!("{byte:02X}"))
                .collect::<Vec<_>>()
                .join(":")
        },
    )
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let nm = NetworkManager::new().await?;
    let mut found = 0;
    for saved in nm.list_saved_connections().await? {
        if saved.connection_type != "802-11-wireless" {
            continue;
        }
        let wifi: WiFiSettings = saved.parse_settings()?;

        let sec = wifi
            .wifi_security
            .as_ref()
            .map(|s| s.key_mgmt.to_string())
            .unwrap_or_else(|| "open".into());
        let psk_flags = wifi.wifi_security.as_ref().map_or(0, |s| s.psk_flags);

        println!(
            "{}\n  uuid:                  {}\n  ssid:                  {:?}\n  mode:                  {}\n  band:                  {}\n  channel:               {}\n  hidden:                {}\n  bssid:                 {}\n  mac:                   {}\n  cloned-mac:            {}\n  mtu:                   {}\n  security:              {}\n  psk-flags:             {}\n  autoconnect:           {}\n  interface:             {}",
            saved.id,
            saved.uuid,
            wifi.wifi.ssid_lossy(),
            wifi.wifi
                .mode
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_else(|| "-".into()),
            wifi.wifi
                .band
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_else(|| "-".into()),
            wifi.wifi.channel,
            wifi.wifi.hidden,
            mac(wifi.wifi.bssid.as_ref()),
            mac(wifi.wifi.mac_address.as_ref()),
            mac(wifi.wifi.cloned_mac_address.as_ref()),
            wifi.wifi.mtu,
            sec,
            psk_flags,
            wifi.connection.autoconnect,
            wifi.connection.interface_name.as_deref().unwrap_or("*"),
        );

        if let Some(ieee) = &wifi.ieee_auth {
            let eaps: Vec<String> = ieee.eap.iter().map(|e| e.to_string()).collect();
            println!(
                "  eap:                   {}\n  identity:              {}\n  phase2-auth:           {}\n  phase2-autheap:        {}\n  subject-match:         {:?}\n  system-ca-certs:       {}",
                eaps.join(","),
                ieee.identity.as_deref().unwrap_or("-"),
                ieee.phase2_auth
                    .as_ref()
                    .map(|p| p.to_string())
                    .unwrap_or_else(|| "-".into()),
                ieee.phase2_autheap
                    .as_ref()
                    .map(|p| p.to_string())
                    .unwrap_or_else(|| "-".into()),
                ieee.subject_match,
                ieee.system_ca_certs,
            );
        }
        if let Some(ipv4) = &wifi.ipv4 {
            println!(
                "  ipv4:                  {}\n  ipv4 gateway:          {:?}",
                ipv4.method, ipv4.gateway
            );
            for addr in &ipv4.address_data {
                println!("  ipv4 addr:             {}/{}", addr.address, addr.prefix);
            }
        }
        if let Some(ipv6) = &wifi.ipv6 {
            println!("  ipv6:                  {}", ipv6.method);
            for addr in &ipv6.address_data {
                println!("  ipv6 addr:             {}/{}", addr.address, addr.prefix);
            }
        }
        println!();
        found += 1;
    }
    if found == 0 {
        println!("no saved wifi connections");
    }
    Ok(())
}
