macro_rules! extract_field {
    ($map:expr, $key:expr, $typ:ty) => {
        extract_optional_field!($map, $key, $typ)?.ok_or(
            crate::api::settings::error::SettingsError::MissingField($key),
        )
    };
}

macro_rules! extract_vec_field {
    ($map:expr, $key:expr, $typ:ty) => {
        extract_field!($map, $key, ::zbus::zvariant::Array)?
            .iter()
            .map(|v| {
                v.downcast_ref::<$typ>().map_err(|_| {
                    crate::api::settings::error::SettingsError::FailedDowncast((
                        $key,
                        stringify!($typ),
                    ))
                })
            })
            .collect::<Result<Vec<$typ>, _>>()
    };
}

macro_rules! extract_vec_field_or_default {
    ($map:expr, $key:expr, $typ:ty) => {
        match $map.get($key) {
            Some(v) => match v.downcast_ref::<::zbus::zvariant::Array>() {
                Ok(a) => a
                    .iter()
                    .map(|v| {
                        v.downcast_ref::<$typ>().map_err(|_| {
                            crate::api::settings::error::SettingsError::FailedDowncast((
                                $key,
                                stringify!($typ),
                            ))
                        })
                    })
                    .collect::<Result<Vec<$typ>, _>>(),
                Err(_) => Err(crate::api::settings::error::SettingsError::FailedDowncast(
                    ($key, stringify!($typ)),
                )),
            },
            None => Ok(Vec::new()),
        }
    };
}

macro_rules! extract_optional_vec_field {
    ($map:expr, $key:expr, $typ:ty) => {
        match extract_optional_field!($map, $key, ::zbus::zvariant::Array)? {
            Some(a) => a
                .iter()
                .map(|v| match v.downcast_ref::<$typ>() {
                    Ok(v) => Ok(Some(v)),
                    Err(_) => Err(crate::api::settings::error::SettingsError::FailedDowncast(
                        ($key, stringify!($typ)),
                    )),
                })
                .collect::<Result<Option<Vec<$typ>>, _>>(),
            None => Ok(None),
        }
    };
}

macro_rules! extract_optional_field {
    ($map:expr, $key:expr, $typ:ty) => {
        match $map.get($key) {
            Some(v) => match v.downcast_ref::<$typ>() {
                Ok(v) => Ok(Some(v)),
                Err(_) => Err(crate::api::settings::error::SettingsError::FailedDowncast(
                    ($key, stringify!($typ)),
                )),
            },
            None => Ok(None),
        }
    };
}

/// Insert `$field` into `$map` under `$key` as a zvariant [`Value`], but only
/// when the field is `Some`. Used by the `From<…> for HashMap<…, Value>`
/// serialization impls so an absent optional field is simply omitted.
///
/// This replaces the module-local `s!` / `insert_opt!` macros that did the same
/// thing in `mobile.rs`, `common/ipv4.rs`, and elsewhere.
macro_rules! insert_opt {
    ($map:expr, $key:expr, $field:expr) => {
        if let Some(value) = $field {
            $map.insert($key, ::zbus::zvariant::Value::from(value));
        }
    };
}

/// Insert `$value` into `$map` under `$key` as a zvariant [`Value`]
/// unconditionally. Counterpart of [`insert_opt`] for fields that are always
/// present. Replaces the module-local `put!` macro used in `bridge.rs`.
macro_rules! insert_value {
    ($map:expr, $key:expr, $value:expr) => {
        $map.insert($key, ::zbus::zvariant::Value::from($value));
    };
}

