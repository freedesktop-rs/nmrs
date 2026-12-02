use std::collections::HashMap;
use std::fmt;

use zbus::zvariant::{OwnedValue, Value};

use crate::ConnectionError;
use crate::api::models::redact_option;

string_enum!(WirelessAuthAlg {
    Open => "open",
    Shared => "shared",
    Leap => "leap",
});

string_enum!(GroupCipher {
    Wep40 => "wep40",
    Wep104 => "wep104",
    Tkip => "tkip",
    Ccmp => "ccmp",
});

string_enum!(PairwiseCipher {
    Tkip => "tkip",
    Ccmp => "ccmp",
});

string_enum!(WirelessProtocol {
    Wpa => "wpa",
    Rsn => "rsn",
});

int_enum!(FilsMode: i32 {
    Default = 0,
    Disable = 1,
    Optional = 2,
    Required = 3
} default Default);

int_enum!(PmfMode: i32 {
    Default = 0,
    Disable = 1,
    Optional = 2,
    Required = 3
} default Default);

int_enum!(WepKeyType: u32 {
    NotSpecified = 0,
    Key = 1,
    Passphrase = 2
} default NotSpecified);

/// Editable Wi-Fi security settings.
#[non_exhaustive]
#[derive(Clone)]
pub struct WirelessSecuritySection {
    /// The NetworkManager `802-11-wireless-security.key-mgmt` property.
    pub key_mgmt: WirelessSecurityKeyMgmt,
    /// The NetworkManager `802-11-wireless-security.psk` property.
    pub psk: Option<String>,
    /// The NetworkManager `802-11-wireless-security.auth-alg` property.
    pub auth_alg: Option<WirelessAuthAlg>,
    /// The NetworkManager `802-11-wireless-security.fils` property.
    pub fils: FilsMode,
    /// The NetworkManager `802-11-wireless-security.group` property.
    pub group: Vec<GroupCipher>,
    /// The NetworkManager `802-11-wireless-security.leap-password` property.
    pub leap_password: Option<String>,
    /// The NetworkManager `802-11-wireless-security.leap-password-flags` property.
    pub leap_password_flags: u32,
    /// The NetworkManager `802-11-wireless-security.leap-username` property.
    pub leap_username: Option<String>,
    /// The NetworkManager `802-11-wireless-security.pairwise` property.
    pub pairwise: Vec<PairwiseCipher>,
    /// The NetworkManager `802-11-wireless-security.pmf` property.
    pub pmf: PmfMode,
    /// The NetworkManager `802-11-wireless-security.proto` property.
    pub proto: Vec<WirelessProtocol>,
    /// The NetworkManager `802-11-wireless-security.psk-flags` property.
    pub psk_flags: u32,
    /// The NetworkManager `802-11-wireless-security.wep-key-type` property.
    pub wep_key_type: WepKeyType,
    /// The NetworkManager `802-11-wireless-security.wep-key0` property.
    pub wep_key0: Option<String>,
    /// The NetworkManager `802-11-wireless-security.wep-key1` property.
    pub wep_key1: Option<String>,
    /// The NetworkManager `802-11-wireless-security.wep-key2` property.
    pub wep_key2: Option<String>,
    /// The NetworkManager `802-11-wireless-security.wep-key3` property.
    pub wep_key3: Option<String>,
    /// The NetworkManager `802-11-wireless-security.wep-key-flags` property.
    pub wep_key_flags: u32,
    /// The NetworkManager `802-11-wireless-security.wep-tx-keyidx` property.
    pub wep_tx_keyidx: u32,
    /// The NetworkManager `802-11-wireless-security.wps-method` property, a
    /// set of flags: `0x1` disabled, `0x2` any method, `0x4` push button,
    /// `0x8` PIN. `0` leaves the choice to NetworkManager.
    pub wps_method: u32,
}

impl WirelessSecuritySection {
    /// A section using `key_mgmt`, with every other key at NetworkManager's
    /// default.
    #[must_use]
    pub fn new(key_mgmt: WirelessSecurityKeyMgmt) -> Self {
        Self {
            key_mgmt,
            psk: None,
            auth_alg: None,
            fils: FilsMode::Default,
            group: Vec::new(),
            leap_password: None,
            leap_password_flags: 0,
            leap_username: None,
            pairwise: Vec::new(),
            pmf: PmfMode::Default,
            proto: Vec::new(),
            psk_flags: 0,
            wep_key_type: WepKeyType::NotSpecified,
            wep_key0: None,
            wep_key1: None,
            wep_key2: None,
            wep_key3: None,
            wep_key_flags: 0,
            wep_tx_keyidx: 0,
            wps_method: 0,
        }
    }
}

impl fmt::Debug for WirelessSecuritySection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WirelessSecuritySection")
            .field("key_mgmt", &self.key_mgmt)
            .field("psk", &redact_option(&self.psk))
            .field("auth_alg", &self.auth_alg)
            .field("fils", &self.fils)
            .field("group", &self.group)
            .field("leap_password", &redact_option(&self.leap_password))
            .field("leap_password_flags", &self.leap_password_flags)
            .field("leap_username", &self.leap_username)
            .field("pairwise", &self.pairwise)
            .field("pmf", &self.pmf)
            .field("proto", &self.proto)
            .field("psk_flags", &self.psk_flags)
            .field("wep_key_type", &self.wep_key_type)
            .field("wep_key0", &redact_option(&self.wep_key0))
            .field("wep_key1", &redact_option(&self.wep_key1))
            .field("wep_key2", &redact_option(&self.wep_key2))
            .field("wep_key3", &redact_option(&self.wep_key3))
            .field("wep_key_flags", &self.wep_key_flags)
            .field("wep_tx_keyidx", &self.wep_tx_keyidx)
            .field("wps_method", &self.wps_method)
            .finish()
    }
}

