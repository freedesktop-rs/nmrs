use std::collections::HashMap;
use std::fmt;

use zbus::zvariant::{Dict, OwnedValue, Value};

use super::common::{ConnectionSection, IpV4Section, IpV6Section, ProxySection};
use crate::api::models::property::unbox_value;
use crate::api::models::{RawSettings, SettingsPatch};
use crate::api::settings::error::SettingsError;

/// The keys this crate models that NetworkManager treats as secrets, by
/// setting. `peers` carries each WireGuard peer's preshared key.
pub(crate) const SECRET_KEYS: &[(&str, &[&str])] = &[
    (
        "802-11-wireless-security",
        &[
            "leap-password",
            "psk",
            "wep-key0",
            "wep-key1",
            "wep-key2",
            "wep-key3",
        ],
    ),
    (
        "802-1x",
        &[
            "ca-cert-password",
            "client-cert-password",
            "password",
            "password-raw",
            "phase2-ca-cert-password",
            "phase2-client-cert-password",
            "phase2-private-key-password",
            "pin",
            "private-key-password",
        ],
    ),
    ("cdma", &["password"]),
    ("gsm", &["initial-eps-bearer-password", "password", "pin"]),
    ("vpn", &["secrets"]),
    ("wireguard", &["peers", "private-key"]),
];

fn is_secret(section: &str, key: &str) -> bool {
    SECRET_KEYS
        .iter()
        .any(|(name, keys)| *name == section && keys.contains(&key))
}

/// What a profile serialized to when it was loaded.
///
/// A patch is the difference to this, so saving writes the keys whose typed
/// value changed and nothing else. Keys this crate does not model never
/// appear on either side and are left alone.
#[derive(Clone, Default)]
pub(crate) struct Loaded(RawSettings);

impl Loaded {
    pub(crate) fn new(settings: RawSettings) -> Self {
        Self(settings)
    }

    /// Builds the patch that turns the loaded profile into `current`: keys
    /// that are new or changed go in `raw_overlay`, keys and sections that
    /// are gone go in `remove`.
    ///
    /// An `Update` carrying any secret replaces all of the profile's secrets,
    /// so when one changes or is cleared the others go in `raw_overlay` too.
    /// Clearing all of them sends none, and NetworkManager keeps them.
    pub(crate) fn diff(&self, current: RawSettings) -> SettingsPatch {
        let mut remove = Vec::new();
        for (section, keys) in &self.0 {
            match current.get(section) {
                Some(now) => remove.extend(
                    keys.keys()
                        .filter(|key| !now.contains_key(*key))
                        .map(|key| (section.clone(), key.clone())),
                ),
                None => remove.push((section.clone(), String::new())),
            }
        }
        remove.sort();

        let secret_changed = SECRET_KEYS.iter().any(|(section, keys)| {
            keys.iter().any(|key| {
                let loaded = self.0.get(*section).and_then(|loaded| loaded.get(*key));
                loaded != current.get(*section).and_then(|now| now.get(*key))
            })
        });

        let mut overlay = RawSettings::new();
        for (section, keys) in current {
            let before = self.0.get(&section);
            let changed: HashMap<String, OwnedValue> = keys
                .into_iter()
                .filter(|(key, value)| {
                    (secret_changed && is_secret(&section, key))
                        || before.and_then(|keys| keys.get(key)) != Some(value)
                })
                .collect();
            if !changed.is_empty() {
                overlay.insert(section, changed);
            }
        }

        SettingsPatch {
            raw_overlay: (!overlay.is_empty()).then_some(overlay),
            remove,
            ..Default::default()
        }
    }
}

impl fmt::Debug for Loaded {
    /// The map repeats every key of the profile, so it is left out of logs.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("..")
    }
}

/// The sections every profile type shares.
pub(crate) struct CommonProfileParts {
    pub connection: ConnectionSection,
    pub proxy: Option<ProxySection>,
    pub ipv4: Option<IpV4Section>,
    pub ipv6: Option<IpV6Section>,
}

pub(crate) fn parse_common_profile(
    value: &HashMap<String, HashMap<String, OwnedValue>>,
) -> crate::Result<CommonProfileParts> {
    Ok(CommonProfileParts {
        connection: ConnectionSection::try_from(
            value
                .get("connection")
                .ok_or(SettingsError::MissingField("connection"))?,
        )?,
        proxy: value.get("proxy").map(ProxySection::try_from).transpose()?,
        ipv4: value.get("ipv4").map(IpV4Section::try_from).transpose()?,
        ipv6: value.get("ipv6").map(IpV6Section::try_from).transpose()?,
    })
}

