//! Edit a saved Wi-Fi profile through the typed settings.
//!
//! Run: `cargo run --example settings_edit_wifi_settings -- "MyWiFi"`
//!
//! Turns autoconnect off and gives the profile a static IPv4 address, after
//! asking for confirmation. The profile is updated but not activated.

use nmrs::NetworkManager;
use nmrs::settings::common::{IpMethod, Ipv4AddressData};
use nmrs::settings::wifi::WiFiSettings;
use std::{
    io::{self, Write},
    net::Ipv4Addr,
};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let nm = NetworkManager::new().await?;
    let name = std::env::args().nth(1).unwrap_or_else(|| "MyWiFi".into());

    let saved = nm
        .list_saved_connections()
        .await?
        .into_iter()
        .find(|s| s.id == name)
        .ok_or_else(|| format!("saved connection {name:?} not found"))?;

    let mut wifi: WiFiSettings = nm.settings(&saved.uuid).await?;
    println!(
        "loaded {} ({}) — ssid={:?} autoconnect={}",
        saved.id,
        saved.uuid,
        wifi.wifi.ssid_lossy(),
        wifi.connection.autoconnect,
    );
    let Some(ipv4) = wifi.ipv4.as_mut() else {
        return Err(format!("saved connection {name:?} has no ipv4 section").into());
    };

    eprintln!("WARNING: this will update the saved Wi-Fi profile; it will not activate it.");
    println!("Planned changes:");
    println!(
        "  connection.autoconnect: {} -> false",
        wifi.connection.autoconnect
    );
    println!("  ipv4.method: {:?} -> Manual", ipv4.method);
    println!("  append IPv4 address: 192.168.1.42/24 (no gateway)");
    print!(
        "Apply these changes to {:?} ({})? Type 'yes' to continue: ",
        saved.id, saved.uuid
    );
    io::stdout().flush()?;
    let mut confirmation = String::new();
    io::stdin().read_line(&mut confirmation)?;
    if confirmation.trim() != "yes" {
        println!("Cancelled; no profile changes made.");
        return Ok(());
    }

    ipv4.method = IpMethod::Manual;
    ipv4.address_data
        .push(Ipv4AddressData::new(Ipv4Addr::new(192, 168, 1, 42), 24));
    wifi.connection.autoconnect = false;

    nm.update_saved_connection(&saved.uuid, wifi.to_patch()?)
        .await?;

    let wifi: WiFiSettings = nm.settings(&saved.uuid).await?;
    println!(
        "saved — autoconnect={} ipv4={:?}",
        wifi.connection.autoconnect,
        wifi.ipv4.map(|ipv4| ipv4.method)
    );
    Ok(())
}
