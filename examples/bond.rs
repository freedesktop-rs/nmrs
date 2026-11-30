//! Saves a bond profile and a port profile for each given interface.
//! Autoconnect is off, so nothing is activated; use `connect_by_uuid` to bring them up.
//! Usage: cargo run --example bond -- bond0 [eth0 eth1 ...]

use nmrs::NetworkManager;
use nmrs::builders::{BondBuilder, BondMode, BondPortBuilder};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let bond = args.next().unwrap_or_else(|| "bond0".into());
    let nm = NetworkManager::new().await?;

    let settings = BondBuilder::new(&bond)
        .mode(BondMode::ActiveBackup)
        .miimon(100)
        .autoconnect(false)
        .build()?;
    println!("saved bond {bond}: {}", nm.add_connection(settings).await?);

    for iface in args {
        let settings = BondPortBuilder::new(&bond, &iface)
            .autoconnect(false)
            .build()?;
        println!("saved port {iface}: {}", nm.add_connection(settings).await?);
    }
    Ok(())
}
