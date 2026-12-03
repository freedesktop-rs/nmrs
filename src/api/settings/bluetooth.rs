use std::collections::HashMap;

use zbus::zvariant::{OwnedValue, Value};

use crate::ConnectionError;

string_enum!(
    #[doc = "Bluetooth network role used by NetworkManager."]
    BluetoothType {
    PanU => "panu",
    Dun => "dun",
    Nap => "nap",
    }
);

/// Typed NetworkManager `bluetooth` settings.
#[non_exhaustive]
#[derive(Debug, Clone)]
pub struct BluetoothSection {
    /// The NetworkManager `bluetooth.bdaddr` property, as six raw bytes.
    pub bdaddr: Vec<u8>,
    /// The Bluetooth network role (`bluetooth.type`).
    pub bt_type: BluetoothType,
}

impl BluetoothSection {
    /// A section for the device at `bdaddr`, used in the given role.
    #[must_use]
    pub fn new(bdaddr: impl Into<Vec<u8>>, bt_type: BluetoothType) -> Self {
        Self {
            bdaddr: bdaddr.into(),
            bt_type,
        }
    }
}

impl TryFrom<&HashMap<String, OwnedValue>> for BluetoothSection {
    type Error = ConnectionError;

    fn try_from(value: &HashMap<String, OwnedValue>) -> Result<Self, Self::Error> {
        Ok(Self {
            bdaddr: extract_vec_field!(value, "bdaddr", u8)?,
            bt_type: BluetoothType::from(extract_field!(value, "type", String)?),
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
