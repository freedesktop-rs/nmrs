use std::{collections::HashMap, str::FromStr};

use zbus::zvariant::{OwnedValue, Value};

use crate::api::settings::error::SettingsError;

string_enum!(
    #[doc = "Bluetooth network role used by NetworkManager."]
    BluetoothType {
    PanU => "panu",
    Dun => "dun",
    Nap => "nap",
    }
);

/// Typed NetworkManager `bluetooth` settings.
#[derive(Debug, Clone)]
pub struct BluetoothSection {
    /// The NetworkManager `bluetooth.bdaddr` property.
    pub bdaddr: String,
    /// The Bluetooth network role (`bluetooth.type`).
    pub bt_type: BluetoothType,
}

impl TryFrom<&HashMap<String, OwnedValue>> for BluetoothSection {
    type Error = SettingsError;

    fn try_from(value: &HashMap<String, OwnedValue>) -> Result<Self, Self::Error> {
        Ok(Self {
            bdaddr: extract_field!(value, "bdaddr", String)?,
            bt_type: BluetoothType::from_str(&extract_field!(value, "type", String)?)?,
        })
    }
}

impl From<BluetoothSection> for HashMap<&'static str, Value<'static>> {
    fn from(value: BluetoothSection) -> Self {
        HashMap::from([
            ("bdaddr", Value::from(value.bdaddr)),
            ("type", Value::from(value.bt_type.to_string())),
        ])
    }
}

define_typed_profile! {
    /// Typed editable representation of a saved Bluetooth connection profile.
    BluetoothSettings {
        /// Bluetooth settings.
        bluetooth: BluetoothSection = "bluetooth",
    }
}
