//! Typed, round-trippable NetworkManager saved-connection settings.
//!
//! This module mirrors NetworkManager's `a{sa{sv}}` settings dictionary with
//! strongly typed Rust structs. Each `*Settings` type can be parsed from a raw
//! profile via [`TypedSettings::from_raw_dict`],
//! mutated in place, and serialized back into a merge [`crate::SettingsPatch`]
//! suitable for [`crate::NetworkManager::update_saved_connection`].
//!
//! Unlike the read-only decode in [`crate::models::SettingsSummary`], these
//! structs are *editable*. A profile remembers what it was loaded with, and
//! [`TypedSettings::to_patch`] writes back only the keys whose value changed
//! and removes the ones that were cleared. Keys this module has no field for,
//! and keys left untouched, stay as NetworkManager has them.
//!
//! A key NetworkManager leaves out of a profile is at its default. Fields
//! typed `Option` read `None` for those; the others read the default value
//! itself. Secrets are never part of `GetSettings`, so secret fields are
//! `None` unless the profile was loaded with
//! [`crate::NetworkManager::settings_with_secrets`].
//!
//! # Examples
//!
//! ```no_run
//! use nmrs::NetworkManager;
//! use nmrs::settings::WiFiSettings;
//! use nmrs::settings::common::IpMethod;
//!
//! # async fn run() -> nmrs::Result<()> {
//! let nm = NetworkManager::new().await?;
//! let saved = nm.list_saved_connections().await?
//!     .into_iter().find(|s| s.id == "HomeWiFi").unwrap();
//!
//! let raw = nm.get_saved_connection_raw(&saved.uuid).await?;
//! let mut wifi = WiFiSettings::from_raw_dict(raw)?;
//! wifi.connection.autoconnect = false;
//! if let Some(ipv4) = wifi.ipv4.as_mut() {
//!     ipv4.method = IpMethod::Manual;
//! }
//! nm.update_saved_connection(&saved.uuid, wifi.to_patch()?).await?;
//! # Ok(())
//! # }
//! ```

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

mod error;

#[cfg(test)]
mod fixtures;
#[cfg(test)]
#[path = "tests.rs"]
mod tests;

use std::collections::HashMap;

use zbus::zvariant::OwnedValue;

use crate::SettingsPatch;

pub use bluetooth::{BluetoothSection, BluetoothSettings, BluetoothType};
pub use bond::{BondSection, BondSettings};
pub use bridge::{BridgeSection, BridgeSettings};
pub use common::*;
pub use mobile::{CdmaSection, CdmaSettings, GsmSection, GsmSettings};
pub use vlan::{VlanProtocol, VlanSection, VlanSettings};
pub use vpn::{OpenVpnOptions, VpnSection, VpnSettings};
pub use wifi::{WiFiSettings, WirelessSection, WirelessSecuritySection};
pub use wireguard::{WireGuardPeerEntry, WireGuardSection, WireGuardSettings};

pub use ethernet::{EthernetSection, EthernetSettings};

pub(crate) use profile::{SECRET_KEYS, unmodeled_attributes, with_attributes};

/// A NetworkManager saved-connection profile that can be parsed from, and
/// serialized back into NetworkManager's raw `a{sa{sv}}` dictionary.
///
/// Every built-in `*Settings` type implements this trait for common parsing and
/// patch-building behavior.
///
/// The companion [`TypedSettings::to_patch`] produces a merge patch: keys and
/// sections you do not touch are preserved by NetworkManager when the patch is
/// applied.
pub trait TypedSettings: Sized {
    /// The `connection.type` of the profiles this type loads, such as
    /// `802-11-wireless`.
    const CONNECTION_TYPE: &'static str;

    /// Parse a raw `GetSettings` dictionary into this typed representation.
    ///
    /// Returns [`SettingsParse`](crate::ConnectionError::SettingsParse) when
    /// the profile is of another connection type, a required section or key
    /// is missing, or a stored value does not match the expected type.
    fn from_raw_dict(settings: HashMap<String, HashMap<String, OwnedValue>>)
    -> crate::Result<Self>;

    /// Build a merge [`SettingsPatch`] holding what changed since the profile
    /// was loaded.
    ///
    /// NetworkManager replaces all of a profile's secrets on an update that
    /// carries any, so when one changes or is cleared the patch holds the
    /// other loaded secrets too. Secrets the profile was loaded without are
    /// then lost; load the profile with
    /// [`NetworkManager::settings_with_secrets`](crate::NetworkManager::settings_with_secrets)
    /// to keep them.
    ///
    /// Clearing every secret of a profile removes none of them: the update
    /// then carries no secrets, and NetworkManager keeps the stored ones.
    fn to_patch(&self) -> crate::Result<SettingsPatch>;
}
