use std::{collections::HashMap, net::Ipv4Addr};

use super::bridge::BridgeVlan;
use super::common::{
    BoolWithDefault, DnsOverTls, Ip6Privacy, IpMethod, IpV4Section, Ipv4AddressData, LinkLocal,
    Metered,
};
use super::ethernet::EthernetSettings;
use super::fixtures;
use super::wifi::{
    FilsMode, IeeeAuthCert, IeeeAuthEap, IeeeAuthPhaseTwoAuth, IeeeAuthPhaseTwoAutheap,
    WiFiSettings, WirelessBand, WirelessMode, WirelessPowersave,
};
use super::{
    BluetoothSection, BluetoothSettings, BluetoothType, BondSettings, BridgeSettings, CdmaSettings,
    GsmSettings, TypedSettings, VlanProtocol, VlanSettings, VpnSettings, WireGuardSettings,
};
use crate::ConnectionError;
use uuid::Uuid;
use zbus::zvariant::{OwnedValue, Value};

fn str_val(value: &str) -> OwnedValue {
    OwnedValue::try_from(Value::from(value.to_string())).unwrap()
}

fn u32_val(value: u32) -> OwnedValue {
    OwnedValue::from(value)
}
fn i32_val(value: i32) -> OwnedValue {
    OwnedValue::from(value)
}
fn bool_val(value: bool) -> OwnedValue {
    OwnedValue::from(value)
}

fn bytes_val(value: &[u8]) -> OwnedValue {
    OwnedValue::try_from(Value::from(value.to_vec())).unwrap()
}

fn string_array_val(values: &[&str]) -> OwnedValue {
    OwnedValue::try_from(Value::from(
        values
            .iter()
            .map(|value| value.to_string())
            .collect::<Vec<_>>(),
    ))
    .unwrap()
}

fn build_dict(
    connection_id: &str,
    connection_uuid: Uuid,
    ssid: &[u8],
    ipv4_method: &str,
    ipv4_addresses: &[(&str, u32)],
    ipv4_dns: &[&str],
) -> HashMap<String, HashMap<String, OwnedValue>> {
    let mut dict = HashMap::new();
    let mut connection = HashMap::new();
    connection.insert("id".into(), str_val(connection_id));
    connection.insert("uuid".into(), str_val(&connection_uuid.to_string()));
    connection.insert("type".into(), str_val("802-11-wireless"));
    connection.insert("autoconnect".into(), bool_val(false));
    dict.insert("connection".into(), connection);

    let mut wireless = HashMap::new();
    wireless.insert(
        "ssid".into(),
        OwnedValue::try_from(Value::from(ssid.to_vec())).unwrap(),
    );
    wireless.insert("mode".into(), str_val("infrastructure"));
    wireless.insert("channel".into(), u32_val(0));
    wireless.insert("mtu".into(), u32_val(0));
    dict.insert("802-11-wireless".into(), wireless);

    let mut ipv4 = HashMap::new();
    ipv4.insert("method".into(), str_val(ipv4_method));
    if !ipv4_addresses.is_empty() {
        let entries: Vec<HashMap<&str, Value<'_>>> = ipv4_addresses
            .iter()
            .map(|(address, prefix)| {
                HashMap::from([
                    ("address", Value::from((*address).to_string())),
                    ("prefix", Value::from(*prefix)),
                ])
            })
            .collect();
        ipv4.insert(
            "address-data".into(),
            OwnedValue::try_from(Value::from(entries)).unwrap(),
        );
    }
    if !ipv4_dns.is_empty() {
        ipv4.insert("dns-data".into(), string_array_val(ipv4_dns));
    }
    dict.insert("ipv4".into(), ipv4);
    dict.insert(
        "ipv6".into(),
        HashMap::from([(String::from("method"), str_val("auto"))]),
    );
    dict
}

fn build_ethernet_dict(uuid: Uuid) -> HashMap<String, HashMap<String, OwnedValue>> {
    let mut dict = HashMap::new();
    dict.insert(
        "connection".into(),
        HashMap::from([
            (String::from("id"), str_val("eth0")),
            (String::from("uuid"), str_val(&uuid.to_string())),
            (String::from("type"), str_val("802-3-ethernet")),
        ]),
    );
    dict.insert(
        "802-3-ethernet".into(),
        HashMap::from([
            (String::from("auto-negotiate"), bool_val(false)),
            (String::from("mtu"), u32_val(1500)),
        ]),
    );
    dict.insert(
        "ipv4".into(),
        HashMap::from([(String::from("method"), str_val("auto"))]),
    );
    dict.insert(
        "ipv6".into(),
        HashMap::from([(String::from("method"), str_val("auto"))]),
    );
    dict
}

// Parsing and section serialization.
#[test]
fn parses_wifi_settings_minimal() {
    let uuid = Uuid::new_v4();
    let dict = build_dict("home-wifi", uuid, b"HomeWiFi", "auto", &[], &[]);

    let wifi = WiFiSettings::from_raw_dict(dict).expect("parse ok");
    assert_eq!(wifi.wifi.ssid, b"HomeWiFi");
    assert_eq!(wifi.connection.name, "home-wifi");
    assert_eq!(wifi.connection.id, uuid);
    assert!(!wifi.connection.autoconnect);
    assert_eq!(wifi.ipv4.as_ref().unwrap().method, IpMethod::Auto);
    assert!(wifi.ipv4.as_ref().unwrap().address_data.is_empty());
    assert!(wifi.ipv4.as_ref().unwrap().dns_data.is_empty());
    assert_eq!(wifi.ipv6.as_ref().unwrap().method, IpMethod::Auto);
}

#[test]
fn parses_wifi_ipv4_manual_with_addresses_and_dns() {
    let uuid = Uuid::new_v4();
    let dict = build_dict(
        "test",
        uuid,
        b"Test",
        "manual",
        &[("192.168.1.10", 24)],
        &["8.8.8.8", "1.1.1.1"],
    );

    let wifi = WiFiSettings::from_raw_dict(dict).expect("parse ok");
    assert_eq!(wifi.ipv4.as_ref().unwrap().method, IpMethod::Manual);
    assert_eq!(wifi.ipv4.as_ref().unwrap().address_data.len(), 1);
    assert_eq!(
        wifi.ipv4.as_ref().unwrap().address_data[0]
            .address
            .to_string(),
        "192.168.1.10"
    );
    assert_eq!(wifi.ipv4.as_ref().unwrap().address_data[0].prefix, 24);
    assert_eq!(
        wifi.ipv4.as_ref().unwrap().dns_data,
        vec!["8.8.8.8", "1.1.1.1"]
    );
}

#[test]
fn wifi_to_owned_dict_round_trips_basic_fields() {
    let uuid = Uuid::new_v4();
    let dict = build_dict("home", uuid, b"Home", "auto", &[], &[]);

    let wifi = WiFiSettings::from_raw_dict(dict).expect("parse ok");
    let out = wifi.to_owned_dict().expect("to_owned_dict ok");

    let conn = out.get("connection").unwrap();
    assert_eq!(conn.get("id").unwrap(), &str_val("home"));
    assert_eq!(conn.get("type").unwrap(), &str_val("802-11-wireless"));
    assert_eq!(conn.get("autoconnect").unwrap(), &bool_val(false));

    let ipv4 = out.get("ipv4").unwrap();
    assert_eq!(ipv4.get("method").unwrap(), &str_val("auto"));

    let wifi_sec = out.get("802-11-wireless").unwrap();
    let ssid_v = wifi_sec.get("ssid").unwrap();
    let sig = ssid_v.value_signature();
    let _ = sig;
}

