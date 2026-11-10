#[macro_use]
mod macros;

#[macro_use]
mod profile;

/// Shared connection, IP, proxy, and common NetworkManager settings sections.
pub mod common;
/// Wi-Fi and wireless-security connection settings.
pub mod wifi;

/// Ethernet connection settings.
pub mod ethernet;

/// Errors produced while parsing or serializing typed settings.
pub mod error;

pub use error::SettingsError;

pub use common::*;
pub use wifi::{WiFiSettings, WirelessSection, WirelessSecuritySection};

pub use ethernet::{EthernetSection, EthernetSettings};
