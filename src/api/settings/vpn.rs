use std::collections::HashMap;
use std::fmt;

use zbus::zvariant::{OwnedValue, Value};

use crate::ConnectionError;
use crate::api::models::Redacted;
use crate::api::settings::profile::parse_string_map;

/// Typed NetworkManager `vpn` settings.
#[non_exhaustive]
#[derive(Clone)]
pub struct VpnSection {
    /// The NetworkManager `vpn.service-type` property.
    pub service_type: String,
    /// The NetworkManager `vpn.user-name` property.
    pub user_name: Option<String>,
    /// The NetworkManager `vpn.persistent` property.
    pub persistent: bool,
    /// The NetworkManager `vpn.timeout` property.
    pub timeout: u32,
    /// VPN plugin-specific string key/value options.
    pub data: HashMap<String, String>,
    /// VPN plugin-specific secret key/value options.
    pub secrets: HashMap<String, String>,
}

impl VpnSection {
    /// A section for the plugin `service_type`, such as
    /// `org.freedesktop.NetworkManager.openvpn`, with no options set.
    #[must_use]
    pub fn new(service_type: impl Into<String>) -> Self {
        Self {
            service_type: service_type.into(),
            user_name: None,
            persistent: false,
            timeout: 0,
            data: HashMap::new(),
            secrets: HashMap::new(),
        }
    }
}

impl fmt::Debug for VpnSection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VpnSection")
            .field("service_type", &self.service_type)
            .field("user_name", &self.user_name)
            .field("persistent", &self.persistent)
            .field("timeout", &self.timeout)
            .field("data", &self.data)
            .field("secrets", &Redacted)
            .finish()
    }
}

/// Common NetworkManager OpenVPN plugin options decoded from `vpn.data`.
///
/// The original string map remains available on [`VpnSection::data`] because
/// OpenVPN plugins add options across NetworkManager versions.
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpenVpnOptions {
    /// OpenVPN remote host or address.
    pub remote: Option<String>,
    /// How the connection authenticates: `tls`, `password`, `password-tls`
    /// or `static-key`.
    pub connection_type: Option<String>,
    /// Whether OpenVPN uses TCP instead of UDP.
    pub proto_tcp: Option<bool>,
    /// The OpenVPN `username` option.
    pub username: Option<String>,
    /// The OpenVPN `auth` option.
    pub auth: Option<String>,
    /// The OpenVPN `cipher` option.
    pub cipher: Option<String>,
    /// The OpenVPN `ca` option.
    pub ca: Option<String>,
    /// The OpenVPN `cert` option.
    pub cert: Option<String>,
    /// The OpenVPN `key` option.
    pub key: Option<String>,
    /// The OpenVPN `tunnel-mtu` option.
    pub tunnel_mtu: Option<u32>,
    /// The OpenVPN `compress` option.
    pub compress: Option<String>,
    /// The legacy OpenVPN `comp-lzo` option, which profiles use in place of
    /// `compress`.
    pub comp_lzo: Option<String>,
    /// Expected remote certificate role, `server` or `client`, if configured.
    pub remote_cert_tls: Option<String>,
}

impl OpenVpnOptions {
    /// Parse known OpenVPN options from a VPN `data` map.
    pub fn from_data(data: &HashMap<String, String>) -> Self {
        let bool_value = |key: &str| {
            data.get(key).and_then(|value| match value.as_str() {
                "yes" | "true" | "1" => Some(true),
                "no" | "false" | "0" => Some(false),
                _ => None,
            })
        };
        Self {
            remote: data.get("remote").cloned(),
            connection_type: data.get("connection-type").cloned(),
            proto_tcp: bool_value("proto-tcp"),
            username: data.get("username").cloned(),
            auth: data.get("auth").cloned(),
            cipher: data.get("cipher").cloned(),
            ca: data.get("ca").cloned(),
            cert: data.get("cert").cloned(),
            key: data.get("key").cloned(),
            tunnel_mtu: data.get("tunnel-mtu").and_then(|value| value.parse().ok()),
            compress: data.get("compress").cloned(),
            comp_lzo: data.get("comp-lzo").cloned(),
            remote_cert_tls: data.get("remote-cert-tls").cloned(),
        }
    }