#[test]
fn ethernet_settings_minimal() {
    let uuid = Uuid::new_v4();
    let dict = build_ethernet_dict(uuid);

    let eth_typed = EthernetSettings::from_raw_dict(dict).expect("parse ok");
    assert_eq!(eth_typed.connection.name, "eth0");
    assert_eq!(eth_typed.ethernet.mtu, 1500);
    assert!(!eth_typed.ethernet.auto_negotiate);
    assert_eq!(eth_typed.ipv4.as_ref().unwrap().method, IpMethod::Auto);
}

#[test]
fn ethernet_accept_all_mac_addresses_parses_as_ternary_int() {
    let uuid = Uuid::new_v4();
    let mut dict = build_ethernet_dict(uuid);
    let eth = dict.get_mut("802-3-ethernet").unwrap();
    eth.insert("accept-all-mac-addresses".to_string(), i32_val(1));

    let eth_typed = EthernetSettings::from_raw_dict(dict).expect("parse ok");
    assert_eq!(
        eth_typed.ethernet.accept_all_mac_addresses,
        BoolWithDefault::Yes
    );
    let out = eth_typed.to_owned_dict().expect("to_owned_dict ok");
    assert_eq!(
        out.get("802-3-ethernet")
            .unwrap()
            .get("accept-all-mac-addresses")
            .unwrap(),
        &i32_val(1)
    );
}

#[test]
fn ipv4_address_data_emits_with_aa_sv_signature() {
    let uuid = Uuid::new_v4();
    let dict = build_dict("home", uuid, b"Home", "manual", &[("10.0.0.1", 24)], &[]);

    let mut wifi = WiFiSettings::from_raw_dict(dict).expect("parse ok");
    wifi.ipv4
        .as_mut()
        .unwrap()
        .address_data
        .push(Ipv4AddressData::new(Ipv4Addr::new(10, 0, 0, 50), 24));

    let out = wifi.to_owned_dict().expect("to_owned_dict ok");
    let ipv4 = out.get("ipv4").unwrap();
    let addr_data = ipv4.get("address-data").unwrap();

    let sig = format!("{}", addr_data.value_signature());
    assert_eq!(sig, "aa{sv}", "expected aa{{sv}} signature");
}

#[test]
fn parses_finite_values_as_enums() {
    let uuid = Uuid::new_v4();
    let mut dict = build_dict("eduroam", uuid, b"eduroam", "auto", &[], &[]);

    dict.get_mut("connection")
        .unwrap()
        .insert("dns-over-tls".to_string(), i32_val(1));
    dict.get_mut("connection")
        .unwrap()
        .insert("metered".to_string(), i32_val(2));
    dict.get_mut("802-11-wireless")
        .unwrap()
        .insert("band".to_string(), str_val("a"));
    dict.get_mut("802-11-wireless")
        .unwrap()
        .insert("powersave".to_string(), u32_val(3));
    dict.get_mut("802-11-wireless")
        .unwrap()
        .insert("ap-isolation".to_string(), i32_val(1));

    dict.get_mut("ipv4")
        .unwrap()
        .insert("auto-route-ext-gw".to_string(), i32_val(0));
    dict.get_mut("ipv4")
        .unwrap()
        .insert("replace-local-rule".to_string(), i32_val(1));
    dict.get_mut("ipv4")
        .unwrap()
        .insert("routed-dns".to_string(), i32_val(0));

    dict.get_mut("ipv6")
        .unwrap()
        .insert("auto-route-ext-gw".to_string(), i32_val(1));
    dict.get_mut("ipv6")
        .unwrap()
        .insert("replace-local-rule".to_string(), i32_val(0));
    dict.get_mut("ipv6")
        .unwrap()
        .insert("routed-dns".to_string(), i32_val(1));
    let mut ipv6_address = HashMap::new();
    ipv6_address.insert("address", Value::from("2001:db8::10".to_string()));
    ipv6_address.insert("prefix", Value::from(64_u32));
    dict.get_mut("ipv6").unwrap().insert(
        "address-data".to_string(),
        OwnedValue::try_from(Value::from(vec![ipv6_address])).unwrap(),
    );
    let mut ipv6_route = HashMap::new();
    ipv6_route.insert("dest", Value::from("2001:db8:1::".to_string()));
    ipv6_route.insert("prefix", Value::from(64_u32));
    ipv6_route.insert("next-hop", Value::from("2001:db8::1".to_string()));
    dict.get_mut("ipv6").unwrap().insert(
        "route-data".to_string(),
        OwnedValue::try_from(Value::from(vec![ipv6_route])).unwrap(),
    );

    let mut security = HashMap::new();
    security.insert("key-mgmt".to_string(), str_val("wpa-eap"));
    security.insert("fils".to_string(), i32_val(2));
    dict.insert("802-11-wireless-security".to_string(), security);

    let wifi = WiFiSettings::from_raw_dict(dict).expect("parse ok");
    assert_eq!(wifi.connection.dns_over_tls, DnsOverTls::Opportunistic);
    assert_eq!(wifi.connection.metered, Metered::No);
    assert_eq!(wifi.wifi.band, Some(WirelessBand::Ghz5));
    assert_eq!(wifi.wifi.powersave, WirelessPowersave::Enable);
    assert_eq!(wifi.wifi.ap_isolation, BoolWithDefault::Yes);
    assert_eq!(
        wifi.ipv4.as_ref().unwrap().auto_route_ext_gw,
        Some(BoolWithDefault::No)
    );
    assert_eq!(
        wifi.ipv4.as_ref().unwrap().replace_local_rule,
        Some(BoolWithDefault::Yes)
    );
    assert_eq!(wifi.ipv4.as_ref().unwrap().routed_dns, BoolWithDefault::No);
    assert_eq!(
        wifi.ipv6.as_ref().unwrap().auto_route_ext_gw,
        Some(BoolWithDefault::Yes)
    );
    assert_eq!(
        wifi.ipv6.as_ref().unwrap().replace_local_rule,
        Some(BoolWithDefault::No)
    );
    assert_eq!(wifi.ipv6.as_ref().unwrap().routed_dns, BoolWithDefault::Yes);
    assert_eq!(wifi.ipv6.as_ref().unwrap().address_data.len(), 1);
    assert_eq!(wifi.ipv6.as_ref().unwrap().address_data[0].prefix, 64);
    assert_eq!(wifi.ipv6.as_ref().unwrap().route_data.len(), 1);
    assert_eq!(wifi.ipv6.as_ref().unwrap().route_data[0].prefix, 64);
    assert_eq!(
        wifi.wifi_security.as_ref().unwrap().fils,
        FilsMode::Optional
    );

    let out = wifi.to_owned_dict().expect("to_owned_dict ok");
    for (section, fields) in [
        (
            "ipv4",
            [
                ("auto-route-ext-gw", 0),
                ("replace-local-rule", 1),
                ("routed-dns", 0),
            ],
        ),
        (
            "ipv6",
            [
                ("auto-route-ext-gw", 1),
                ("replace-local-rule", 0),
                ("routed-dns", 1),
            ],
        ),
    ] {
        let values = out.get(section).unwrap();
        for (field, expected) in fields {
            assert_eq!(values.get(field).unwrap(), &i32_val(expected));
        }
    }
    assert_eq!(
        out.get("802-11-wireless")
            .unwrap()
            .get("ap-isolation")
            .unwrap(),
        &i32_val(1)
    );
    assert!(out.get("ipv6").unwrap().contains_key("address-data"));
    assert!(out.get("ipv6").unwrap().contains_key("route-data"));
}

#[test]
fn rejects_invalid_ip_prefixes() {
    let uuid = Uuid::new_v4();
    let mut dict = build_dict("invalid", uuid, b"invalid", "auto", &[], &[]);
    let mut address = HashMap::new();
    address.insert("address", Value::from("192.0.2.1".to_string()));
    address.insert("prefix", Value::from(33_u32));
    dict.get_mut("ipv4").unwrap().insert(
        "address-data".to_string(),
        OwnedValue::try_from(Value::from(vec![address])).unwrap(),
    );
    assert!(WiFiSettings::from_raw_dict(dict).is_err());
}

