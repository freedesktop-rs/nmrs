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

/// A WPA-Enterprise profile as libnm serializes it without secrets: an SSID
/// that is not UTF-8, MAC addresses as bytes, and a certificate in each of the
/// forms NetworkManager stores.
pub(crate) fn wifi_enterprise() -> RawSettings {
    profile([
        (
            "connection",
            connection(
                "Corp",
                "ea39cf42-af64-4168-b6ac-9a56aa063376",
                "802-11-wireless",
                [],
            ),
        ),
        (
            "802-11-wireless",
            section([
                ("assigned-mac-address", Value::from("02:00:00:00:00:01")),
                ("band", Value::from("a")),
                (
                    "bssid",
                    Value::from(vec![0x00u8, 0x11, 0x22, 0x33, 0x44, 0x55]),
                ),
                ("channel", Value::from(36u32)),
                (
                    "cloned-mac-address",
                    Value::from(vec![0x02u8, 0x00, 0x00, 0x00, 0x00, 0x01]),
                ),
                ("hidden", Value::from(true)),
                (
                    "mac-address",
                    Value::from(vec![0x66u8, 0x77, 0x88, 0x99, 0xaa, 0xbb]),
                ),
                ("mac-address-blacklist", strings(["00:00:00:00:00:01"])),
                ("mac-address-denylist", strings(["00:00:00:00:00:01"])),
                ("mac-address-randomization", Value::from(2u32)),
                ("mode", Value::from("infrastructure")),
                ("powersave", Value::from(2u32)),
                ("security", Value::from("802-11-wireless-security")),
                ("ssid", Value::from(b"Corp\xff\xfeNet".to_vec())),
            ]),
        ),
        (
            "802-11-wireless-security",
            section([
                ("group", strings(["ccmp", "tkip"])),
                ("key-mgmt", Value::from("wpa-eap")),
                ("pairwise", strings(["ccmp"])),
                ("pmf", Value::from(3i32)),
                ("proto", strings(["rsn"])),
                ("wps-method", Value::from(6u32)),
            ]),
        ),
        (
            "802-1x",
            section([
                ("anonymous-identity", Value::from("anon@example.com")),
                (
                    "ca-cert",
                    Value::from(b"file:///etc/ssl/certs/ca.pem\0".to_vec()),
                ),
                (
                    "client-cert",
                    Value::from(b"pkcs11:token=corp;object=client\0".to_vec()),
                ),
                ("domain-suffix-match", Value::from("example.com")),
                ("eap", strings(["tls"])),
                ("identity", Value::from("user@example.com")),
                ("phase2-auth", Value::from("gtc")),
                ("phase2-autheap", Value::from("mschapv2")),
                (
                    "private-key",
                    Value::from(b"file:///etc/ssl/private/client.key\0".to_vec()),
                ),
                ("private-key-password-flags", Value::from(1u32)),
                ("system-ca-certs", Value::from(true)),
            ]),
        ),
        ("ipv4", ipv4("auto")),
        ("ipv6", ipv6("auto")),
        ("proxy", section([])),
    ])
}

/// A WireGuard profile as libnm serializes it without secrets. The first
/// peer has a preshared key, which shows only as its flags; the second has
/// nothing but a public key.
pub(crate) fn wireguard() -> RawSettings {
    profile([
        (
            "connection",
            connection(
                "wg0",
                "3d6c1b7e-52a9-4f08-b1c4-9e7a0d5f2c63",
                "wireguard",
                [("interface-name", Value::from("wg0"))],
            ),
        ),
        (
            "wireguard",
            section([
                ("fwmark", Value::from(51u32)),
                ("ip4-auto-default-route", Value::from(1i32)),
                ("listen-port", Value::from(51820u32)),
                ("mtu", Value::from(1380u32)),
                (
                    "peers",
                    dicts([
                        dict([
                            (
                                "public-key",
                                Value::from("HIgo9xNzJMWLKAShlKl6/bUT1VI9Q0SDBXGtLXkPFXc="),
                            ),
                            ("endpoint", Value::from("vpn.example.com:51820")),
                            ("preshared-key-flags", Value::from(0u32)),
                            ("persistent-keepalive", Value::from(25u32)),
                            ("allowed-ips", strings(["10.0.0.0/24", "::/0"])),
                        ]),
                        dict([(
                            "public-key",
                            Value::from("xTIBA5rboUvnH4htodjb6e697QjLERt1NAB4mZqp8Dg="),
                        )]),
                    ]),
                ),
            ]),
        ),
        ("ipv4", ipv4("disabled")),
        ("ipv6", ipv6("disabled")),
        ("proxy", section([])),
    ])
}

