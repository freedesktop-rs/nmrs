use std::collections::HashMap;

use zbus::zvariant::{Dict, OwnedValue, Value};

use crate::api::settings::error::SettingsError;

/// Typed NetworkManager `bond` settings.
#[derive(Debug, Clone)]
pub struct BondSection {
    /// Bond option names and their string values.
    pub options: HashMap<String, String>,
}

impl TryFrom<&HashMap<String, OwnedValue>> for BondSection {
    type Error = SettingsError;

    fn try_from(value: &HashMap<String, OwnedValue>) -> Result<Self, Self::Error> {
        let options = match value.get("options") {
            Some(value) => {
                let dict = value
                    .downcast_ref::<Dict<'_, '_>>()
                    .map_err(|_| SettingsError::FailedDowncast(("options", "Dict")))?;
                let mut result = HashMap::new();
                for (key, value) in dict.iter() {
                    let key = match key {
                        Value::Str(value) => value.to_string(),
                        _ => {
                            return Err(SettingsError::FailedDowncast(("options", "string key")));
                        }
                    };
                    let value = match value {
                        Value::Str(value) => value.to_string(),
                        _ => {
                            return Err(SettingsError::FailedDowncast(("options", "string value")));
                        }
                    };
                    result.insert(key, value);
                }
                result
            }
            None => HashMap::new(),
        };
        Ok(Self { options })
    }
}

impl From<BondSection> for HashMap<&'static str, Value<'static>> {
    fn from(value: BondSection) -> Self {
        HashMap::from([("options", Value::from(value.options))])
    }
}

define_typed_profile! {
    /// Typed editable representation of a saved bond connection profile.
    BondSettings {
        /// Bond settings.
        bond: BondSection = "bond",
    }
}