/// Fails when a profile is not of the connection type a settings type loads.
pub(crate) fn expect_connection_type(
    connection: &ConnectionSection,
    expected: &'static str,
) -> Result<(), SettingsError> {
    let found = connection.connection_type.to_string();
    if found == expected {
        Ok(())
    } else {
        Err(SettingsError::WrongConnectionType { expected, found })
    }
}

pub(crate) fn serialize_common_profile(
    connection: &ConnectionSection,
    proxy: Option<&ProxySection>,
    ipv4: Option<&IpV4Section>,
    ipv6: Option<&IpV6Section>,
    output: &mut HashMap<String, HashMap<String, OwnedValue>>,
) -> crate::Result<()> {
    output.insert("connection".into(), section_to_owned(connection.clone())?);
    if let Some(ipv4) = ipv4 {
        ipv4.validate()?;
        output.insert("ipv4".into(), section_to_owned(ipv4.clone())?);
    }
    if let Some(ipv6) = ipv6 {
        ipv6.validate()?;
        output.insert("ipv6".into(), section_to_owned(ipv6.clone())?);
    }
    if let Some(proxy) = proxy {
        output.insert("proxy".into(), section_to_owned(proxy.clone())?);
    }
    Ok(())
}

/// Converts a section to owned values, leaving out empty strings.
///
/// NetworkManager rejects most string keys set to `""` with "cannot be
/// empty", so `Some(String::new())` is written the same way as `None`.
pub(crate) fn section_to_owned<T>(section: T) -> Result<HashMap<String, OwnedValue>, SettingsError>
where
    T: Into<HashMap<&'static str, Value<'static>>>,
{
    section
        .into()
        .into_iter()
        .filter(|(_, value)| !matches!(value, Value::Str(text) if text.is_empty()))
        .map(|(key, value)| Ok((key.to_string(), value.try_into_owned()?)))
        .collect()
}

/// Reads the `a{ss}` value at `key`, or an empty map when the key is absent.
pub(crate) fn parse_string_map(
    value: &HashMap<String, OwnedValue>,
    key: &'static str,
) -> Result<HashMap<String, String>, SettingsError> {
    let Some(raw) = value.get(key) else {
        return Ok(HashMap::new());
    };
    let dict = raw
        .downcast_ref::<Dict<'_, '_>>()
        .map_err(|_| SettingsError::FailedDowncast((key, "Dict")))?;
    let mut result = HashMap::new();
    for (raw_key, raw_value) in dict.iter() {
        let map_key = match raw_key {
            Value::Str(value) => value.to_string(),
            _ => return Err(SettingsError::FailedDowncast((key, "string key"))),
        };
        let map_value = match raw_value {
            Value::Str(value) => value.to_string(),
            _ => return Err(SettingsError::FailedDowncast((key, "string value"))),
        };
        result.insert(map_key, map_value);
    }
    Ok(result)
}

/// Collects the entries of an `a{sv}` dict whose key is not in `modeled`.
///
/// NetworkManager attaches attributes this crate has no field for, such as a
/// route's `table`. Arrays of dicts are written back whole, so each entry
/// keeps its own and [`with_attributes`] re-emits them.
pub(crate) fn unmodeled_attributes(
    dict: &Dict<'_, '_>,
    modeled: &[&str],
) -> Result<HashMap<String, OwnedValue>, SettingsError> {
    let mut attributes = HashMap::new();
    for (key, value) in dict.iter() {
        if let Value::Str(key) = key
            && !modeled.contains(&key.as_str())
        {
            attributes.insert(key.to_string(), unbox_value(value).try_to_owned()?);
        }
    }
    Ok(attributes)
}

/// Completes an `a{sv}` entry with the attributes [`unmodeled_attributes`]
/// kept. A modeled key wins over an attribute of the same name.
pub(crate) fn with_attributes(
    modeled: HashMap<&'static str, Value<'static>>,
    attributes: &HashMap<String, OwnedValue>,
) -> HashMap<String, Value<'static>> {
    let mut entry: HashMap<String, Value<'static>> = attributes
        .iter()
        .map(|(key, value)| (key.clone(), Value::from(value.clone())))
        .collect();
    entry.extend(
        modeled
            .into_iter()
            .map(|(key, value)| (key.to_string(), value)),
    );
    entry
}

