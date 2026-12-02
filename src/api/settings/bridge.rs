use std::collections::HashMap;

use zbus::zvariant::{Array, Dict, OwnedValue, Value};

use crate::ConnectionError;
use crate::api::settings::error::SettingsError;

/// VLAN membership attached to a bridge or bridge port.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeVlan {
    /// First VLAN identifier of the range (`vid-start`).
    pub vid_start: u16,
    /// Last VLAN identifier of the range (`vid-end`). A single VLAN has it
    /// equal to `vid_start`.
    pub vid_end: u16,
    /// Whether this is the port's PVID.
    pub pvid: bool,
    /// Whether frames for this VLAN leave the port untagged.
    pub untagged: bool,
}

impl BridgeVlan {
    /// The VLANs `vid_start` through `vid_end`, tagged and not the PVID.
    #[must_use]
    pub fn new(vid_start: u16, vid_end: u16) -> Self {
        Self {
            vid_start,
            vid_end,
            pvid: false,
            untagged: false,
        }
    }

    fn from_dict(dict: &Dict<'_, '_>) -> Result<Self, SettingsError> {
        Ok(Self {
            vid_start: dict
                .get::<_, u16>(&"vid-start")?
                .ok_or(SettingsError::MissingField("bridge vlan vid-start"))?,
            vid_end: dict
                .get::<_, u16>(&"vid-end")?
                .ok_or(SettingsError::MissingField("bridge vlan vid-end"))?,
            pvid: dict.get::<_, bool>(&"pvid")?.unwrap_or(false),
            untagged: dict.get::<_, bool>(&"untagged")?.unwrap_or(false),
        })
    }
}

impl From<BridgeVlan> for HashMap<&'static str, Value<'static>> {
    fn from(value: BridgeVlan) -> Self {
        HashMap::from([
            ("vid-start", Value::from(value.vid_start)),
            ("vid-end", Value::from(value.vid_end)),
            ("pvid", Value::from(value.pvid)),
            ("untagged", Value::from(value.untagged)),
        ])
    }
}

string_enum!(BridgeMulticastRouter {
    Auto => "auto",
    Disabled => "disabled",
    Enabled => "enabled",
});

string_enum!(BridgeVlanProtocol {
    Dot1Q => "802.1Q",
    Dot1Ad => "802.1ad",
});

/// Complete typed NetworkManager `bridge` settings.
///
/// NetworkManager leaves a key at its default out of the profile, so every
/// option is `None` until the profile sets it. Writing `None` back keeps it
/// that way.
#[non_exhaustive]
#[derive(Debug, Default, Clone)]
pub struct BridgeSection {
    /// The NetworkManager `bridge.ageing-time` property.
    pub ageing_time: Option<u32>,
    /// The NetworkManager `bridge.forward-delay` property.
    pub forward_delay: Option<u32>,
    /// The NetworkManager `bridge.group-address` property.
    pub group_address: Option<Vec<u8>>,
    /// The NetworkManager `bridge.group-forward-mask` property.
    pub group_forward_mask: Option<u16>,
    /// The NetworkManager `bridge.hello-time` property.
    pub hello_time: Option<u32>,
    /// The NetworkManager `bridge.mac-address` property.
    pub mac_address: Option<Vec<u8>>,
    /// The NetworkManager `bridge.max-age` property.
    pub max_age: Option<u32>,
    /// The NetworkManager `bridge.multicast-hash-max` property.
    pub multicast_hash_max: Option<u32>,
    /// The NetworkManager `bridge.multicast-last-member-count` property.
    pub multicast_last_member_count: Option<u32>,
    /// The NetworkManager `bridge.multicast-last-member-interval` property.
    pub multicast_last_member_interval: Option<u64>,
    /// The NetworkManager `bridge.multicast-membership-interval` property.
    pub multicast_membership_interval: Option<u64>,
    /// The NetworkManager `bridge.multicast-querier` property.
    pub multicast_querier: Option<bool>,
    /// The NetworkManager `bridge.multicast-querier-interval` property.
    pub multicast_querier_interval: Option<u64>,
    /// The NetworkManager `bridge.multicast-query-interval` property.
    pub multicast_query_interval: Option<u64>,
    /// The NetworkManager `bridge.multicast-query-response-interval` property.
    pub multicast_query_response_interval: Option<u64>,
    /// The NetworkManager `bridge.multicast-query-use-ifaddr` property.
    pub multicast_query_use_ifaddr: Option<bool>,
    /// The NetworkManager `bridge.multicast-router` property.
    pub multicast_router: Option<BridgeMulticastRouter>,
    /// The NetworkManager `bridge.multicast-snooping` property.
    pub multicast_snooping: Option<bool>,
    /// The NetworkManager `bridge.multicast-startup-query-count` property.
    pub multicast_startup_query_count: Option<u32>,
    /// The NetworkManager `bridge.multicast-startup-query-interval` property.
    pub multicast_startup_query_interval: Option<u64>,
    /// The NetworkManager `bridge.priority` property.
    pub priority: Option<u16>,
    /// The NetworkManager `bridge.stp` property.
    pub stp: Option<bool>,
    /// The NetworkManager `bridge.vlan-default-pvid` property.
    pub vlan_default_pvid: Option<u16>,
    /// The NetworkManager `bridge.vlan-filtering` property.
    pub vlan_filtering: Option<bool>,
    /// The NetworkManager `bridge.vlan-protocol` property.
    pub vlan_protocol: Option<BridgeVlanProtocol>,
    /// The NetworkManager `bridge.vlan-stats-enabled` property.
    pub vlan_stats_enabled: Option<bool>,
    /// The NetworkManager `bridge.vlans` property.
    pub vlans: Vec<BridgeVlan>,
}