/// A Bluetooth PAN profile as libnm serializes it.
pub(crate) fn bluetooth() -> RawSettings {
    profile([
        (
            "connection",
            connection(
                "Phone",
                "8a4f2e6d-1c3b-4d7a-9f50-2b6e8c1d3a74",
                "bluetooth",
                [],
            ),
        ),
        (
            "bluetooth",
            section([
                (
                    "bdaddr",
                    Value::from(vec![0x00u8, 0x1a, 0x7d, 0xda, 0x71, 0x13]),
                ),
                ("type", Value::from("panu")),
            ]),
        ),
        ("ipv4", ipv4("auto")),
        ("ipv6", ipv6("auto")),
        ("proxy", section([])),
    ])
}

/// A mobile broadband profile as libnm serializes it without secrets. Only
/// the APN differs from the defaults.
pub(crate) fn gsm() -> RawSettings {
    profile([
        (
            "connection",
            connection("Mobile", "b7e3d9c1-4a26-4f5e-8d07-1c9a6b2e5f38", "gsm", []),
        ),
        ("gsm", section([("apn", Value::from("internet"))])),
        ("ipv4", ipv4("auto")),
        ("ipv6", ipv6("auto")),
        ("proxy", section([])),
    ])
}

/// A CDMA profile as libnm serializes it without secrets.
pub(crate) fn cdma() -> RawSettings {
    profile([
        (
            "connection",
            connection("CDMA", "e1a5c7f3-9b40-4d62-a8e9-0f3d7c5b1a26", "cdma", []),
        ),
        ("cdma", section([("number", Value::from("#777"))])),
        ("ipv4", ipv4("auto")),
        ("ipv6", ipv6("auto")),
        ("proxy", section([])),
    ])
}

/// An OpenVPN profile as libnm serializes it without secrets.
pub(crate) fn vpn_openvpn() -> RawSettings {
    profile([
        (
            "connection",
            connection(
                "Office VPN",
                "4c2e8a6f-0d91-4b3c-a7e5-8f1b3d5c7e92",
                "vpn",
                [],
            ),
        ),
        (
            "vpn",
            section([
                (
                    "data",
                    Value::from(HashMap::from([
                        ("connection-type".to_string(), "password-tls".to_string()),
                        ("proto-tcp".to_string(), "yes".to_string()),
                        ("remote".to_string(), "vpn.example.com:1194".to_string()),
                    ])),
                ),
                (
                    "service-type",
                    Value::from("org.freedesktop.NetworkManager.openvpn"),
                ),
                ("user-name", Value::from("alice")),
            ]),
        ),
        ("ipv4", ipv4("auto")),
        ("ipv6", ipv6("auto")),
        ("proxy", section([])),
    ])
}

/// A VLAN on top of `eth0`, as libnm serializes it.
pub(crate) fn vlan() -> RawSettings {
    profile([
        (
            "connection",
            connection(
                "VLAN 100",
                "9f0b4d2c-6e18-4a7d-b3c5-7a2e9d1f4b60",
                "vlan",
                [("interface-name", Value::from("eth0.100"))],
            ),
        ),
        (
            "vlan",
            section([
                ("egress-priority-map", strings(["2:3"])),
                ("flags", Value::from(5u32)),
                ("id", Value::from(100u32)),
                ("ingress-priority-map", strings(["0:1"])),
                ("parent", Value::from("eth0")),
                ("protocol", Value::from("802.1ad")),
            ]),
        ),
        ("ipv4", ipv4("auto")),
        ("ipv6", ipv6("auto")),
        ("proxy", section([])),
    ])
}

