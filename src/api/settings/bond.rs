use std::collections::HashMap;

use zbus::zvariant::{OwnedValue, Value};

use crate::ConnectionError;
use crate::api::settings::profile::parse_string_map;

/// Typed NetworkManager `bond` settings.
#[non_exhaustive]
#[derive(Debug, Default, Clone)]
pub struct BondSection {
    /// Bond option names and their string values.
    pub options: HashMap<String, String>,
}

impl TryFrom<&HashMap<String, OwnedValue>> for BondSection {
    type Error = ConnectionError;

    fn try_from(value: &HashMap<String, OwnedValue>) -> Result<Self, Self::Error> {
        let options = parse_string_map(value, "options")?;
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