#[test]
fn ternary_values_round_trip_to_networkmanager_integers() {
    assert_eq!(i32::from(BoolWithDefault::Default), -1);
    assert_eq!(i32::from(BoolWithDefault::No), 0);
    assert_eq!(i32::from(BoolWithDefault::Yes), 1);
    assert_eq!(BoolWithDefault::from(-1), BoolWithDefault::Default);
    assert_eq!(BoolWithDefault::from(0), BoolWithDefault::No);
    assert_eq!(BoolWithDefault::from(1), BoolWithDefault::Yes);
    assert_eq!(BoolWithDefault::from(99), BoolWithDefault::Default);
}

#[test]
fn vlan_settings_parse_and_round_trip_typed_fields() {
    let uuid = Uuid::new_v4();
    let mut dict = build_dict("office-vlan", uuid, b"vlan", "auto", &[], &[]);
    let mut vlan = HashMap::new();
    vlan.insert("parent".to_string(), str_val("eth0"));
    vlan.insert("id".to_string(), u32_val(100));
    vlan.insert("flags".to_string(), u32_val(5));
    vlan.insert("protocol".to_string(), str_val("802.1Q"));
    vlan.insert(
        "ingress-priority-map".to_string(),
        string_array_val(&["0:0"]),
    );
    dict.insert("vlan".to_string(), vlan);

    let settings = VlanSettings::from_raw_dict(dict).expect("VLAN parse");
    assert_eq!(settings.vlan.parent.as_deref(), Some("eth0"));
    assert_eq!(settings.vlan.id, 100);
    assert_eq!(settings.vlan.flags, Some(5));
    assert_eq!(settings.vlan.protocol, Some(VlanProtocol::Dot1Q));
    assert_eq!(settings.vlan.ingress_priority_map, Some(vec!["0:0".into()]));

    let output = settings.to_owned_dict().expect("VLAN serialize");
    assert_eq!(output["vlan"]["id"], u32_val(100));
    assert_eq!(output["vlan"]["protocol"], str_val("802.1Q"));
}

#[test]
fn vpn_settings_parse_and_round_trip_typed_fields() {
    let uuid = Uuid::new_v4();
    let mut dict = build_dict("office-vpn", uuid, b"vpn", "auto", &[], &[]);
    let mut data = HashMap::new();
    data.insert("remote".to_string(), "vpn.example.com".to_string());
    data.insert("proto-tcp".to_string(), "yes".to_string());
    let mut secrets = HashMap::new();
    secrets.insert("password".to_string(), "secret".to_string());
    let mut vpn = HashMap::new();
    vpn.insert(
        "service-type".to_string(),
        str_val("org.freedesktop.NetworkManager.openvpn"),
    );
    vpn.insert("user-name".to_string(), str_val("alice"));
    vpn.insert("persistent".to_string(), bool_val(true));
    vpn.insert("timeout".to_string(), u32_val(30));
    vpn.insert(
        "data".to_string(),
        OwnedValue::try_from(Value::from(data)).unwrap(),
    );
    vpn.insert(
        "secrets".to_string(),
        OwnedValue::try_from(Value::from(secrets)).unwrap(),
    );
    dict.insert("vpn".to_string(), vpn);

    let settings = VpnSettings::from_raw_dict(dict).expect("VPN parse");
    assert_eq!(
        settings.vpn.service_type,
        "org.freedesktop.NetworkManager.openvpn"
    );
    assert_eq!(settings.vpn.user_name.as_deref(), Some("alice"));
    assert!(settings.vpn.persistent);
    assert_eq!(settings.vpn.timeout, 30);
    assert_eq!(settings.vpn.data["remote"], "vpn.example.com");
    assert_eq!(settings.vpn.secrets["password"], "secret");
    let openvpn = settings.openvpn_options().expect("OpenVPN options");
    assert_eq!(openvpn.remote.as_deref(), Some("vpn.example.com"));
    assert_eq!(openvpn.proto_tcp, Some(true));

    let output = settings.to_owned_dict().expect("VPN serialize");
    assert_eq!(output["vpn"]["timeout"], u32_val(30));
    assert_eq!(output["vpn"]["data"].value_signature(), "a{ss}");
    assert_eq!(output["vpn"]["secrets"].value_signature(), "a{ss}");
}

#[test]
fn wireguard_settings_parse_and_round_trip_peers() {
    let uuid = Uuid::new_v4();
    let mut dict = build_dict("office-wg", uuid, b"wg", "auto", &[], &[]);
    let mut peer: HashMap<&str, Value<'_>> = HashMap::new();
    peer.insert("public-key", Value::from("peer-public-key".to_string()));
    peer.insert(
        "allowed-ips",
        Value::from(vec!["10.0.0.0/24".to_string(), "::/0".to_string()]),
    );
    peer.insert("endpoint", Value::from("vpn.example.com:51820".to_string()));
    peer.insert("persistent-keepalive", Value::from(25_u32));
    let mut wireguard = HashMap::new();
    wireguard.insert("listen-port".to_string(), u32_val(51820));
    wireguard.insert("mtu".to_string(), u32_val(1420));
    wireguard.insert("fwmark".to_string(), u32_val(42));
    wireguard.insert("peer-routes".to_string(), bool_val(true));
    wireguard.insert("ip4-auto-default-route".to_string(), i32_val(1));
    wireguard.insert("ip6-auto-default-route".to_string(), i32_val(0));
    wireguard.insert("private-key".to_string(), str_val("private-key"));
    wireguard.insert("private-key-flags".to_string(), u32_val(1));
    wireguard.insert(
        "peers".to_string(),
        OwnedValue::try_from(Value::from(vec![peer])).unwrap(),
    );
    dict.insert("wireguard".to_string(), wireguard);

    let settings = WireGuardSettings::from_raw_dict(dict).expect("WireGuard parse");
    assert_eq!(settings.wireguard.listen_port, 51820);
    assert_eq!(settings.wireguard.mtu, 1420);
    assert_eq!(settings.wireguard.fwmark, 42);
    assert_eq!(
        settings.wireguard.ip4_auto_default_route,
        BoolWithDefault::Yes
    );
    assert_eq!(
        settings.wireguard.ip6_auto_default_route,
        BoolWithDefault::No
    );
    assert_eq!(settings.wireguard.peers.len(), 1);
    assert_eq!(settings.wireguard.peers[0].allowed_ips.len(), 2);
    assert_eq!(
        settings.wireguard.peers[0].endpoint.as_deref(),
        Some("vpn.example.com:51820")
    );

    let output = settings.to_owned_dict().expect("WireGuard serialize");
    assert_eq!(output["wireguard"]["listen-port"], u32_val(51820));
    assert_eq!(output["wireguard"]["peers"].value_signature(), "aa{sv}");
}

#[test]
fn editing_a_wireguard_peer_keeps_its_preshared_key_flags() {
    let mut wireguard =
        WireGuardSettings::from_raw_dict(fixtures::wireguard()).expect("wireguard loads");
    assert_eq!(wireguard.wireguard.peers[0].preshared_key_flags, Some(0));
    assert_eq!(wireguard.wireguard.peers[1].preshared_key_flags, None);

    wireguard.wireguard.peers[0].endpoint = Some("vpn.example.com:51821".into());
    let overlay = wireguard
        .to_patch()
        .expect("patch")
        .raw_overlay
        .expect("a peer changed");
    let peers = Vec::<HashMap<String, OwnedValue>>::try_from(
        overlay["wireguard"]["peers"].try_clone().unwrap(),
    )
    .expect("peers is aa{sv}");
    assert_eq!(peers[0]["endpoint"], str_val("vpn.example.com:51821"));
    assert_eq!(peers[0]["preshared-key-flags"], u32_val(0));
    assert!(!peers[1].contains_key("preshared-key-flags"));
}

