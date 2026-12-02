use std::collections::HashMap;
use std::fmt;

use zbus::zvariant::{Array, Dict, OwnedValue, Value};

use crate::ConnectionError;
use crate::api::models::redact_option;
use crate::api::settings::error::SettingsError;

use super::common::BoolWithDefault;

/// One peer in a NetworkManager WireGuard profile.
#[non_exhaustive]
#[derive(Clone, PartialEq, Eq)]
pub struct WireGuardPeer {
    /// The `public-key` value in a `wireguard.peers` entry.
    pub public_key: String,
    /// The `endpoint` value in a `wireguard.peers` entry.
    pub endpoint: Option<String>,
    /// The `allowed-ips` value in a `wireguard.peers` entry.
    pub allowed_ips: Vec<String>,
    /// The `persistent-keepalive` value in a `wireguard.peers` entry.
    pub persistent_keepalive: Option<u32>,
    /// The `preshared-key` value in a `wireguard.peers` entry.
    pub preshared_key: Option<String>,
    /// The `preshared-key-flags` value in a `wireguard.peers` entry.
    /// NetworkManager leaves it out for a peer without a preshared key, and
    /// drops the key of a peer that is written back without its flags.
    pub preshared_key_flags: Option<u32>,
}

impl fmt::Debug for WireGuardPeer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WireGuardPeer")
            .field("public_key", &self.public_key)
            .field("endpoint", &self.endpoint)
            .field("allowed_ips", &self.allowed_ips)
            .field("persistent_keepalive", &self.persistent_keepalive)
            .field("preshared_key", &redact_option(&self.preshared_key))
            .field("preshared_key_flags", &self.preshared_key_flags)
            .finish()
    }
}

impl WireGuardPeer {
    /// A peer known by `public_key`, with no endpoint, allowed addresses or
    /// preshared key yet.
    #[must_use]
    pub fn new(public_key: impl Into<String>) -> Self {
        Self {
            public_key: public_key.into(),
            endpoint: None,
            allowed_ips: Vec::new(),
            persistent_keepalive: None,
            preshared_key: None,
            preshared_key_flags: None,
        }
    }

    fn from_dict(dict: &Dict<'_, '_>) -> Result<Self, SettingsError> {
        let public_key = dict
            .get::<_, String>(&"public-key")?
            .ok_or(SettingsError::MissingField("wireguard peer public-key"))?;
        let allowed_ips = match dict.get::<_, Array<'_>>(&"allowed-ips")? {
            Some(array) => array
                .iter()
                .map(|value| {
                    value
                        .downcast_ref::<String>()
                        .map_err(|_| SettingsError::FailedDowncast(("allowed-ips", "String")))
                })
                .collect::<Result<Vec<_>, _>>()?,
            None => Vec::new(),
        };
        Ok(Self {
            public_key,
            endpoint: dict.get::<_, String>(&"endpoint")?,
            allowed_ips,
            persistent_keepalive: dict.get::<_, u32>(&"persistent-keepalive")?,
            preshared_key: dict.get::<_, String>(&"preshared-key")?,
            preshared_key_flags: dict.get::<_, u32>(&"preshared-key-flags")?,
        })
    }
}

impl From<WireGuardPeer> for HashMap<&'static str, Value<'static>> {
    fn from(peer: WireGuardPeer) -> Self {
        let mut result = HashMap::new();
        insert_value!(result, "public-key", peer.public_key);
        insert_value!(result, "allowed-ips", peer.allowed_ips);
        insert_opt!(result, "endpoint", peer.endpoint);
        insert_opt!(result, "persistent-keepalive", peer.persistent_keepalive);
        insert_opt!(result, "preshared-key", peer.preshared_key);
        insert_opt!(result, "preshared-key-flags", peer.preshared_key_flags);
        result
    }
}

/// Typed NetworkManager `wireguard` settings.
#[non_exhaustive]
#[derive(Clone)]
pub struct WireGuardSection {
    /// The NetworkManager `wireguard.listen-port` property.
    pub listen_port: u32,
    /// The NetworkManager `wireguard.mtu` property.
    pub mtu: u32,
    /// The NetworkManager `wireguard.fwmark` property.
    pub fwmark: u32,
    /// The NetworkManager `wireguard.peer-routes` property.
    pub peer_routes: bool,
    /// The NetworkManager `wireguard.ip4-auto-default-route` property.
    pub ip4_auto_default_route: BoolWithDefault,
    /// The NetworkManager `wireguard.ip6-auto-default-route` property.
    pub ip6_auto_default_route: BoolWithDefault,
    /// The NetworkManager `wireguard.private-key` property.
    pub private_key: Option<String>,
    /// The NetworkManager `wireguard.private-key-flags` property.
    pub private_key_flags: u32,
    /// The NetworkManager `wireguard.peers` property.
    pub peers: Vec<WireGuardPeer>,
}

