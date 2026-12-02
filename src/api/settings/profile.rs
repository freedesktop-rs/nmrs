use std::collections::HashMap;

use zbus::zvariant::{Dict, OwnedValue, Value};

use super::common::{ConnectionSection, IpV4Section, IpV6Section, ProxySection};
use crate::api::settings::error::SettingsError;

#[derive(Debug, Clone)]
pub(crate) struct CommonProfileParts {
    pub connection: ConnectionSection,
    pub proxy: Option<ProxySection>,
    pub ipv4: IpV4Section,
    pub ipv6: IpV6Section,
}

pub(crate) fn parse_common_profile(
    value: &HashMap<String, HashMap<String, OwnedValue>>,
) -> Result<CommonProfileParts, SettingsError> {
    Ok(CommonProfileParts {
        connection: ConnectionSection::try_from(
            value
                .get("connection")
                .ok_or(SettingsError::MissingField("connection"))?,
        )?,
        proxy: value.get("proxy").map(ProxySection::try_from).transpose()?,
        ipv4: IpV4Section::try_from(
            value
                .get("ipv4")
                .ok_or(SettingsError::MissingField("ipv4"))?,
        )?,
        ipv6: IpV6Section::try_from(
            value
                .get("ipv6")
                .ok_or(SettingsError::MissingField("ipv6"))?,
        )?,
    })
}

pub(crate) fn serialize_common_profile(
    parts: &CommonProfileParts,
    output: &mut HashMap<String, HashMap<String, OwnedValue>>,
) -> Result<(), SettingsError> {
    parts.ipv4.validate()?;
    parts.ipv6.validate()?;
    output.insert(
        "connection".into(),
        section_to_owned(parts.connection.clone())?,
    );
    output.insert("ipv4".into(), section_to_owned(parts.ipv4.clone())?);
    output.insert("ipv6".into(), section_to_owned(parts.ipv6.clone())?);
    if let Some(proxy) = &parts.proxy {
        output.insert("proxy".into(), section_to_owned(proxy.clone())?);
    }
    Ok(())
}

pub(crate) fn section_to_owned<T>(section: T) -> Result<HashMap<String, OwnedValue>, SettingsError>
where
    T: Into<HashMap<&'static str, Value<'static>>>,
{
    section
        .into()
        .into_iter()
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

/// Defines the profile type for one connection type: the shared `connection`,
/// `proxy`, `ipv4` and `ipv6` sections, the section the type is named after,
/// and any optional sections that can accompany it.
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
            /// IPv4 settings.
            pub ipv4: $crate::api::settings::common::IpV4Section,
            /// IPv6 settings.
            pub ipv6: $crate::api::settings::common::IpV6Section,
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
            ) -> Result<Self, crate::api::settings::error::SettingsError> {
                let common = $crate::api::settings::profile::parse_common_profile(&value)?;
                let $field = <$section_type>::try_from(value.get($section_name).ok_or(
                    crate::api::settings::error::SettingsError::MissingField($section_name),
                )?)?;
                $(
                    let $extra = value
                        .get($extra_name)
                        .map(<$extra_type>::try_from)
                        .transpose()?;
                )*
                Ok(Self {
                    connection: common.connection,
                    $field,
                    $($extra,)*
                    proxy: common.proxy,
                    ipv4: common.ipv4,
                    ipv6: common.ipv6,
                })
            }

            /// Serialize this profile into NetworkManager's owned settings dictionary.
            ///
            /// # Errors
            /// Returns an error if an IP section is invalid or a value cannot be serialized.
            pub fn to_owned_dict(
                &self,
            ) -> Result<
                std::collections::HashMap<
                    String,
                    std::collections::HashMap<String, ::zbus::zvariant::OwnedValue>,
                >,
                crate::api::settings::error::SettingsError,
            > {
                let mut result = std::collections::HashMap::new();
                $crate::api::settings::profile::serialize_common_profile(
                    &$crate::api::settings::profile::CommonProfileParts {
                        connection: self.connection.clone(),
                        proxy: self.proxy.clone(),
                        ipv4: self.ipv4.clone(),
                        ipv6: self.ipv6.clone(),
                    },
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

            /// Build a merge patch containing this profile's settings.
            ///
            /// # Errors
            /// Returns an error if the profile cannot be serialized.
            pub fn to_patch(&self) -> Result<crate::SettingsPatch, crate::ConnectionError> {
                Ok(crate::SettingsPatch {
                    raw_overlay: Some(self.to_owned_dict()?),
                    ..Default::default()
                })
            }
        }

        impl $crate::api::settings::TypedSettings for $name {
            fn from_raw_dict(
                settings: std::collections::HashMap<
                    String,
                    std::collections::HashMap<String, ::zbus::zvariant::OwnedValue>,
                >,
            ) -> Result<Self, crate::api::settings::error::SettingsError> {
                <$name>::from_raw_dict(settings)
            }

            fn to_patch(&self) -> Result<crate::SettingsPatch, crate::ConnectionError> {
                <$name>::to_patch(self)
            }
        }
    };
}