#[test]
fn gsm_keys_networkmanager_leaves_out_read_as_its_defaults() {
    let gsm = GsmSettings::from_raw_dict(fixtures::gsm()).expect("gsm loads");
    assert_eq!(gsm.gsm.apn.as_deref(), Some("internet"));
    assert!(!gsm.gsm.auto_config);
    assert!(gsm.gsm.initial_eps_bearer_noauth);
}

#[test]
fn a_vlan_without_a_parent_or_an_id_loads() {
    let vlan = VlanSettings::from_raw_dict(fixtures::vlan_by_mac()).expect("vlan loads");
    assert_eq!(vlan.vlan.parent, None);
    assert_eq!(vlan.vlan.id, 0);
    assert_eq!(
        vlan.ethernet
            .as_ref()
            .expect("802-3-ethernet section")
            .mac_address
            .as_deref(),
        Some(&[0x00, 0x11, 0x22, 0x33, 0x44, 0x55][..])
    );

    let vlan = VlanSettings::from_raw_dict(fixtures::vlan()).expect("vlan loads");
    assert_eq!(vlan.vlan.parent.as_deref(), Some("eth0"));
    assert_eq!(vlan.vlan.id, 100);
    assert_eq!(vlan.vlan.protocol, Some(VlanProtocol::Dot1Ad));
}

#[test]
fn bridge_options_left_at_their_default_stay_unset() {
    let mut bridge = BridgeSettings::from_raw_dict(fixtures::bridge()).expect("bridge loads");
    assert_eq!(bridge.bridge.stp, Some(false));
    assert_eq!(bridge.bridge.priority, None);
    assert_eq!(bridge.bridge.ageing_time, None);

    let saved = bridge.to_owned_dict().expect("serializes");
    assert!(!saved["bridge"].contains_key("priority"));
    assert!(!saved["bridge"].contains_key("ageing-time"));

    bridge.bridge.priority = Some(100);
    let patch = bridge.to_patch().expect("patch");
    assert_eq!(
        patch.raw_overlay,
        Some(HashMap::from([(
            "bridge".to_string(),
            HashMap::from([("priority".to_string(), u32_val(100))]),
        )]))
    );
    assert!(patch.remove.is_empty(), "{:?}", patch.remove);
}

#[test]
fn bridge_vlans_load_as_ranges() {
    let vlan = |start: u16, end: u16, pvid: bool, untagged: bool| -> HashMap<&str, Value<'_>> {
        HashMap::from([
            ("vid-start", Value::from(start)),
            ("vid-end", Value::from(end)),
            ("pvid", Value::from(pvid)),
            ("untagged", Value::from(untagged)),
        ])
    };
    let vlans = OwnedValue::try_from(Value::from(vec![
        vlan(100, 200, false, true),
        vlan(10, 10, true, false),
    ]))
    .unwrap();
    let mut raw = fixtures::bridge();
    raw.get_mut("bridge")
        .unwrap()
        .insert("vlans".into(), vlans.try_clone().unwrap());

    let bridge = BridgeSettings::from_raw_dict(raw).expect("bridge loads");
    assert_eq!(
        bridge.bridge.vlans,
        [
            BridgeVlan {
                untagged: true,
                ..BridgeVlan::new(100, 200)
            },
            BridgeVlan {
                pvid: true,
                ..BridgeVlan::new(10, 10)
            },
        ]
    );
    assert_eq!(bridge.to_owned_dict().unwrap()["bridge"]["vlans"], vlans);
}

#[test]
fn bluetooth_settings_parse_and_round_trip_typed_fields() {
    let bdaddr = [0x00, 0x1a, 0x7d, 0xda, 0x71, 0x13];
    let mut settings =
        BluetoothSettings::from_raw_dict(fixtures::bluetooth()).expect("Bluetooth parse");
    assert_eq!(settings.bluetooth.bdaddr, bdaddr);
    assert_eq!(settings.bluetooth.bt_type, BluetoothType::PanU);

    settings.bluetooth = BluetoothSection::new(bdaddr, BluetoothType::PanU);
    let patch = settings.to_patch().expect("patch");
    assert!(patch.raw_overlay.is_none(), "{:?}", patch.raw_overlay);

    let output = settings.to_owned_dict().expect("Bluetooth serialize");
    assert_eq!(output["bluetooth"]["bdaddr"], bytes_val(&bdaddr));
    assert_eq!(output["bluetooth"]["type"], str_val("panu"));
}

#[test]
fn bond_settings_parse_and_round_trip_options() {
    let uuid = Uuid::new_v4();
    let mut dict = build_dict("bond0", uuid, b"bond", "auto", &[], &[]);
    let mut options = HashMap::new();
    options.insert("mode".to_string(), "802.3ad".to_string());
    options.insert("miimon".to_string(), "100".to_string());
    let mut bond = HashMap::new();
    bond.insert(
        "options".to_string(),
        OwnedValue::try_from(Value::from(options)).unwrap(),
    );
    dict.insert("bond".to_string(), bond);

    let settings = BondSettings::from_raw_dict(dict).expect("bond parse");
    assert_eq!(settings.bond.options["mode"], "802.3ad");
    let output = settings.to_owned_dict().expect("bond serialize");
    assert_eq!(output["bond"]["options"].value_signature(), "a{ss}");
}

#[test]
fn bridge_and_mobile_settings_use_typed_sections() {
    let uuid = Uuid::new_v4();
    let mut bridge = build_dict("bridge0", uuid, b"bridge", "auto", &[], &[]);
    bridge.insert("bridge".into(), HashMap::new());
    let bridge = BridgeSettings::from_raw_dict(bridge).expect("bridge parse");
    assert!(bridge.to_owned_dict().unwrap().contains_key("bridge"));

    let mut gsm = build_dict("gsm", Uuid::new_v4(), b"gsm", "auto", &[], &[]);
    gsm.insert("gsm".into(), HashMap::new());
    let gsm = GsmSettings::from_raw_dict(gsm).expect("gsm parse");
    assert_eq!(gsm.gsm.mtu, 0);

    let mut cdma = build_dict("cdma", Uuid::new_v4(), b"cdma", "auto", &[], &[]);
    cdma.insert("cdma".into(), HashMap::new());
    let cdma = CdmaSettings::from_raw_dict(cdma).expect("cdma parse");
    assert_eq!(cdma.cdma.mtu, 0);
}

// Mutation and round-trip behavior.
#[test]
fn public_mutations_survive_serialization() {
    let mut settings = WiFiSettings::from_raw_dict(build_dict(
        "wifi",
        Uuid::new_v4(),
        b"wifi",
        "auto",
        &[],
        &[],
    ))
    .unwrap();
    settings.connection.autoconnect = true;
    settings.ipv4.as_mut().unwrap().method = IpMethod::Manual;
    settings
        .ipv4
        .as_mut()
        .unwrap()
        .address_data
        .push(Ipv4AddressData::new(Ipv4Addr::new(198, 51, 100, 10), 24));
    let output = settings.to_owned_dict().unwrap();
    assert_eq!(output["connection"]["autoconnect"], bool_val(true));
    assert_eq!(output["ipv4"]["method"], str_val("manual"));
    assert!(output["ipv4"].contains_key("address-data"));
}