/// Define an enum whose variants map to integer values of `$type`, with a
/// `Default` variant and `From` conversions in both directions. An integer
/// with no variant of its own becomes `Other`, so a value from a newer
/// NetworkManager is written back as it was read.
///
/// Two forms are accepted:
/// - `int_enum!(Name : u32 { A = 1, B = 2, } default A)`
/// - `int_enum!(Name { A = 1, B = 2, } default A)` (shorthand for `: i32`)
///
/// Replaces the duplicate definitions that lived in `common/connection.rs`
/// and `wifi/wireless_security.rs`.
macro_rules! int_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $value:literal),+ $(,)? } default $default:ident) => {
        int_enum!($(#[$meta])* $name : i32 { $($variant = $value),+ } default $default);
    };
    ($(#[$meta:meta])* $name:ident : $type:ty { $($variant:ident = $value:literal),+ $(,)? } default $default:ident) => {
        $(#[$meta])*
        #[non_exhaustive]
        #[derive(Debug, Copy, Clone, PartialEq, Eq)]
        #[doc = concat!("Values for the NetworkManager `", stringify!($name), "` setting.")]
        pub enum $name {
            $(
                #[doc = concat!("NetworkManager integer value `", stringify!($value), "`.")]
                $variant,
            )+
            /// A value this crate does not know; carries NetworkManager's raw integer.
            Other($type),
        }

        impl Default for $name {
            fn default() -> Self {
                Self::$default
            }
        }

        impl From<$name> for $type {
            fn from(value: $name) -> Self {
                match value {
                    $($name::$variant => $value,)+
                    $name::Other(other) => other,
                }
            }
        }

        impl From<$type> for $name {
            fn from(value: $type) -> Self {
                match value {
                    $($value => Self::$variant,)+
                    other => Self::Other(other),
                }
            }
        }
    };
}

/// Define an enum with string representations, `Display`, and `From`
/// conversions from `&str` and `String`. A string with no variant of its own
/// becomes `Other`, so a value from a newer NetworkManager is written back as
/// it was read.
///
/// Optional derive attributes are accepted immediately before the enum name;
/// an optional `default Variant` clause implements `Default` without requiring
/// a `#[default]` variant attribute.
macro_rules! string_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident => $value:literal),+ $(,)? } $(default $default:ident)?) => {
        $(#[$meta])*
        #[non_exhaustive]
        #[derive(Debug, Clone, PartialEq, Eq)]
        #[doc = concat!("Values for the NetworkManager `", stringify!($name), "` setting.")]
        pub enum $name {
            $(
                #[doc = concat!("NetworkManager value `", $value, "`.")]
                $variant,
            )+
            /// A value this crate does not know; carries NetworkManager's raw string.
            Other(String),
        }

        $(
            impl Default for $name {
                fn default() -> Self {
                    Self::$default
                }
            }
        )?

        impl ::std::fmt::Display for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.write_str(match self {
                    $($name::$variant => $value,)+
                    $name::Other(other) => other,
                })
            }
        }

        impl From<&str> for $name {
            fn from(value: &str) -> Self {
                match value {
                    $($value => Self::$variant,)+
                    other => Self::Other(other.to_string()),
                }
            }
        }

        impl From<String> for $name {
            fn from(value: String) -> Self {
                Self::from(value.as_str())
            }
        }
    };
}

#[cfg(test)]
mod tests {
    int_enum!(Level : u32 {
        Low = 1,
        High = 2,
    } default Low);

    #[test]
    fn int_enum_keeps_a_value_it_does_not_know() {
        assert_eq!(Level::from(2), Level::High);
        assert_eq!(Level::from(9), Level::Other(9));
        assert_eq!(u32::from(Level::Other(9)), 9);
        assert_eq!(Level::default(), Level::Low);
    }

    string_enum!(Pace {
        Fast => "fast",
        Slow => "slow",
    } default Slow);

    #[test]
    fn string_enum_keeps_a_value_it_does_not_know() {
        assert_eq!(Pace::from("fast"), Pace::Fast);
        assert_eq!(Pace::from("brisk"), Pace::Other("brisk".into()));
        assert_eq!(Pace::from("brisk".to_string()).to_string(), "brisk");
        assert_eq!(Pace::Fast.to_string(), "fast");
        assert_eq!(Pace::default(), Pace::Slow);
    }
}
