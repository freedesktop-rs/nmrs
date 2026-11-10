#[macro_use]
mod macros;

#[macro_use]
mod profile;

/// Shared connection, IP, proxy, and common NetworkManager settings sections.
pub mod common;
/// Wi-Fi and wireless-security connection settings.
pub mod wifi;

/// Bluetooth connection settings.
pub mod bluetooth;
/// Bond connection settings.
pub mod bond;
/// Bridge and bridge-VLAN settings.
pub mod bridge;
/// Ethernet connection settings.
pub mod ethernet;
/// GSM and CDMA mobile-broadband settings.
pub mod mobile;
/// VLAN connection settings.
pub mod vlan;
/// Generic VPN and OpenVPN settings.
pub mod vpn;
/// Native WireGuard connection settings.
pub mod wireguard;

/// Errors produced while parsing or serializing typed settings.
pub mod error;

pub use error::SettingsError;

pub use bluetooth::{BluetoothSection, BluetoothSettings, BluetoothType};
pub use bond::{BondSection, BondSettings};
pub use bridge::{BridgeSection, BridgeSettings};
pub use common::*;
pub use mobile::{CdmaSection, CdmaSettings, GsmSection, GsmSettings};
pub use vlan::{VlanProtocol, VlanSection, VlanSettings};
pub use vpn::{OpenVpnOptions, OpenVpnSettings, VpnSection, VpnSettings};
pub use wifi::{WiFiSettings, WirelessSection, WirelessSecuritySection};
pub use wireguard::{WireGuardPeer, WireGuardSection, WireGuardSettings};

pub use ethernet::{EthernetSection, EthernetSettings};