#[test]
fn parse_serialize_parse_preserves_core_fields() {
    let original = build_dict(
        "wifi",
        Uuid::new_v4(),
        b"round-trip",
        "auto",
        &[("192.0.2.20", 24)],
        &["1.1.1.1"],
    );
    let first = WiFiSettings::from_raw_dict(original).unwrap();
    let serialized = first.to_owned_dict().unwrap();
    let second = WiFiSettings::from_raw_dict(serialized).unwrap();
    assert_eq!(second.wifi.ssid, b"round-trip");
    assert_eq!(second.ipv4.as_ref().unwrap().address_data.len(), 1);
    assert_eq!(second.ipv4.as_ref().unwrap().dns_data, vec!["1.1.1.1"]);
}

#[test]
fn static_routes_load_with_their_destination() {
    let wired =
        EthernetSettings::from_raw_dict(fixtures::ethernet_static()).expect("static profile");

    let ipv4 = wired.ipv4.as_ref().expect("ipv4 section");
    assert_eq!(ipv4.route_data.len(), 2);
    assert_eq!(ipv4.route_data[0].dest, Ipv4Addr::new(198, 51, 100, 0));
    assert_eq!(ipv4.route_data[0].prefix, 24);
    assert_eq!(
        ipv4.route_data[0].next_hop,
        Some(Ipv4Addr::new(192, 0, 2, 254))
    );
    assert_eq!(ipv4.route_data[1].dest, Ipv4Addr::new(203, 0, 113, 0));
    assert_eq!(ipv4.route_data[1].next_hop, None);

    let ipv6 = wired.ipv6.as_ref().expect("ipv6 section");
    assert_eq!(ipv6.route_data.len(), 1);
    assert_eq!(ipv6.route_data[0].dest.to_string(), "2001:db8:1::");
    assert_eq!(ipv6.route_data[0].prefix, 64);

    let saved = wired.to_owned_dict().expect("serializes");
    for (section, dest) in [("ipv4", "198.51.100.0"), ("ipv6", "2001:db8:1::")] {
        let routes = Vec::<HashMap<String, OwnedValue>>::try_from(
            saved[section]["route-data"].try_clone().unwrap(),
        )
        .expect("route-data is aa{sv}");
        assert_eq!(routes[0]["dest"], str_val(dest), "{section}");
        assert!(!routes[0].contains_key("address"), "{section}");
    }
}

#[test]
fn static_routes_keep_their_metric() {
    let wired =
        EthernetSettings::from_raw_dict(fixtures::ethernet_static()).expect("static profile");
    let ipv4 = wired.ipv4.clone().expect("ipv4 section");
    let ipv6 = wired.ipv6.as_ref().expect("ipv6 section");

    assert_eq!(ipv4.route_data[0].metric, Some(150));
    assert_eq!(ipv4.route_data[1].metric, None);
    assert_eq!(ipv6.route_data[0].metric, Some(42));

    let saved = wired.to_owned_dict().expect("serializes");
    let routes = Vec::<HashMap<String, OwnedValue>>::try_from(
        saved["ipv4"]["route-data"].try_clone().unwrap(),
    )
    .expect("route-data is aa{sv}");
    assert_eq!(routes[0]["metric"], u32_val(150));
    assert!(!routes[1].contains_key("metric"));

    let decoded = crate::IpSettings::from(ipv4);
    assert_eq!(decoded.routes[0].metric, Some(150));
    assert_eq!(IpV4Section::from(decoded).route_data[0].metric, Some(150));
}

#[test]
fn editing_a_route_keeps_the_attributes_it_was_loaded_with() {
    let mut wired =
        EthernetSettings::from_raw_dict(fixtures::ethernet_static()).expect("static profile");
    wired.ipv4.as_mut().expect("ipv4 section").route_data[0].next_hop =
        Some(Ipv4Addr::new(192, 0, 2, 1));

    let patch = wired.to_patch().expect("patch");
    let overlay = patch.raw_overlay.expect("the route changed");
    assert_eq!(
        overlay["ipv4"].keys().collect::<Vec<_>>(),
        ["route-data"],
        "only the routes were touched"
    );
    let routes = Vec::<HashMap<String, OwnedValue>>::try_from(
        overlay["ipv4"]["route-data"].try_clone().unwrap(),
    )
    .expect("route-data is aa{sv}");
    assert_eq!(routes[0]["next-hop"], str_val("192.0.2.1"));
    assert_eq!(routes[0]["metric"], u32_val(150));
    assert_eq!(routes[0]["table"], u32_val(100));
    assert_eq!(routes[0]["onlink"], bool_val(true));
}

#[test]
fn editing_an_address_keeps_its_label() {
    let mut wired =
        EthernetSettings::from_raw_dict(fixtures::ethernet_static()).expect("static profile");
    wired.ipv4.as_mut().expect("ipv4 section").address_data[0].prefix = 25;

    let patch = wired.to_patch().expect("patch");
    let overlay = patch.raw_overlay.expect("the address changed");
    let addresses = Vec::<HashMap<String, OwnedValue>>::try_from(
        overlay["ipv4"]["address-data"].try_clone().unwrap(),
    )
    .expect("address-data is aa{sv}");
    assert_eq!(addresses[0]["prefix"], u32_val(25));
    assert_eq!(addresses[0]["label"], str_val("eth0:1"));
    assert!(!addresses[1].contains_key("label"));
}

#[test]
fn an_ssid_that_is_not_utf8_loads() {
    let ssid = b"Corp\xff\xfeNet";
    let mut raw = fixtures::wifi_psk();
    raw.get_mut("802-11-wireless").unwrap().insert(
        "ssid".into(),
        OwnedValue::try_from(Value::from(ssid.to_vec())).unwrap(),
    );

    let wifi = WiFiSettings::from_raw_dict(raw).expect("wifi loads");
    assert_eq!(wifi.wifi.ssid, ssid);
    assert_eq!(wifi.wifi.ssid_lossy(), "Corp\u{fffd}\u{fffd}Net");
    assert_eq!(
        wifi.to_owned_dict().unwrap()["802-11-wireless"]["ssid"],
        OwnedValue::try_from(Value::from(ssid.to_vec())).unwrap()
    );
}

#[test]
fn enterprise_wifi_loads_with_its_certificates_and_key() {
    let wifi = WiFiSettings::from_raw_dict(fixtures::wifi_enterprise()).expect("wifi loads");
    let ieee = wifi.ieee_auth.as_ref().expect("802-1x section");

    assert_eq!(
        ieee.ca_cert,
        Some(IeeeAuthCert::Path("/etc/ssl/certs/ca.pem".into()))
    );
    assert_eq!(
        ieee.client_cert,
        Some(IeeeAuthCert::Pkcs11(
            "pkcs11:token=corp;object=client".into()
        ))
    );
    assert_eq!(
        ieee.private_key,
        Some(IeeeAuthCert::Path("/etc/ssl/private/client.key".into()))
    );
    assert_eq!(ieee.phase2_private_key, None);

    let saved = wifi.to_owned_dict().expect("serializes");
    assert_eq!(
        saved["802-1x"]["ca-cert"],
        bytes_val(b"file:///etc/ssl/certs/ca.pem\0")
    );
    assert_eq!(
        saved["802-1x"]["private-key"],
        bytes_val(b"file:///etc/ssl/private/client.key\0")
    );
}

#[test]
fn inner_eap_methods_have_their_own_variants() {
    let wifi = WiFiSettings::from_raw_dict(fixtures::wifi_enterprise()).expect("wifi loads");
    let ieee = wifi.ieee_auth.as_ref().expect("802-1x section");

    assert_eq!(ieee.eap, [IeeeAuthEap::Tls]);
    assert_eq!(ieee.phase2_auth, Some(IeeeAuthPhaseTwoAuth::Gtc));
    assert_eq!(ieee.phase2_autheap, Some(IeeeAuthPhaseTwoAutheap::MschapV2));
}