/// Reads a key NetworkManager sends as `u32` although its range is 16 bits.
fn extract_u16(
    value: &HashMap<String, OwnedValue>,
    key: &'static str,
) -> Result<Option<u16>, SettingsError> {
    extract_optional_field!(value, key, u32)?
        .map(|wide| {
            u16::try_from(wide).map_err(|_| SettingsError::FromStrError(wide.to_string(), key))
        })
        .transpose()
}

impl TryFrom<&HashMap<String, OwnedValue>> for BridgeSection {
    type Error = ConnectionError;
    fn try_from(value: &HashMap<String, OwnedValue>) -> Result<Self, Self::Error> {
        let vlans = match value.get("vlans") {
            Some(value) => {
                let array = value
                    .downcast_ref::<Array<'_>>()
                    .map_err(|_| SettingsError::FailedDowncast(("vlans", "Array")))?;
                array
                    .iter()
                    .map(|value| {
                        BridgeVlan::from_dict(
                            &value
                                .downcast_ref::<Dict<'_, '_>>()
                                .map_err(|_| SettingsError::FailedDowncast(("vlans", "Dict")))?,
                        )
                    })
                    .collect::<Result<_, _>>()?
            }
            None => Vec::new(),
        };
        Ok(Self {
            ageing_time: extract_optional_field!(value, "ageing-time", u32)?,
            forward_delay: extract_optional_field!(value, "forward-delay", u32)?,
            group_address: extract_optional_vec_field!(value, "group-address", u8)?,
            group_forward_mask: extract_u16(value, "group-forward-mask")?,
            hello_time: extract_optional_field!(value, "hello-time", u32)?,
            mac_address: extract_optional_vec_field!(value, "mac-address", u8)?,
            max_age: extract_optional_field!(value, "max-age", u32)?,
            multicast_hash_max: extract_optional_field!(value, "multicast-hash-max", u32)?,
            multicast_last_member_count: extract_optional_field!(
                value,
                "multicast-last-member-count",
                u32
            )?,
            multicast_last_member_interval: extract_optional_field!(
                value,
                "multicast-last-member-interval",
                u64
            )?,
            multicast_membership_interval: extract_optional_field!(
                value,
                "multicast-membership-interval",
                u64
            )?,
            multicast_querier: extract_optional_field!(value, "multicast-querier", bool)?,
            multicast_querier_interval: extract_optional_field!(
                value,
                "multicast-querier-interval",
                u64
            )?,
            multicast_query_interval: extract_optional_field!(
                value,
                "multicast-query-interval",
                u64
            )?,
            multicast_query_response_interval: extract_optional_field!(
                value,
                "multicast-query-response-interval",
                u64
            )?,
            multicast_query_use_ifaddr: extract_optional_field!(
                value,
                "multicast-query-use-ifaddr",
                bool
            )?,
            multicast_router: extract_optional_field!(value, "multicast-router", String)?
                .map(BridgeMulticastRouter::from),
            multicast_snooping: extract_optional_field!(value, "multicast-snooping", bool)?,
            multicast_startup_query_count: extract_optional_field!(
                value,
                "multicast-startup-query-count",
                u32
            )?,
            multicast_startup_query_interval: extract_optional_field!(
                value,
                "multicast-startup-query-interval",
                u64
            )?,
            priority: extract_u16(value, "priority")?,
            stp: extract_optional_field!(value, "stp", bool)?,
            vlan_default_pvid: extract_u16(value, "vlan-default-pvid")?,
            vlan_filtering: extract_optional_field!(value, "vlan-filtering", bool)?,
            vlan_protocol: extract_optional_field!(value, "vlan-protocol", String)?
                .map(BridgeVlanProtocol::from),
            vlan_stats_enabled: extract_optional_field!(value, "vlan-stats-enabled", bool)?,
            vlans,
        })
    }
}

