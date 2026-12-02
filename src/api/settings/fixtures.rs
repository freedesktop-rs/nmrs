//! Saved profiles in the shape NetworkManager puts them on D-Bus.
//!
//! Every fixture is copied from NetworkManager 1.58: either `GetSettings` on a
//! running daemon, or what libnm serializes for a profile built in memory.
//! Names, UUIDs and addresses are replaced with documentation values.

use std::collections::HashMap;

use zvariant::{OwnedValue, Value};

use crate::api::models::RawSettings;

fn section<const N: usize>(entries: [(&str, Value<'static>); N]) -> HashMap<String, OwnedValue> {
    entries
        .into_iter()
        .map(|(key, value)| {
            let value = value.try_into_owned().expect("fixture value");
            (key.to_string(), value)
        })
        .collect()
}

fn profile<const N: usize>(sections: [(&str, HashMap<String, OwnedValue>); N]) -> RawSettings {
    sections
        .into_iter()
        .map(|(name, section)| (name.to_string(), section))
        .collect()
}

fn strings<const N: usize>(values: [&str; N]) -> Value<'static> {
    Value::from(values.map(str::to_string).to_vec())
}

fn dicts<const N: usize>(values: [HashMap<&'static str, Value<'static>>; N]) -> Value<'static> {
    Value::from(values.to_vec())
}

/// An Ethernet profile enslaved to a bridge. Ports carry no `ipv4`, `ipv6`
/// or `proxy` section.
pub(crate) fn bridge_port() -> RawSettings {
    profile([
        (
            "connection",
            section([
                ("autoconnect-ports", Value::from(-1i32)),
                ("controller", Value::from("br0")),
                ("id", Value::from("br0-port")),
                ("interface-name", Value::from("eth1")),
                ("master", Value::from("br0")),
                ("permissions", strings([])),
                ("port-type", Value::from("bridge")),
                ("slave-type", Value::from("bridge")),
                ("type", Value::from("802-3-ethernet")),
                ("uuid", Value::from("7348752c-eb3d-4b61-8956-7cffbed39996")),
            ]),
        ),
        (
            "802-3-ethernet",
            section([
                ("auto-negotiate", Value::from(false)),
                ("mac-address-denylist", strings([])),
                (
                    "s390-options",
                    Value::from(HashMap::<String, String>::new()),
                ),
            ]),
        ),
        ("bridge-port", section([("vlans", dicts([]))])),
    ])
}