    /// Apply these OpenVPN options to a VPN `data` map, preserving other keys.
    pub fn apply_to_data(&self, data: &mut HashMap<String, String>) {
        macro_rules! set {
            ($key:literal, $value:expr) => {
                if let Some(value) = $value {
                    data.insert($key.into(), value);
                }
            };
        }
        set!("remote", self.remote.clone());
        set!("connection-type", self.connection_type.clone());
        if let Some(value) = self.proto_tcp {
            data.insert("proto-tcp".into(), if value { "yes" } else { "no" }.into());
        }
        set!("username", self.username.clone());
        set!("auth", self.auth.clone());
        set!("cipher", self.cipher.clone());
        set!("ca", self.ca.clone());
        set!("cert", self.cert.clone());
        set!("key", self.key.clone());
        if let Some(value) = self.tunnel_mtu {
            data.insert("tunnel-mtu".into(), value.to_string());
        }
        set!("compress", self.compress.clone());
        set!("comp-lzo", self.comp_lzo.clone());
        set!("remote-cert-tls", self.remote_cert_tls.clone());
    }
}

impl TryFrom<&HashMap<String, OwnedValue>> for VpnSection {
    type Error = ConnectionError;

    fn try_from(value: &HashMap<String, OwnedValue>) -> Result<Self, Self::Error> {
        Ok(Self {
            service_type: extract_field!(value, "service-type", String)?,
            user_name: extract_optional_field!(value, "user-name", String)?,
            persistent: extract_field!(value, "persistent", bool).unwrap_or(false),
            timeout: extract_field!(value, "timeout", u32).unwrap_or(0),
            data: parse_string_map(value, "data")?,
            secrets: parse_string_map(value, "secrets")?,
        })
    }
}

impl From<VpnSection> for HashMap<&'static str, Value<'static>> {
    fn from(value: VpnSection) -> Self {
        let mut result = HashMap::new();
        insert_value!(result, "service-type", value.service_type);
        insert_opt!(result, "user-name", value.user_name);
        insert_value!(result, "persistent", value.persistent);
        insert_value!(result, "timeout", value.timeout);
        insert_value!(result, "data", value.data);
        if !value.secrets.is_empty() {
            insert_value!(result, "secrets", value.secrets);
        }
        result
    }
}

define_typed_profile! {
    /// Typed editable representation of a saved VPN connection profile.
    ///
    /// OpenVPN uses the standard VPN section with plugin-specific string data;
    /// [`openvpn_options`](Self::openvpn_options) decodes it.
    VpnSettings {
        /// VPN settings.
        vpn: VpnSection = "vpn",
    }
}

impl VpnSettings {
    /// Return typed OpenVPN options when this profile uses the OpenVPN plugin.
    pub fn openvpn_options(&self) -> Option<OpenVpnOptions> {
        self.vpn
            .service_type
            .contains("openvpn")
            .then(|| OpenVpnOptions::from_data(&self.vpn.data))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data<const N: usize>(entries: [(&str, &str); N]) -> HashMap<String, String> {
        entries
            .into_iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    #[test]
    fn new_is_what_a_section_with_only_a_service_type_parses_to() {
        let service_type = "org.freedesktop.NetworkManager.openvpn";
        let stored = HashMap::from([(
            "service-type".to_string(),
            OwnedValue::try_from(Value::from(service_type)).expect("owned service-type"),
        )]);
        let parsed = VpnSection::try_from(&stored).expect("section parses");
        assert_eq!(
            HashMap::<&str, Value<'_>>::from(VpnSection::new(service_type)),
            HashMap::<&str, Value<'_>>::from(parsed)
        );
    }

    #[test]
    fn openvpn_options_write_back_the_values_the_plugin_reads() {
        let stored = data([
            ("remote", "vpn.example.com:1194"),
            ("connection-type", "password-tls"),
            ("proto-tcp", "yes"),
            ("remote-cert-tls", "server"),
            ("comp-lzo", "adaptive"),
        ]);

        let options = OpenVpnOptions::from_data(&stored);
        assert_eq!(options.proto_tcp, Some(true));
        assert_eq!(options.remote_cert_tls.as_deref(), Some("server"));
        assert_eq!(options.comp_lzo.as_deref(), Some("adaptive"));
        assert_eq!(options.compress, None);

        let mut written = HashMap::new();
        options.apply_to_data(&mut written);
        assert_eq!(written, stored);
    }

    #[test]
    fn openvpn_udp_is_written_as_no() {
        let options = OpenVpnOptions {
            proto_tcp: Some(false),
            ..Default::default()
        };
        let mut written = HashMap::new();
        options.apply_to_data(&mut written);
        assert_eq!(written, data([("proto-tcp", "no")]));
    }
}
