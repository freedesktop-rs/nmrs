//! Print every saved Ethernet profile through the typed settings.
//!
//! Run: `cargo run --example settings_inspect_ethernet_settings`

use nmrs::NetworkManager;
use nmrs::settings::ethernet::EthernetSettings;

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
        if saved.connection_type != "802-3-ethernet" {
            continue;
        }
        let eth: EthernetSettings = saved.parse_settings()?;
        println!(
            "{}\n  uuid:                       {}\n  mtu:                        {}\n  auto_negotiate:             {}\n  speed:                      {}\n  mac:                        {}\n  duplex:                     {:?}\n  accept_all_mac_addresses:   {}\n  wake_on_lan:                0x{:x}\n  mac_address_blacklist:      {:?}\n  s390_options:               {:?}\n  autoconnect:                {}",
            saved.id,
            saved.uuid,
            eth.ethernet.mtu,
            eth.ethernet.auto_negotiate,
            eth.ethernet.speed,
            mac(eth.ethernet.mac_address.as_ref()),
            eth.ethernet.duplex,
            eth.ethernet.accept_all_mac_addresses,
            eth.ethernet.wake_on_lan,
            eth.ethernet.mac_address_blacklist,
            eth.ethernet.s390_options,
            eth.connection.autoconnect,
        );
        // A port of a bond or bridge has no IP configuration of its own.
        if let Some(ipv4) = &eth.ipv4 {
            println!("  ipv4:                       {}", ipv4.method);
            for addr in &ipv4.address_data {
                println!("  ipv4 addr:   {}/{}", addr.address, addr.prefix);
            }
        }
        println!();
        found += 1;
    }
    if found == 0 {
        println!("no saved ethernet connections");
    }
    Ok(())
}
