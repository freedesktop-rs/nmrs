use std::borrow::Cow;
use std::collections::HashMap;

use zbus::zvariant::{OwnedValue, Value};

use crate::ConnectionError;

use super::super::common::BoolWithDefault;

/// Editable NetworkManager Wi-Fi settings.
#[non_exhaustive]
#[derive(Debug, Clone)]
pub struct WirelessSection {
    /// The NetworkManager `802-11-wireless.ssid` property. An SSID is raw
    /// bytes and not always valid UTF-8; [`ssid_lossy`](Self::ssid_lossy)
    /// gives a displayable form.
    pub ssid: Vec<u8>,
    /// The NetworkManager `802-11-wireless.mode` property. `None` is how a
    /// profile that never set it reads, and means infrastructure.
    pub mode: Option<WirelessMode>,
    /// The NetworkManager `802-11-wireless.band` property.
    pub band: Option<WirelessBand>,
    /// The NetworkManager `802-11-wireless.bssid` property, as six raw bytes.
    pub bssid: Option<Vec<u8>>,
    /// The NetworkManager `802-11-wireless.channel` property.
    pub channel: u32,
    /// The NetworkManager `802-11-wireless.cloned-mac-address` property, as
    /// six raw bytes. NetworkManager deprecated it on D-Bus for
    /// [`assigned_mac_address`](Self::assigned_mac_address) and sends both;
    /// a patch that sets the assigned address replaces this one.
    pub cloned_mac_address: Option<Vec<u8>>,
    /// The NetworkManager `802-11-wireless.assigned-mac-address` property: a
    /// MAC address in text form, or one of `preserve`, `permanent`, `random`
    /// and `stable`.
    pub assigned_mac_address: Option<String>,
    /// The NetworkManager `802-11-wireless.generate-mac-address-mask` property.
    pub generate_mac_address_mask: Option<String>,
    /// The NetworkManager `802-11-wireless.hidden` property.
    pub hidden: bool,
    /// The NetworkManager `802-11-wireless.mac-address` property, as six raw
    /// bytes.
    pub mac_address: Option<Vec<u8>>,
    /// The NetworkManager `802-11-wireless.mac-address-blacklist` property.
    /// NetworkManager renamed it to `mac-address-denylist`, but the daemon
    /// still returns the list under this key only, and ignores the new key
    /// in an update that does not carry this one as well.
    pub mac_address_blacklist: Vec<String>,
    /// The NetworkManager `802-11-wireless.mac-address-randomization` property.
    pub mac_address_randomization: MacAddressRandomization,
    /// The NetworkManager `802-11-wireless.mtu` property.
    pub mtu: u32,
    /// The NetworkManager `802-11-wireless.powersave` property.
    pub powersave: WirelessPowersave,
    /// The NetworkManager `802-11-wireless.tx-power` property.
    pub tx_power: u32,
    /// The NetworkManager `802-11-wireless.wake-on-wlan` property.
    pub wake_on_wlan: u32,
    /// The NetworkManager `802-11-wireless.ap-isolation` property.
    pub ap_isolation: BoolWithDefault,
}

impl WirelessSection {
    /// A section for the network `ssid`, with every other key at
    /// NetworkManager's default.
    #[must_use]
    pub fn new(ssid: impl Into<Vec<u8>>) -> Self {
        Self {
            ssid: ssid.into(),
            mode: None,
            band: None,
            bssid: None,
            channel: 0,
            cloned_mac_address: None,
            assigned_mac_address: None,
            generate_mac_address_mask: None,
            hidden: false,
            mac_address: None,
            mac_address_blacklist: Vec::new(),
            mac_address_randomization: MacAddressRandomization::Default,
            mtu: 0,
            powersave: WirelessPowersave::Default,
            tx_power: 0,
            wake_on_wlan: 1,
            ap_isolation: BoolWithDefault::Default,
        }
    }

    /// The SSID as text for display, with invalid UTF-8 replaced by `U+FFFD`.
    #[must_use]
    pub fn ssid_lossy(&self) -> Cow<'_, str> {
        String::from_utf8_lossy(&self.ssid)
    }
}

