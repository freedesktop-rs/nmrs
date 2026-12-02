use std::{collections::HashMap, str::FromStr};

use zbus::zvariant::{OwnedValue, Value};

use crate::api::settings::error::SettingsError;

use super::ethernet::EthernetSection;

string_enum!(
    #[doc = "VLAN encapsulation protocol."]
    VlanProtocol {
    Dot1Q => "802.1Q",
    Dot1Ad => "802.1ad",
    }
);

/// Typed NetworkManager `vlan` settings.
#[derive(Debug, Clone)]
pub struct VlanSection {
    /// The NetworkManager `vlan.parent` property.
    pub parent: String,
    /// The VLAN identifier, in the range 1 through 4094.
    pub id: u16,
    /// The NetworkManager `vlan.flags` property.
    pub flags: Option<u32>,
    /// The NetworkManager `vlan.ingress-priority-map` property.
    pub ingress_priority_map: Option<Vec<String>>,
    /// The NetworkManager `vlan.egress-priority-map` property.
    pub egress_priority_map: Option<Vec<String>>,
    /// The NetworkManager `vlan.interface-name` property.
    pub interface_name: Option<String>,
    /// The NetworkManager `vlan.protocol` property.
    pub protocol: Option<VlanProtocol>,
}

impl TryFrom<&HashMap<String, OwnedValue>> for VlanSection {
    type Error = SettingsError;

    fn try_from(value: &HashMap<String, OwnedValue>) -> Result<Self, Self::Error> {
        let id = extract_field!(value, "id", u32)?;
        if !(1..=4094).contains(&id) {
            return Err(SettingsError::FromStrError(
                id.to_string(),
                "VLAN ID (1..=4094)",
            ));
        }
        let protocol = extract_optional_field!(value, "protocol", String)?
            .map(|value| VlanProtocol::from_str(&value))
            .transpose()?;
        Ok(Self {
            parent: extract_field!(value, "parent", String)?,
            id: id as u16,
            flags: extract_optional_field!(value, "flags", u32)?,
            ingress_priority_map: extract_optional_vec_field!(
                value,
                "ingress-priority-map",
                String
            )?,
            egress_priority_map: extract_optional_vec_field!(value, "egress-priority-map", String)?,
            interface_name: extract_optional_field!(value, "interface-name", String)?,
            protocol,
        })
    }
}

impl From<VlanSection> for HashMap<&'static str, Value<'static>> {
    fn from(value: VlanSection) -> Self {
        let mut result = HashMap::new();
        insert_value!(result, "parent", value.parent);
        insert_value!(result, "id", u32::from(value.id));
        insert_opt!(result, "flags", value.flags);
        insert_opt!(result, "ingress-priority-map", value.ingress_priority_map);
        insert_opt!(result, "egress-priority-map", value.egress_priority_map);
        insert_opt!(result, "interface-name", value.interface_name);
        insert_opt!(
            result,
            "protocol",
            value.protocol.map(|protocol| protocol.to_string())
        );
        result
    }
}

define_typed_profile! {
    /// Typed editable representation of a saved VLAN connection profile.
    VlanSettings {
        /// VLAN settings.
        vlan: VlanSection = "vlan",
        /// Optional Ethernet settings.
        ethernet: Option<EthernetSection> = "802-3-ethernet",
    }
}