impl Default for WireGuardSection {
    /// Every key at NetworkManager's default. `peer-routes` is the one that
    /// defaults to `true`.
    fn default() -> Self {
        Self {
            listen_port: 0,
            mtu: 0,
            fwmark: 0,
            peer_routes: true,
            ip4_auto_default_route: BoolWithDefault::Default,
            ip6_auto_default_route: BoolWithDefault::Default,
            private_key: None,
            private_key_flags: 0,
            peers: Vec::new(),
        }
    }
}

impl fmt::Debug for WireGuardSection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WireGuardSection")
            .field("listen_port", &self.listen_port)
            .field("mtu", &self.mtu)
            .field("fwmark", &self.fwmark)
            .field("peer_routes", &self.peer_routes)
            .field("ip4_auto_default_route", &self.ip4_auto_default_route)
            .field("ip6_auto_default_route", &self.ip6_auto_default_route)
            .field("private_key", &redact_option(&self.private_key))
            .field("private_key_flags", &self.private_key_flags)
            .field("peers", &self.peers)
            .finish()
    }
}

impl TryFrom<&HashMap<String, OwnedValue>> for WireGuardSection {
    type Error = ConnectionError;

    fn try_from(value: &HashMap<String, OwnedValue>) -> Result<Self, Self::Error> {
        let peers = match value.get("peers") {
            Some(value) => {
                let array = value
                    .downcast_ref::<Array<'_>>()
                    .map_err(|_| SettingsError::FailedDowncast(("peers", "Array")))?;
                array
                    .iter()
                    .map(|value| {
                        let dict = value
                            .downcast_ref::<Dict<'_, '_>>()
                            .map_err(|_| SettingsError::FailedDowncast(("peers", "Dict")))?;
                        WireGuardPeer::from_dict(&dict)
                    })
                    .collect::<Result<Vec<_>, _>>()?
            }
            None => Vec::new(),
        };
        Ok(Self {
            listen_port: extract_field!(value, "listen-port", u32).unwrap_or(0),
            mtu: extract_field!(value, "mtu", u32).unwrap_or(0),
            fwmark: extract_field!(value, "fwmark", u32).unwrap_or(0),
            peer_routes: extract_field!(value, "peer-routes", bool).unwrap_or(true),
            ip4_auto_default_route: BoolWithDefault::from(
                extract_field!(value, "ip4-auto-default-route", i32).unwrap_or(-1),
            ),
            ip6_auto_default_route: BoolWithDefault::from(
                extract_field!(value, "ip6-auto-default-route", i32).unwrap_or(-1),
            ),
            private_key: extract_optional_field!(value, "private-key", String)?,
            private_key_flags: extract_field!(value, "private-key-flags", u32).unwrap_or(0),
            peers,
        })
    }
}

impl From<WireGuardSection> for HashMap<&'static str, Value<'static>> {
    fn from(section: WireGuardSection) -> Self {
        let mut result = HashMap::new();
        insert_value!(result, "listen-port", section.listen_port);
        insert_value!(result, "mtu", section.mtu);
        insert_value!(result, "fwmark", section.fwmark);
        insert_value!(result, "peer-routes", section.peer_routes);
        insert_value!(
            result,
            "ip4-auto-default-route",
            i32::from(section.ip4_auto_default_route)
        );
        insert_value!(
            result,
            "ip6-auto-default-route",
            i32::from(section.ip6_auto_default_route)
        );
        insert_opt!(result, "private-key", section.private_key);
        insert_value!(result, "private-key-flags", section.private_key_flags);
        let peers: Vec<HashMap<&str, Value<'_>>> =
            section.peers.into_iter().map(Into::into).collect();
        insert_value!(result, "peers", peers);
        result
    }
}

define_typed_profile! {
    /// Typed editable representation of a saved WireGuard connection profile.
    WireGuardSettings {
        /// WireGuard settings.
        wireguard: WireGuardSection = "wireguard",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_what_an_empty_section_parses_to() {
        let parsed = WireGuardSection::try_from(&HashMap::new()).expect("empty section parses");
        assert_eq!(
            HashMap::<&str, Value<'_>>::from(WireGuardSection::default()),
            HashMap::<&str, Value<'_>>::from(parsed)
        );
    }

    #[test]
    fn a_new_peer_is_what_a_peer_with_only_a_public_key_parses_to() {
        let key = "xTIBA5rboUvnH4htodjb6e697QjLERt1NAB4mZqp8Dg=";
        let stored = Value::from(HashMap::from([("public-key", Value::from(key))]));
        let Value::Dict(dict) = stored else {
            panic!("a map converts to a dict");
        };
        assert_eq!(
            WireGuardPeer::from_dict(&dict).expect("peer parses"),
            WireGuardPeer::new(key)
        );
    }
}
