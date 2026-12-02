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

fn dict<const N: usize>(
    entries: [(&'static str, Value<'static>); N],
) -> HashMap<&'static str, Value<'static>> {
    HashMap::from(entries)
}

fn dicts<const N: usize>(values: [HashMap<&'static str, Value<'static>>; N]) -> Value<'static> {
    Value::from(Vec::from(values))
}

/// The `connection` section of a profile the daemon has activated before.
fn connection<const N: usize>(
    id: &'static str,
    uuid: &'static str,
    connection_type: &'static str,
    extra: [(&str, Value<'static>); N],
) -> HashMap<String, OwnedValue> {
    let mut connection = section([
        ("id", Value::from(id)),
        ("permissions", strings([])),
        ("timestamp", Value::from(1_764_700_000u64)),
        ("type", Value::from(connection_type)),
        ("uuid", Value::from(uuid)),
    ]);
    connection.extend(section(extra));
    connection
}

/// An `ipv4` section with no static configuration. The daemon sends the
/// legacy `addresses` and `routes` arrays next to their replacements.
fn ipv4(method: &'static str) -> HashMap<String, OwnedValue> {
    section([
        ("address-data", dicts([])),
        ("addresses", Value::from(Vec::<Vec<u32>>::new())),
        ("method", Value::from(method)),
        ("route-data", dicts([])),
        ("routes", Value::from(Vec::<Vec<u32>>::new())),
    ])
}

/// The IPv6 counterpart of [`ipv4`].
fn ipv6(method: &'static str) -> HashMap<String, OwnedValue> {
    section([
        ("address-data", dicts([])),
        (
            "addresses",
            Value::from(Vec::<(Vec<u8>, u32, Vec<u8>)>::new()),
        ),
        ("method", Value::from(method)),
        ("route-data", dicts([])),
        (
            "routes",
            Value::from(Vec::<(Vec<u8>, u32, Vec<u8>, u32)>::new()),
        ),
    ])
}

/// A WPA-PSK Wi-Fi profile from `GetSettings`. The PSK is a secret, so it
/// is not part of the reply.
pub(crate) fn wifi_psk() -> RawSettings {
    profile([
        (
            "connection",
            connection(
                "Home",
                "0d8a4c1e-3b7f-4a52-9c6d-5e2f1a7b8c90",
                "802-11-wireless",
                [("interface-name", Value::from("wlan0"))],
            ),
        ),
        (
            "802-11-wireless",
            section([
                ("mode", Value::from("infrastructure")),
                ("security", Value::from("802-11-wireless-security")),
                ("seen-bssids", strings(["00:11:22:33:44:55"])),
                ("ssid", Value::from(b"Home".to_vec())),
            ]),
        ),
        (
            "802-11-wireless-security",
            section([
                ("auth-alg", Value::from("open")),
                ("key-mgmt", Value::from("wpa-psk")),
            ]),
        ),
        ("ipv4", ipv4("auto")),
        ("ipv6", ipv6("auto")),
        ("proxy", section([])),
    ])
}

/// The bridge Docker creates, from `GetSettings`: a static IPv4 address,
/// IPv6 left alone, and every bridge option but `stp` at its default.
pub(crate) fn bridge() -> RawSettings {
    let mut ipv4 = ipv4("manual");
    ipv4.extend(section([
        (
            "address-data",
            dicts([dict([
                ("address", Value::from("172.17.0.1")),
                ("prefix", Value::from(16u32)),
            ])]),
        ),
        ("addresses", Value::from(vec![vec![16_781_740u32, 16, 0]])),
    ]));

    profile([
        (
            "connection",
            connection(
                "docker0",
                "5f1c9e2a-7d34-4b86-a0f1-3c8e6d2b4a17",
                "bridge",
                [("interface-name", Value::from("docker0"))],
            ),
        ),
        (
            "802-3-ethernet",
            section([
                ("auto-negotiate", Value::from(false)),
                (
                    "s390-options",
                    Value::from(HashMap::<String, String>::new()),
                ),
            ]),
        ),
        (
            "bridge",
            section([
                ("interface-name", Value::from("docker0")),
                ("stp", Value::from(false)),
                ("vlans", dicts([])),
            ]),
        ),
        ("ipv4", ipv4),
        ("ipv6", ipv6("ignore")),
        ("proxy", section([])),
    ])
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