impl From<WirelessSection> for HashMap<&str, Value<'_>> {
    fn from(value: WirelessSection) -> Self {
        let mut wifi = HashMap::new();
        insert_value!(wifi, "ssid", value.ssid);
        insert_opt!(wifi, "mode", value.mode.map(|mode| mode.to_string()));
        insert_opt!(wifi, "band", value.band.map(|band| band.to_string()));
        insert_opt!(wifi, "bssid", value.bssid);
        insert_value!(wifi, "channel", value.channel);
        insert_opt!(wifi, "cloned-mac-address", value.cloned_mac_address);
        insert_opt!(wifi, "assigned-mac-address", value.assigned_mac_address);
        insert_opt!(
            wifi,
            "generate-mac-address-mask",
            value.generate_mac_address_mask
        );
        insert_value!(wifi, "hidden", value.hidden);
        insert_opt!(wifi, "mac-address", value.mac_address);
        if !value.mac_address_blacklist.is_empty() {
            insert_value!(wifi, "mac-address-blacklist", value.mac_address_blacklist);
        }
        insert_value!(
            wifi,
            "mac-address-randomization",
            u32::from(value.mac_address_randomization)
        );
        insert_value!(wifi, "mtu", value.mtu);
        insert_value!(wifi, "powersave", u32::from(value.powersave));
        insert_value!(wifi, "tx-power", value.tx_power);
        insert_value!(wifi, "wake-on-wlan", value.wake_on_wlan);
        insert_value!(wifi, "ap-isolation", i32::from(value.ap_isolation));
        wifi
    }
}

impl TryFrom<&HashMap<String, OwnedValue>> for WirelessSection {
    type Error = ConnectionError;
    fn try_from(value: &HashMap<String, OwnedValue>) -> Result<Self, Self::Error> {
        Ok(WirelessSection {
            ssid: extract_vec_field!(value, "ssid", u8)?,
            mode: extract_optional_field!(value, "mode", String)?.map(WirelessMode::from),
            band: extract_optional_field!(value, "band", String)?.map(WirelessBand::from),
            bssid: extract_optional_vec_field!(value, "bssid", u8)?,
            channel: extract_field!(value, "channel", u32).unwrap_or(0),
            cloned_mac_address: extract_optional_vec_field!(value, "cloned-mac-address", u8)?,
            assigned_mac_address: extract_optional_field!(value, "assigned-mac-address", String)?,
            generate_mac_address_mask: extract_optional_field!(
                value,
                "generate-mac-address-mask",
                String
            )?,
            hidden: extract_field!(value, "hidden", bool).unwrap_or(false),
            mac_address: extract_optional_vec_field!(value, "mac-address", u8)?,
            mac_address_blacklist: extract_vec_field_or_default!(
                value,
                "mac-address-blacklist",
                String
            )?,
            mac_address_randomization: MacAddressRandomization::from(
                extract_field!(value, "mac-address-randomization", u32).unwrap_or(0),
            ),
            mtu: extract_field!(value, "mtu", u32).unwrap_or(0),
            powersave: WirelessPowersave::from(
                extract_field!(value, "powersave", u32).unwrap_or(0),
            ),
            tx_power: extract_field!(value, "tx-power", u32).unwrap_or(0),
            wake_on_wlan: extract_field!(value, "wake-on-wlan", u32).unwrap_or(1),
            ap_isolation: BoolWithDefault::from(
                extract_field!(value, "ap-isolation", i32).unwrap_or(-1),
            ),
        })
    }
}

string_enum!(WirelessMode {
    Infrastructure => "infrastructure",
    Mesh => "mesh",
    Adhoc => "adhoc",
    Ap => "ap",
});

string_enum!(WirelessBand {
    Ghz24 => "bg",
    Ghz5 => "a",
    Ghz6 => "6GHz",
});

int_enum!(MacAddressRandomization : u32 {
    Default = 0,
    Never = 1,
    Always = 2,
} default Default);

int_enum!(WirelessPowersave : u32 {
    Default = 0,
    Ignore = 1,
    Disable = 2,
    Enable = 3,
} default Default);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_is_what_a_section_with_only_an_ssid_parses_to() {
        let stored = HashMap::from([(
            "ssid".to_string(),
            OwnedValue::try_from(Value::from(b"Home".to_vec())).expect("owned ssid"),
        )]);
        let parsed = WirelessSection::try_from(&stored).expect("section parses");
        assert_eq!(
            HashMap::<&str, Value<'_>>::from(WirelessSection::new(*b"Home")),
            HashMap::<&str, Value<'_>>::from(parsed)
        );
    }
}