/// Defines the profile type for one connection type: the shared `connection`,
/// `proxy`, `ipv4` and `ipv6` sections, the section the type is named after,
/// and any optional sections that can accompany it.
///
/// NetworkManager names a profile's `connection.type` after that section, so
/// its name is also the type the profile has to have.
macro_rules! define_typed_profile {
    (
        $(#[$meta:meta])*
        $name:ident {
            $(#[$field_meta:meta])*
            $field:ident: $section_type:ty = $section_name:literal
            $(,
                $(#[$extra_meta:meta])*
                $extra:ident: Option<$extra_type:ty> = $extra_name:literal
            )*
            $(,)?
        }
    ) => {
        $(#[$meta])*
        #[non_exhaustive]
        #[derive(Debug, Clone)]
        pub struct $name {
            /// Shared connection metadata.
            pub connection: $crate::api::settings::common::ConnectionSection,
            $(#[$field_meta])*
            pub $field: $section_type,
            $(
                $(#[$extra_meta])*
                pub $extra: Option<$extra_type>,
            )*
            /// Optional proxy settings.
            pub proxy: Option<$crate::api::settings::common::ProxySection>,
            /// IPv4 settings. `None` on profiles NetworkManager gives no IP
            /// configuration, such as bond and bridge ports.
            pub ipv4: Option<$crate::api::settings::common::IpV4Section>,
            /// IPv6 settings. `None` on profiles NetworkManager gives no IP
            /// configuration, such as bond and bridge ports.
            pub ipv6: Option<$crate::api::settings::common::IpV6Section>,
            loaded: $crate::api::settings::profile::Loaded,
        }

        impl $name {
            /// Parse the raw NetworkManager settings dictionary into this profile type.
            ///
            /// # Errors
            /// Returns an error when a required section or value is absent or invalid.
            pub fn from_raw_dict(
                value: std::collections::HashMap<
                    String,
                    std::collections::HashMap<String, ::zbus::zvariant::OwnedValue>,
                >,
            ) -> crate::Result<Self> {
                let common = $crate::api::settings::profile::parse_common_profile(&value)?;
                $crate::api::settings::profile::expect_connection_type(
                    &common.connection,
                    $section_name,
                )?;
                let $field = <$section_type>::try_from(value.get($section_name).ok_or(
                    crate::api::settings::error::SettingsError::MissingField($section_name),
                )?)?;
                $(
                    let $extra = value
                        .get($extra_name)
                        .map(<$extra_type>::try_from)
                        .transpose()?;
                )*
                let mut profile = Self {
                    connection: common.connection,
                    $field,
                    $($extra,)*
                    proxy: common.proxy,
                    ipv4: common.ipv4,
                    ipv6: common.ipv6,
                    loaded: Default::default(),
                };
                profile.loaded =
                    $crate::api::settings::profile::Loaded::new(profile.to_owned_dict()?);
                Ok(profile)
            }

            /// Serialize this profile into NetworkManager's owned settings dictionary.
            ///
            /// The dictionary holds every key this type models, including ones
            /// at their default, and none it does not model. To save changes
            /// to a loaded profile use [`to_patch`](Self::to_patch), which
            /// leaves everything else in the profile alone.
            ///
            /// # Errors
            /// Returns an error if an IP section is invalid or a value cannot be serialized.
            pub fn to_owned_dict(
                &self,
            ) -> crate::Result<
                std::collections::HashMap<
                    String,
                    std::collections::HashMap<String, ::zbus::zvariant::OwnedValue>,
                >,
            > {
                let mut result = std::collections::HashMap::new();
                $crate::api::settings::profile::serialize_common_profile(
                    &self.connection,
                    self.proxy.as_ref(),
                    self.ipv4.as_ref(),
                    self.ipv6.as_ref(),
                    &mut result,
                )?;
                result.insert(
                    $section_name.into(),
                    $crate::api::settings::profile::section_to_owned(self.$field.clone())?,
                );
                $(
                    if let Some(section) = &self.$extra {
                        result.insert(
                            $extra_name.into(),
                            $crate::api::settings::profile::section_to_owned(section.clone())?,
                        );
                    }
                )*
                Ok(result)
            }

            /// Build a merge patch holding what changed since this profile was
            /// loaded. Keys whose value changed go in `raw_overlay`; keys that
            /// were cleared, and sections set to `None`, go in `remove`. A
            /// profile saved back untouched produces an empty patch.
            ///
            /// Changing or clearing a secret also sends the other loaded
            /// secrets, and NetworkManager drops the ones that weren't loaded.
            /// Clearing every secret removes none of them. See
            /// [`TypedSettings::to_patch`](crate::settings::TypedSettings::to_patch).
            ///
            /// # Errors
            /// Returns an error if the profile cannot be serialized.
            pub fn to_patch(&self) -> crate::Result<crate::SettingsPatch> {
                Ok(self.loaded.diff(self.to_owned_dict()?))
            }
        }

        impl $crate::api::settings::TypedSettings for $name {
            const CONNECTION_TYPE: &'static str = $section_name;

            fn from_raw_dict(
                settings: std::collections::HashMap<
                    String,
                    std::collections::HashMap<String, ::zbus::zvariant::OwnedValue>,
                >,
            ) -> crate::Result<Self> {
                <$name>::from_raw_dict(settings)
            }

            fn to_patch(&self) -> crate::Result<crate::SettingsPatch> {
                <$name>::to_patch(self)
            }
        }
    };
}