#[test]
fn an_802_1x_section_without_an_identity_loads() {
    let mut raw = fixtures::wifi_enterprise();
    raw.get_mut("802-1x").unwrap().remove("identity");

    let wifi = WiFiSettings::from_raw_dict(raw).expect("wifi loads");
    assert_eq!(wifi.ieee_auth.as_ref().unwrap().identity, None);

    let wifi = WiFiSettings::from_raw_dict(fixtures::wifi_enterprise()).expect("wifi loads");
    assert_eq!(
        wifi.ieee_auth.as_ref().unwrap().identity.as_deref(),
        Some("user@example.com")
    );
}

#[test]
fn wifi_mac_addresses_are_raw_bytes() {
    let bssid = [0x00, 0x11, 0x22, 0x33, 0x44, 0x55];
    let mac = [0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb];
    let cloned = [0x02, 0x00, 0x00, 0x00, 0x00, 0x01];
    let mut raw = fixtures::wifi_psk();
    let wireless = raw.get_mut("802-11-wireless").unwrap();
    wireless.insert("bssid".into(), bytes_val(&bssid));
    wireless.insert("mac-address".into(), bytes_val(&mac));
    wireless.insert("cloned-mac-address".into(), bytes_val(&cloned));
    wireless.insert("assigned-mac-address".into(), str_val("02:00:00:00:00:01"));

    let wifi = WiFiSettings::from_raw_dict(raw).expect("wifi loads");
    assert_eq!(wifi.wifi.bssid.as_deref(), Some(&bssid[..]));
    assert_eq!(wifi.wifi.mac_address.as_deref(), Some(&mac[..]));
    assert_eq!(wifi.wifi.cloned_mac_address.as_deref(), Some(&cloned[..]));
    assert_eq!(
        wifi.wifi.assigned_mac_address.as_deref(),
        Some("02:00:00:00:00:01")
    );

    let saved = wifi.to_owned_dict().expect("serializes");
    assert_eq!(saved["802-11-wireless"]["bssid"], bytes_val(&bssid));
    assert_eq!(saved["802-11-wireless"]["mac-address"], bytes_val(&mac));
    assert_eq!(
        saved["802-11-wireless"]["cloned-mac-address"],
        bytes_val(&cloned)
    );
}

#[test]
fn ethernet_mac_addresses_are_raw_bytes() {
    let mac = [0x00, 0x11, 0x22, 0x33, 0x44, 0x55];
    let cloned = [0x02, 0x00, 0x00, 0x00, 0xaa, 0xff];
    let mut raw = fixtures::ethernet_static();
    let ethernet = raw.get_mut("802-3-ethernet").unwrap();
    ethernet.insert("mac-address".into(), bytes_val(&mac));
    ethernet.insert("cloned-mac-address".into(), bytes_val(&cloned));
    ethernet.insert("assigned-mac-address".into(), str_val("02:00:00:00:AA:FF"));

    let wired = EthernetSettings::from_raw_dict(raw).expect("ethernet loads");
    assert_eq!(wired.ethernet.mac_address.as_deref(), Some(&mac[..]));
    assert_eq!(
        wired.ethernet.cloned_mac_address.as_deref(),
        Some(&cloned[..])
    );

    let saved = wired.to_owned_dict().expect("serializes");
    assert_eq!(saved["802-3-ethernet"]["mac-address"], bytes_val(&mac));
    assert_eq!(
        saved["802-3-ethernet"]["cloned-mac-address"],
        bytes_val(&cloned)
    );
}

#[test]
fn wps_method_keeps_combined_flags() {
    let mut raw = fixtures::wifi_psk();
    raw.get_mut("802-11-wireless-security")
        .unwrap()
        .insert("wps-method".into(), u32_val(0x2 | 0x4));

    let wifi = WiFiSettings::from_raw_dict(raw).expect("wifi loads");
    assert_eq!(wifi.wifi_security.as_ref().unwrap().wps_method, 6);
    assert_eq!(
        wifi.to_owned_dict().unwrap()["802-11-wireless-security"]["wps-method"],
        u32_val(6)
    );
}

#[test]
fn a_wifi_profile_without_a_mode_loads() {
    let mut raw = fixtures::wifi_psk();
    raw.get_mut("802-11-wireless").unwrap().remove("mode");

    let wifi = WiFiSettings::from_raw_dict(raw).expect("wifi loads");
    assert_eq!(wifi.wifi.mode, None);
    assert!(!wifi.to_owned_dict().unwrap()["802-11-wireless"].contains_key("mode"));

    let wifi = WiFiSettings::from_raw_dict(fixtures::wifi_psk()).expect("wifi loads");
    assert_eq!(wifi.wifi.mode, Some(WirelessMode::Infrastructure));
}

#[test]
fn dns_options_with_a_value_or_an_underscore_load() {
    let wired =
        EthernetSettings::from_raw_dict(fixtures::ethernet_static()).expect("static profile");
    assert_eq!(
        wired.ipv4.as_ref().expect("ipv4 section").dns_options,
        ["ndots:2", "_no-add-edns0"]
    );
    assert_eq!(
        wired.ipv6.as_ref().expect("ipv6 section").dns_options,
        ["ndots:2", "_no-add-trust-ad"]
    );
}

#[test]
fn routing_rules_load_with_the_keys_networkmanager_sends() {
    let mut wired =
        EthernetSettings::from_raw_dict(fixtures::ethernet_static()).expect("static profile");
    let ipv4 = wired.ipv4.as_mut().expect("ipv4 section");

    let rule = &ipv4.routing_rules[0];
    assert_eq!(rule.priority, Some(100));
    assert_eq!(rule.ipproto, Some(6));
    assert_eq!(rule.dport_start, Some(443));
    assert_eq!(rule.dport_end, None);
    assert_eq!(rule.suppress_prefixlength, Some(0));
    assert_eq!(rule.uid_range_start, Some(1000));
    assert_eq!(rule.uid_range_end, Some(2000));
    assert_eq!(ipv4.routing_rules[1].action, Some(6));

    ipv4.routing_rules[0].priority = Some(101);
    let overlay = wired
        .to_patch()
        .expect("patch")
        .raw_overlay
        .expect("the rule changed");
    let rules = Vec::<HashMap<String, OwnedValue>>::try_from(
        overlay["ipv4"]["routing-rules"].try_clone().unwrap(),
    )
    .expect("routing-rules is aa{sv}");
    assert_eq!(rules[0]["priority"], u32_val(101));
    assert_eq!(rules[0]["ipproto"], OwnedValue::from(6u8));
    assert_eq!(rules[0]["suppress-prefixlength"], i32_val(0));
    assert_eq!(rules[0]["uid-range-start"], u32_val(1000));
    assert_eq!(rules[0]["uid-range-end"], u32_val(2000));
}

#[test]
fn editing_a_routing_rule_keeps_attributes_it_has_no_field_for() {
    let mut raw = fixtures::ethernet_static();
    let rule: HashMap<&str, Value<'_>> = HashMap::from([
        ("family", Value::from(2i32)),
        ("priority", Value::from(10u32)),
        ("from-a-newer-daemon", Value::from(7u32)),
    ]);
    raw.get_mut("ipv4").unwrap().insert(
        "routing-rules".into(),
        OwnedValue::try_from(Value::from(vec![rule])).unwrap(),
    );

    let mut wired = EthernetSettings::from_raw_dict(raw).expect("static profile");
    wired.ipv4.as_mut().expect("ipv4 section").routing_rules[0].priority = Some(11);

    let overlay = wired
        .to_patch()
        .expect("patch")
        .raw_overlay
        .expect("the rule changed");
    let rules = Vec::<HashMap<String, OwnedValue>>::try_from(
        overlay["ipv4"]["routing-rules"].try_clone().unwrap(),
    )
    .expect("routing-rules is aa{sv}");
    assert_eq!(rules[0]["priority"], u32_val(11));
    assert_eq!(rules[0]["from-a-newer-daemon"], u32_val(7));
}