impl From<WirelessSecuritySection> for HashMap<&str, Value<'_>> {
    fn from(value: WirelessSecuritySection) -> Self {
        let mut wifi_security = HashMap::new();
        insert_value!(wifi_security, "key-mgmt", value.key_mgmt.to_string());
        insert_opt!(wifi_security, "psk", value.psk);
        insert_opt!(
            wifi_security,
            "auth-alg",
            value.auth_alg.map(|v| v.to_string())
        );
        insert_value!(wifi_security, "fils", i32::from(value.fils));
        if !value.group.is_empty() {
            insert_value!(
                wifi_security,
                "group",
                value
                    .group
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
            );
        }
        insert_opt!(wifi_security, "leap-password", value.leap_password);
        insert_value!(
            wifi_security,
            "leap-password-flags",
            value.leap_password_flags
        );
        insert_opt!(wifi_security, "leap-username", value.leap_username);
        if !value.pairwise.is_empty() {
            insert_value!(
                wifi_security,
                "pairwise",
                value
                    .pairwise
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
            );
        }
        insert_value!(wifi_security, "pmf", i32::from(value.pmf));
        if !value.proto.is_empty() {
            insert_value!(
                wifi_security,
                "proto",
                value
                    .proto
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
            );
        }
        insert_value!(wifi_security, "psk-flags", value.psk_flags);
        insert_value!(wifi_security, "wep-key-type", u32::from(value.wep_key_type));
        insert_opt!(wifi_security, "wep-key0", value.wep_key0);
        insert_opt!(wifi_security, "wep-key1", value.wep_key1);
        insert_opt!(wifi_security, "wep-key2", value.wep_key2);
        insert_opt!(wifi_security, "wep-key3", value.wep_key3);
        insert_value!(wifi_security, "wep-key-flags", value.wep_key_flags);
        insert_value!(wifi_security, "wep-tx-keyidx", value.wep_tx_keyidx);
        insert_value!(wifi_security, "wps-method", value.wps_method);
        wifi_security
    }
}

impl TryFrom<&HashMap<String, OwnedValue>> for WirelessSecuritySection {
    type Error = ConnectionError;
    fn try_from(value: &HashMap<String, OwnedValue>) -> Result<Self, Self::Error> {
        Ok(WirelessSecuritySection {
            key_mgmt: WirelessSecurityKeyMgmt::from(extract_field!(value, "key-mgmt", String)?),
            psk: extract_optional_field!(value, "psk", String)?,
            auth_alg: extract_optional_field!(value, "auth-alg", String)?
                .map(WirelessAuthAlg::from),
            fils: FilsMode::from(extract_field!(value, "fils", i32).unwrap_or(0)),
            group: extract_vec_field_or_default!(value, "group", String)?
                .into_iter()
                .map(GroupCipher::from)
                .collect(),
            leap_password: extract_optional_field!(value, "leap-password", String)?,
            leap_password_flags: extract_field!(value, "leap-password-flags", u32).unwrap_or(0),
            leap_username: extract_optional_field!(value, "leap-username", String)?,
            pairwise: extract_vec_field_or_default!(value, "pairwise", String)?
                .into_iter()
                .map(PairwiseCipher::from)
                .collect(),
            pmf: PmfMode::from(extract_field!(value, "pmf", i32).unwrap_or(0)),
            proto: extract_vec_field_or_default!(value, "proto", String)?
                .into_iter()
                .map(WirelessProtocol::from)
                .collect(),
            psk_flags: extract_field!(value, "psk-flags", u32).unwrap_or(0),
            wep_key_type: WepKeyType::from(extract_field!(value, "wep-key-type", u32).unwrap_or(0)),
            wep_key0: extract_optional_field!(value, "wep-key0", String)?,
            wep_key1: extract_optional_field!(value, "wep-key1", String)?,
            wep_key2: extract_optional_field!(value, "wep-key2", String)?,
            wep_key3: extract_optional_field!(value, "wep-key3", String)?,
            wep_key_flags: extract_field!(value, "wep-key-flags", u32).unwrap_or(0),
            wep_tx_keyidx: extract_field!(value, "wep-tx-keyidx", u32).unwrap_or(0),
            wps_method: extract_field!(value, "wps-method", u32).unwrap_or(0),
        })
    }
}

string_enum!(WirelessSecurityKeyMgmt {
    None => "none",
    Ieee8021x => "ieee8021x",
    Owe => "owe",
    Sae => "sae",
    WpaPsk => "wpa-psk",
    WpaEap => "wpa-eap",
    WpaEapSuiteB192 => "wpa-eap-suite-b-192",
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_is_what_a_section_with_only_key_mgmt_parses_to() {
        let stored = HashMap::from([(
            "key-mgmt".to_string(),
            OwnedValue::try_from(Value::from("sae")).expect("owned key-mgmt"),
        )]);
        let parsed = WirelessSecuritySection::try_from(&stored).expect("section parses");
        assert_eq!(
            HashMap::<&str, Value<'_>>::from(WirelessSecuritySection::new(
                WirelessSecurityKeyMgmt::Sae
            )),
            HashMap::<&str, Value<'_>>::from(parsed)
        );
    }
}