impl From<BridgeSection> for HashMap<&'static str, Value<'static>> {
    fn from(v: BridgeSection) -> Self {
        let mut m = HashMap::new();
        insert_opt!(m, "ageing-time", v.ageing_time);
        insert_opt!(m, "forward-delay", v.forward_delay);
        insert_opt!(m, "group-address", v.group_address);
        insert_opt!(m, "group-forward-mask", v.group_forward_mask.map(u32::from));
        insert_opt!(m, "hello-time", v.hello_time);
        insert_opt!(m, "mac-address", v.mac_address);
        insert_opt!(m, "max-age", v.max_age);
        insert_opt!(m, "multicast-hash-max", v.multicast_hash_max);
        insert_opt!(
            m,
            "multicast-last-member-count",
            v.multicast_last_member_count
        );
        insert_opt!(
            m,
            "multicast-last-member-interval",
            v.multicast_last_member_interval
        );
        insert_opt!(
            m,
            "multicast-membership-interval",
            v.multicast_membership_interval
        );
        insert_opt!(m, "multicast-querier", v.multicast_querier);
        insert_opt!(
            m,
            "multicast-querier-interval",
            v.multicast_querier_interval
        );
        insert_opt!(m, "multicast-query-interval", v.multicast_query_interval);
        insert_opt!(
            m,
            "multicast-query-response-interval",
            v.multicast_query_response_interval
        );
        insert_opt!(
            m,
            "multicast-query-use-ifaddr",
            v.multicast_query_use_ifaddr
        );
        insert_opt!(
            m,
            "multicast-router",
            v.multicast_router.map(|x| x.to_string())
        );
        insert_opt!(m, "multicast-snooping", v.multicast_snooping);
        insert_opt!(
            m,
            "multicast-startup-query-count",
            v.multicast_startup_query_count
        );
        insert_opt!(
            m,
            "multicast-startup-query-interval",
            v.multicast_startup_query_interval
        );
        insert_opt!(m, "priority", v.priority.map(u32::from));
        insert_opt!(m, "stp", v.stp);
        insert_opt!(m, "vlan-default-pvid", v.vlan_default_pvid.map(u32::from));
        insert_opt!(m, "vlan-filtering", v.vlan_filtering);
        insert_opt!(m, "vlan-protocol", v.vlan_protocol.map(|x| x.to_string()));
        insert_opt!(m, "vlan-stats-enabled", v.vlan_stats_enabled);
        let vlans: Vec<HashMap<&str, Value<'_>>> = v.vlans.into_iter().map(Into::into).collect();
        insert_value!(m, "vlans", vlans);
        m
    }
}

define_typed_profile! {
    /// Editable typed settings for the NetworkManager `bridge` profile.
    BridgeSettings {
        /// The `bridge` section.
        bridge: BridgeSection = "bridge",
    }
}