// Secrets in debug output.
fn assert_debug_redacts<T: std::fmt::Debug>(value: &T, secrets: &[&str]) {
    let output = format!("{value:?}");
    assert!(
        output.contains("[REDACTED]"),
        "debug output did not mark redacted fields: {output}"
    );
    for secret in secrets {
        assert!(
            !output.contains(secret),
            "debug output exposed secret {secret:?}: {output}"
        );
    }
}

#[test]
fn debug_output_redacts_wifi_keys() {
    let mut raw = fixtures::wifi_psk();
    let security = raw.get_mut("802-11-wireless-security").unwrap();
    security.insert("psk".into(), str_val("hunter2-psk"));
    security.insert("wep-key0".into(), str_val("wep-key-zero"));
    security.insert("leap-password".into(), str_val("leap-secret"));

    let wifi = WiFiSettings::from_raw_dict(raw).expect("wifi loads");
    assert_debug_redacts(&wifi, &["hunter2-psk", "wep-key-zero", "leap-secret"]);
}

#[test]
fn debug_output_redacts_802_1x_secrets() {
    let mut raw = fixtures::wifi_enterprise();
    let ieee = raw.get_mut("802-1x").unwrap();
    ieee.insert("password".into(), str_val("eap-password"));
    ieee.insert("password-raw".into(), bytes_val(b"raw-password"));
    ieee.insert("private-key-password".into(), str_val("key-password"));
    ieee.insert(
        "phase2-private-key-password".into(),
        str_val("inner-key-password"),
    );
    ieee.insert("ca-cert-password".into(), str_val("ca-password"));
    ieee.insert("client-cert-password".into(), str_val("client-password"));
    ieee.insert("pin".into(), str_val("987654"));
    ieee.insert(
        "private-key".into(),
        bytes_val(b"-----BEGIN PRIVATE KEY-----"),
    );

    let wifi = WiFiSettings::from_raw_dict(raw).expect("wifi loads");
    assert_debug_redacts(
        &wifi,
        &[
            "eap-password",
            &format!("{:?}", b"raw-password"),
            "key-password",
            "inner-key-password",
            "ca-password",
            "client-password",
            "987654",
            &format!("{:?}", b"-----BEGIN PRIVATE KEY-----"),
        ],
    );
}

#[test]
fn debug_output_redacts_wireguard_keys() {
    let private_key = "YBk6X3pP8KjKz7+HFWzVHNqL3qTZq8hX9VxFQJ4zVmM=";
    let preshared_key = "FpCyhws9cxwWoV4xELtfJvjJN+zQVRPISllRWgeopVE=";
    let mut wireguard =
        WireGuardSettings::from_raw_dict(fixtures::wireguard()).expect("wireguard loads");
    wireguard.wireguard.private_key = Some(private_key.into());
    wireguard.wireguard.peers[0].preshared_key = Some(preshared_key.into());

    assert_debug_redacts(&wireguard, &[private_key, preshared_key]);
}

#[test]
fn debug_output_redacts_vpn_secrets() {
    let mut vpn = VpnSettings::from_raw_dict(fixtures::vpn_openvpn()).expect("vpn loads");
    vpn.vpn
        .secrets
        .insert("password".into(), "vpn-password".into());

    assert_debug_redacts(&vpn, &["vpn-password"]);
}

#[test]
fn debug_output_redacts_mobile_broadband_secrets() {
    let mut gsm = GsmSettings::from_raw_dict(fixtures::gsm()).expect("gsm loads");
    gsm.gsm.password = Some("gsm-password".into());
    gsm.gsm.pin = Some("4321".into());
    gsm.gsm.initial_eps_bearer_password = Some("bearer-password".into());
    assert_debug_redacts(&gsm, &["gsm-password", "4321", "bearer-password"]);

    let mut cdma = CdmaSettings::from_raw_dict(fixtures::cdma()).expect("cdma loads");
    cdma.cdma.password = Some("cdma-password".into());
    assert_debug_redacts(&cdma, &["cdma-password"]);
}

// Patches.
fn assert_saves_unchanged<T: TypedSettings>(
    what: &str,
    raw: HashMap<String, HashMap<String, OwnedValue>>,
) {
    let profile = T::from_raw_dict(raw).unwrap_or_else(|e| panic!("{what} loads: {e}"));
    let patch = profile
        .to_patch()
        .unwrap_or_else(|e| panic!("{what} builds a patch: {e}"));
    assert!(
        patch.raw_overlay.is_none(),
        "{what}: {:?}",
        patch.raw_overlay
    );
    assert!(patch.remove.is_empty(), "{what}: {:?}", patch.remove);
}

#[test]
fn every_profile_type_saves_back_unchanged() {
    assert_saves_unchanged::<WiFiSettings>("wifi", fixtures::wifi_psk());
    assert_saves_unchanged::<WiFiSettings>("enterprise wifi", fixtures::wifi_enterprise());
    assert_saves_unchanged::<EthernetSettings>("ethernet", fixtures::ethernet());
    assert_saves_unchanged::<EthernetSettings>("static ethernet", fixtures::ethernet_static());
    assert_saves_unchanged::<EthernetSettings>("bridge port", fixtures::bridge_port());
    assert_saves_unchanged::<BridgeSettings>("bridge", fixtures::bridge());
    assert_saves_unchanged::<BondSettings>("bond", fixtures::bond());
    assert_saves_unchanged::<VlanSettings>("vlan", fixtures::vlan());
    assert_saves_unchanged::<VlanSettings>("vlan by mac", fixtures::vlan_by_mac());
    assert_saves_unchanged::<VpnSettings>("vpn", fixtures::vpn_openvpn());
    assert_saves_unchanged::<WireGuardSettings>("wireguard", fixtures::wireguard());
    assert_saves_unchanged::<BluetoothSettings>("bluetooth", fixtures::bluetooth());
    assert_saves_unchanged::<GsmSettings>("gsm", fixtures::gsm());
    assert_saves_unchanged::<CdmaSettings>("cdma", fixtures::cdma());
}

#[test]
fn a_patch_carries_only_the_keys_that_changed() {
    let mut wifi = WiFiSettings::from_raw_dict(fixtures::wifi_psk()).expect("wifi loads");
    wifi.connection.autoconnect = false;

    let patch = wifi.to_patch().expect("patch");
    assert_eq!(
        patch.raw_overlay,
        Some(HashMap::from([(
            "connection".to_string(),
            HashMap::from([("autoconnect".to_string(), bool_val(false))]),
        )]))
    );
    assert!(patch.remove.is_empty(), "{:?}", patch.remove);
}

#[test]
fn going_from_manual_to_auto_removes_the_static_keys() {
    let mut raw = fixtures::bridge();
    raw.get_mut("ipv4")
        .unwrap()
        .insert("gateway".into(), str_val("172.17.0.254"));
    let mut bridge = BridgeSettings::from_raw_dict(raw).expect("bridge loads");

    let ipv4 = bridge.ipv4.as_mut().expect("ipv4 section");
    ipv4.method = IpMethod::Auto;
    ipv4.address_data.clear();
    ipv4.gateway = None;

    let patch = bridge.to_patch().expect("patch");
    assert_eq!(
        patch.raw_overlay,
        Some(HashMap::from([(
            "ipv4".to_string(),
            HashMap::from([("method".to_string(), str_val("auto"))]),
        )]))
    );
    assert_eq!(
        patch.remove,
        vec![
            ("ipv4".to_string(), "address-data".to_string()),
            ("ipv4".to_string(), "gateway".to_string()),
        ]
    );
}