/// A VLAN that names its parent by MAC address and uses id 0, as libnm
/// serializes it. Both `parent` and the default `id` are left out.
pub(crate) fn vlan_by_mac() -> RawSettings {
    profile([
        (
            "connection",
            connection(
                "VLAN by MAC",
                "2a7c5e9b-8d03-4f6a-9b1e-4d6f8a0c2e75",
                "vlan",
                [],
            ),
        ),
        (
            "802-3-ethernet",
            section([
                ("auto-negotiate", Value::from(false)),
                (
                    "mac-address",
                    Value::from(vec![0x00u8, 0x11, 0x22, 0x33, 0x44, 0x55]),
                ),
                ("mac-address-denylist", strings([])),
                (
                    "s390-options",
                    Value::from(HashMap::<String, String>::new()),
                ),
            ]),
        ),
        (
            "vlan",
            section([
                ("egress-priority-map", strings([])),
                ("flags", Value::from(1u32)),
                ("ingress-priority-map", strings([])),
            ]),
        ),
        ("ipv4", ipv4("auto")),
        ("ipv6", ipv6("auto")),
        ("proxy", section([])),
    ])
}

/// An 802.3ad bond as libnm serializes it.
pub(crate) fn bond() -> RawSettings {
    profile([
        (
            "connection",
            connection(
                "bond0",
                "d4f6a8c0-3e52-4b17-9a6d-5c8e0b2d4f69",
                "bond",
                [("interface-name", Value::from("bond0"))],
            ),
        ),
        (
            "bond",
            section([(
                "options",
                Value::from(HashMap::from([
                    ("miimon".to_string(), "100".to_string()),
                    ("mode".to_string(), "802.3ad".to_string()),
                ])),
            )]),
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

/// The wired profile NetworkManager creates on its own for a device, from
/// `GetSettings`.
pub(crate) fn ethernet() -> RawSettings {
    profile([
        (
            "connection",
            connection(
                "Wired connection 1",
                "6b0d3f8e-2c71-4a95-b4e6-0a9c7e5d3f12",
                "802-3-ethernet",
                [
                    ("autoconnect-priority", Value::from(-999i32)),
                    ("interface-name", Value::from("eth0")),
                ],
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
        ("ipv4", ipv4("auto")),
        ("ipv6", ipv6("auto")),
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

/// A wired profile with static IPv4 and IPv6 configuration: two addresses,
/// one of them labelled, a gateway, name servers, routes that carry a metric
/// and extra attributes, and policy routing rules. The daemon repeats the
/// addresses, routes and name servers in their legacy binary form.
pub(crate) fn ethernet_static() -> RawSettings {
    let ipv4 = section([
        (
            "address-data",
            dicts([
                dict([
                    ("address", Value::from("192.0.2.10")),
                    ("prefix", Value::from(24u32)),
                    ("label", Value::from("eth0:1")),
                ]),
                dict([
                    ("address", Value::from("192.0.2.11")),
                    ("prefix", Value::from(24u32)),
                ]),
            ]),
        ),
        ("address-labels", strings(["eth0:1", ""])),
        (
            "addresses",
            Value::from(vec![
                vec![167_903_424u32, 24, 16_908_480],
                vec![184_680_640, 24, 0],
            ]),
        ),
        ("dns", Value::from(vec![16_843_009u32, 151_587_081])),
        ("dns-data", strings(["1.1.1.1", "9.9.9.9#dns.quad9.net"])),
        ("dns-options", strings(["ndots:2", "_no-add-edns0"])),
        ("dns-search", strings(["example.com"])),
        ("gateway", Value::from("192.0.2.1")),
        ("method", Value::from("manual")),
        (
            "route-data",
            dicts([
                dict([
                    ("dest", Value::from("198.51.100.0")),
                    ("prefix", Value::from(24u32)),
                    ("next-hop", Value::from("192.0.2.254")),
                    ("metric", Value::from(150u32)),
                    ("onlink", Value::from(true)),
                    ("table", Value::from(100u32)),
                ]),
                dict([
                    ("dest", Value::from("203.0.113.0")),
                    ("prefix", Value::from(24u32)),
                ]),
            ]),
        ),
        (
            "routes",
            Value::from(vec![
                vec![6_566_854u32, 24, 4_261_544_128, 150],
                vec![7_405_771, 24, 0, 0],
            ]),
        ),
        (
            "routing-rules",
            dicts([
                dict([
                    ("family", Value::from(2i32)),
                    ("invert", Value::from(true)),
                    ("priority", Value::from(100u32)),
                    ("tos", Value::from(8u8)),
                    ("ipproto", Value::from(6u8)),
                    ("fwmark", Value::from(16u32)),
                    ("fwmask", Value::from(255u32)),
                    ("sport-start", Value::from(1000u16)),
                    ("sport-end", Value::from(2000u16)),
                    ("dport-start", Value::from(443u16)),
                    ("from", Value::from("192.0.2.0")),
                    ("from-len", Value::from(24u8)),
                    ("to", Value::from("198.51.100.0")),
                    ("to-len", Value::from(24u8)),
                    ("iifname", Value::from("eth0")),
                    ("oifname", Value::from("eth1")),
                    ("table", Value::from(100u32)),
                    ("suppress-prefixlength", Value::from(0i32)),
                    ("uid-range-start", Value::from(1000u32)),
                    ("uid-range-end", Value::from(2000u32)),
                ]),
                dict([
                    ("family", Value::from(2i32)),
                    ("priority", Value::from(200u32)),
                    ("action", Value::from(6u8)),
                    ("table", Value::from(254u32)),
                ]),
            ]),
        ),
    ]);

    let address = "2001:db8::10"
        .parse::<std::net::Ipv6Addr>()
        .expect("address");
    let gateway = "2001:db8::1"
        .parse::<std::net::Ipv6Addr>()
        .expect("gateway");
    let dest = "2001:db8:1::".parse::<std::net::Ipv6Addr>().expect("dest");
    let next_hop = "2001:db8::fe"
        .parse::<std::net::Ipv6Addr>()
        .expect("next hop");
    let dns = "2606:4700:4700::1111"
        .parse::<std::net::Ipv6Addr>()
        .expect("dns");
    let ipv6 = section([
        (
            "address-data",
            dicts([dict([
                ("address", Value::from("2001:db8::10")),
                ("prefix", Value::from(64u32)),
            ])]),
        ),
        (
            "addresses",
            Value::from(vec![(
                address.octets().to_vec(),
                64u32,
                gateway.octets().to_vec(),
            )]),
        ),
        ("dns", Value::from(vec![dns.octets().to_vec()])),
        ("dns-data", strings(["2606:4700:4700::1111"])),
        ("dns-options", strings(["ndots:2", "_no-add-trust-ad"])),
        ("gateway", Value::from("2001:db8::1")),
        ("method", Value::from("manual")),
        (
            "route-data",
            dicts([dict([
                ("dest", Value::from("2001:db8:1::")),
                ("prefix", Value::from(64u32)),
                ("next-hop", Value::from("2001:db8::fe")),
                ("metric", Value::from(42u32)),
            ])]),
        ),
        (
            "routes",
            Value::from(vec![(
                dest.octets().to_vec(),
                64u32,
                next_hop.octets().to_vec(),
                42u32,
            )]),
        ),
        (
            "routing-rules",
            dicts([dict([
                ("family", Value::from(10i32)),
                ("priority", Value::from(300u32)),
                ("table", Value::from(200u32)),
            ])]),
        ),
    ]);

    profile([
        (
            "connection",
            connection(
                "Wired static",
                "c2b1f0a4-9e57-4d0c-8a3b-6f4e2d1c0b99",
                "802-3-ethernet",
                [("interface-name", Value::from("eth0"))],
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
        ("ipv4", ipv4),
        ("ipv6", ipv6),
        ("proxy", section([])),
    ])
}