#[test]
fn dropping_an_optional_section_removes_it_from_the_profile() {
    let mut wifi = WiFiSettings::from_raw_dict(fixtures::wifi_psk()).expect("wifi loads");
    wifi.wifi_security = None;

    let patch = wifi.to_patch().expect("patch");
    assert!(patch.raw_overlay.is_none(), "{:?}", patch.raw_overlay);
    assert_eq!(
        patch.remove,
        vec![("802-11-wireless-security".to_string(), String::new())]
    );
}

#[test]
fn an_empty_string_is_saved_like_an_unset_field() {
    let mut wifi = WiFiSettings::from_raw_dict(fixtures::wifi_psk()).expect("wifi loads");
    wifi.connection.zone = Some(String::new());
    let patch = wifi.to_patch().expect("patch");
    assert!(patch.raw_overlay.is_none(), "{:?}", patch.raw_overlay);
    assert!(patch.remove.is_empty(), "{:?}", patch.remove);

    let mut raw = fixtures::wifi_psk();
    raw.get_mut("connection")
        .unwrap()
        .insert("zone".into(), str_val("home"));
    let mut wifi = WiFiSettings::from_raw_dict(raw).expect("wifi loads");
    wifi.connection.zone = Some(String::new());
    let patch = wifi.to_patch().expect("patch");
    assert!(patch.raw_overlay.is_none(), "{:?}", patch.raw_overlay);
    assert_eq!(
        patch.remove,
        vec![("connection".to_string(), "zone".to_string())]
    );
}

// Invalid input handling.
#[test]
fn parse_failures_surface_as_settings_parse_errors() {
    let mut dict = build_dict("wifi", Uuid::new_v4(), b"wifi", "auto", &[], &[]);
    dict.remove("802-11-wireless");

    match WiFiSettings::from_raw_dict(dict) {
        Err(ConnectionError::SettingsParse { field, .. }) => assert_eq!(field, "802-11-wireless"),
        other => panic!("expected SettingsParse, got {other:?}"),
    }
}

#[test]
fn missing_required_sections_are_rejected() {
    let mut dict = build_dict("wifi", Uuid::new_v4(), b"wifi", "auto", &[], &[]);
    dict.remove("connection");
    assert!(WiFiSettings::from_raw_dict(dict).is_err());
}

#[test]
fn port_profiles_load_without_ip_sections() {
    let port =
        EthernetSettings::from_raw_dict(fixtures::bridge_port()).expect("port profile loads");
    assert!(port.ipv4.is_none());
    assert!(port.ipv6.is_none());
    assert!(port.proxy.is_none());
    assert_eq!(port.connection.master.as_deref(), Some("br0"));

    let saved = port.to_owned_dict().expect("port profile serializes");
    assert!(!saved.contains_key("ipv4"));
    assert!(!saved.contains_key("ipv6"));
}

#[test]
fn unknown_enum_values_survive_a_round_trip() {
    let mut dict = build_dict("wifi", Uuid::new_v4(), b"wifi", "auto", &[], &[]);
    dict.get_mut("802-11-wireless")
        .unwrap()
        .insert("band".into(), str_val("60GHz"));
    dict.get_mut("connection")
        .unwrap()
        .insert("metered".into(), i32_val(7));

    let wifi = WiFiSettings::from_raw_dict(dict).expect("unknown values load");
    assert_eq!(wifi.wifi.band, Some(WirelessBand::Other("60GHz".into())));
    assert_eq!(wifi.connection.metered, Metered::Other(7));

    let output = wifi.to_owned_dict().unwrap();
    assert_eq!(output["802-11-wireless"]["band"], str_val("60GHz"));
    assert_eq!(output["connection"]["metered"], i32_val(7));
}

#[test]
fn link_local_uses_libnm_values() {
    for (wire, expected) in [
        (0, LinkLocal::Default),
        (1, LinkLocal::Auto),
        (2, LinkLocal::Disabled),
        (3, LinkLocal::Enabled),
        (4, LinkLocal::Fallback),
    ] {
        let mut dict = build_dict("wifi", Uuid::new_v4(), b"wifi", "auto", &[], &[]);
        dict.get_mut("ipv4")
            .unwrap()
            .insert("link-local".into(), i32_val(wire));

        let wifi = WiFiSettings::from_raw_dict(dict).expect("parse ok");
        assert_eq!(wifi.ipv4.as_ref().unwrap().link_local, expected);
        assert_eq!(
            wifi.to_owned_dict().unwrap()["ipv4"]["link-local"],
            i32_val(wire)
        );
    }
}

#[test]
fn ip6_privacy_outside_the_known_range_is_kept() {
    let mut dict = build_dict("wifi", Uuid::new_v4(), b"wifi", "auto", &[], &[]);
    dict.get_mut("ipv6")
        .unwrap()
        .insert("ip6-privacy".into(), i32_val(5));

    let wifi = WiFiSettings::from_raw_dict(dict).expect("parse ok");
    assert_eq!(
        wifi.ipv6.as_ref().unwrap().ip6_privacy,
        Some(Ip6Privacy::Other(5))
    );
    assert_eq!(
        wifi.to_owned_dict().unwrap()["ipv6"]["ip6-privacy"],
        i32_val(5)
    );
}

#[test]
fn unknown_ip_methods_become_other() {
    // NetworkManager method strings this crate does not recognise are kept
    // verbatim (as `IpMethod::Other`) so profiles remain forward-compatible,
    // rather than being rejected outright.
    let dict = build_dict("wifi", Uuid::new_v4(), b"wifi", "invalid", &[], &[]);
    let wifi = WiFiSettings::from_raw_dict(dict).expect("unknown method is preserved");
    assert_eq!(
        wifi.ipv4.as_ref().unwrap().method,
        IpMethod::Other("invalid".to_string())
    );
    assert_eq!(IpMethod::from("manual".to_string()), IpMethod::Manual);
}

#[test]
fn invalid_vlan_ids_are_rejected() {
    let mut dict = build_dict("vlan", Uuid::new_v4(), b"vlan", "auto", &[], &[]);
    dict.insert(
        "vlan".into(),
        std::collections::HashMap::from([
            ("parent".into(), str_val("eth0")),
            ("id".into(), u32_val(4095)),
        ]),
    );
    assert!(VlanSettings::from_raw_dict(dict).is_err());
}

#[test]
fn generic_vpn_requires_service_type() {
    let mut dict = build_dict("vpn", Uuid::new_v4(), b"vpn", "auto", &[], &[]);
    dict.insert("vpn".into(), std::collections::HashMap::new());
    assert!(VpnSettings::from_raw_dict(dict).is_err());
}

// D-Bus value signatures.
#[test]
fn nested_networkmanager_sections_have_expected_signatures() {
    let settings = WiFiSettings::from_raw_dict(build_dict(
        "wifi",
        Uuid::new_v4(),
        b"wifi",
        "auto",
        &[("192.0.2.10", 24)],
        &[],
    ))
    .unwrap();
    let output = settings.to_owned_dict().unwrap();
    assert_eq!(output["ipv4"]["address-data"].value_signature(), "aa{sv}");
    assert_eq!(output["802-11-wireless"]["ssid"].value_signature(), "ay");
}

#[test]
fn optional_sections_are_omitted_when_absent() {
    let settings = WiFiSettings::from_raw_dict(build_dict(
        "wifi",
        Uuid::new_v4(),
        b"wifi",
        "auto",
        &[],
        &[],
    ))
    .unwrap();
    let output = settings.to_owned_dict().unwrap();
    assert!(!output.contains_key("802-11-wireless-security"));
    assert!(!output.contains_key("802-1x"));
}

#[test]
fn string_values_keep_string_signatures() {
    let value = OwnedValue::try_from(Value::from("example".to_string())).unwrap();
    assert_eq!(value.value_signature(), "s");
    assert_eq!(value, str_val("example"));
}
