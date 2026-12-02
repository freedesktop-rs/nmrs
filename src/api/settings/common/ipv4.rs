use std::{collections::HashMap, fmt::Display, net::Ipv4Addr, str::FromStr};

use zbus::zvariant::{Array, Dict, OwnedValue, Value};

use crate::ConnectionError;
use crate::api::settings::error::SettingsError;
use crate::api::settings::profile::{unmodeled_attributes, with_attributes};
use crate::{IpAddress, IpRoute, IpSettings};

use super::{BoolWithDefault, IpMethod, parse_dns_v4};

/// Editable NetworkManager IPv4 settings.
#[non_exhaustive]
#[derive(Debug, Clone)]
pub struct IpV4Section {
    /// The NetworkManager `ipv4.address-data` property.
    pub address_data: Vec<Ipv4AddressData>,
    /// The NetworkManager `ipv4.auto-route-ext-gw` property.
    pub auto_route_ext_gw: Option<BoolWithDefault>,
    /// The NetworkManager `ipv4.dad-timeout` property.
    pub dad_timeout: i32,
    /// The NetworkManager `ipv4.dhcp-client-id` property.
    pub dhcp_client_id: Option<String>,
    /// The NetworkManager `ipv4.dhcp-dscp` property.
    pub dhcp_dscp: Option<DhcpDscp>,
    /// The NetworkManager `ipv4.dhcp-fqdn` property.
    pub dhcp_fqdn: Option<String>,
    /// The NetworkManager `ipv4.dhcp-hostname` property.
    pub dhcp_hostname: Option<String>,
    /// The NetworkManager `ipv4.dhcp-hostname-flags` property.
    pub dhcp_hostname_flags: u32,
    /// The NetworkManager `ipv4.dhcp-iaid` property.
    pub dhcp_iaid: Option<String>,
    /// The NetworkManager `ipv4.dhcp-ipv6-only-preferred` property.
    pub dhcp_ipv6_only_preferred: BoolWithDefault,
    /// The NetworkManager `ipv4.dhcp-reject-servers` property.
    pub dhcp_reject_servers: Vec<String>,
    /// The NetworkManager `ipv4.dhcp-send-hostname-v2` property.
    pub dhcp_send_hostname_v2: BoolWithDefault,
    /// The NetworkManager `ipv4.dhcp-send-release` property.
    pub dhcp_send_release: BoolWithDefault,
    /// The NetworkManager `ipv4.dhcp-timeout` property.
    pub dhcp_timeout: i32,
    /// The NetworkManager `ipv4.dhcp-vendor-class-identifier` property.
    pub dhcp_vendor_class_identifier: Option<String>,
    /// The NetworkManager `ipv4.dns-data` property.
    pub dns_data: Vec<String>,
    // TODO: Do a proper enum
    /// The NetworkManager `ipv4.dns-options` property.
    pub dns_options: Vec<String>,
    /// The NetworkManager `ipv4.dns-priority` property.
    pub dns_priority: i32,
    /// The NetworkManager `ipv4.dns-search` property.
    pub dns_search: Vec<String>,
    /// The NetworkManager `ipv4.forwarding` property.
    pub forwarding: Forwarding,
    /// The NetworkManager `ipv4.ignore-auto-dns` property.
    pub ignore_auto_dns: bool,
    /// The NetworkManager `ipv4.ignore-auto-routes` property.
    pub ignore_auto_routes: bool,
    /// The NetworkManager `ipv4.link-local` property.
    pub link_local: LinkLocal,
    /// The NetworkManager `ipv4.may-fail` property.
    pub may_fail: bool,
    /// The NetworkManager `ipv4.method` property.
    pub method: IpMethod,
    /// The NetworkManager `ipv4.never-default` property.
    pub never_default: bool,
    /// The NetworkManager `ipv4.replace-local-rule` property.
    pub replace_local_rule: Option<BoolWithDefault>,
    /// The NetworkManager `ipv4.required-timeout` property.
    pub required_timeout: i32,
    /// The NetworkManager `ipv4.route-data` property.
    pub route_data: Vec<Ipv4RouteData>,
    /// The NetworkManager `ipv4.route-metric` property.
    pub route_metric: i64,
    /// The NetworkManager `ipv4.route-table` property.
    pub route_table: u32,
    /// The NetworkManager `ipv4.routed-dns` property.
    pub routed_dns: BoolWithDefault,
    // pub routing_rules:
    /// The NetworkManager `ipv4.shared-dhcp-lease-time` property.
    pub shared_dhcp_lease_time: i32,
    /// The NetworkManager `ipv4.shared-dhcp-range` property.
    pub shared_dhcp_range: Option<SharedDhcpRangeV4>,
    /// The NetworkManager `ipv4.gateway` property.
    pub gateway: Option<String>,
    /// The NetworkManager `ipv4.routing-rules` property.
    pub routing_rules: Vec<Ipv4RoutingRule>,
}

impl IpV4Section {
    pub(crate) fn validate(&self) -> Result<(), SettingsError> {
        for address in &self.address_data {
            if address.prefix > 32 {
                return Err(SettingsError::FromStrError(
                    address.prefix.to_string(),
                    "IPv4 prefix (0..=32)",
                ));
            }
        }
        for route in &self.route_data {
            if route.prefix > 32 {
                return Err(SettingsError::FromStrError(
                    route.prefix.to_string(),
                    "IPv4 route prefix (0..=32)",
                ));
            }
        }
        Ok(())
    }
}

impl From<IpV4Section> for HashMap<&str, Value<'_>> {
    fn from(value: IpV4Section) -> Self {
        let mut ipv4 = HashMap::new();

        if !value.address_data.is_empty() {
            let addresses: Vec<HashMap<String, Value<'static>>> =
                value.address_data.iter().map(|a| a.to_dict()).collect();
            insert_value!(ipv4, "address-data", addresses);
        }

        insert_opt!(
            ipv4,
            "auto-route-ext-gw",
            value.auto_route_ext_gw.map(i32::from)
        );

        insert_value!(ipv4, "dad-timeout", value.dad_timeout);
        insert_value!(ipv4, "dns-priority", value.dns_priority);

        insert_opt!(ipv4, "dhcp-client-id", value.dhcp_client_id);
        insert_opt!(ipv4, "dhcp-dscp", value.dhcp_dscp.map(|v| v.to_string()));
        insert_opt!(ipv4, "dhcp-fqdn", value.dhcp_fqdn);
        insert_opt!(ipv4, "dhcp-hostname", value.dhcp_hostname);
        insert_value!(ipv4, "dhcp-hostname-flags", value.dhcp_hostname_flags);
        insert_opt!(ipv4, "dhcp-iaid", value.dhcp_iaid);

        insert_value!(
            ipv4,
            "dhcp-ipv6-only-preferred",
            i32::from(value.dhcp_ipv6_only_preferred)
        );

        if !value.dhcp_reject_servers.is_empty() {
            insert_value!(ipv4, "dhcp-reject-servers", value.dhcp_reject_servers);
        }

        insert_value!(
            ipv4,
            "dhcp-send-hostname-v2",
            i32::from(value.dhcp_send_hostname_v2)
        );
        insert_value!(
            ipv4,
            "dhcp-send-release",
            i32::from(value.dhcp_send_release)
        );

        insert_value!(ipv4, "dhcp-timeout", value.dhcp_timeout);

        insert_opt!(
            ipv4,
            "dhcp-vendor-class-identifier",
            value.dhcp_vendor_class_identifier
        );

        if !value.dns_data.is_empty() {
            insert_value!(ipv4, "dns-data", value.dns_data);
        }

        if !value.dns_options.is_empty() {
            insert_value!(ipv4, "dns-options", value.dns_options);
        }

        if !value.dns_search.is_empty() {
            insert_value!(ipv4, "dns-search", value.dns_search);
        }

        insert_value!(ipv4, "forwarding", i32::from(value.forwarding));
        insert_value!(ipv4, "ignore-auto-dns", value.ignore_auto_dns);
        insert_value!(ipv4, "ignore-auto-routes", value.ignore_auto_routes);
        insert_value!(ipv4, "link-local", i32::from(value.link_local));
        insert_value!(ipv4, "may-fail", value.may_fail);
        insert_value!(ipv4, "method", value.method.to_string());
        insert_value!(ipv4, "never-default", value.never_default);
        insert_opt!(
            ipv4,
            "replace-local-rule",
            value.replace_local_rule.map(i32::from)
        );

        insert_value!(ipv4, "required-timeout", value.required_timeout);

        if !value.route_data.is_empty() {
            let routes: Vec<HashMap<String, Value<'static>>> =
                value.route_data.iter().map(|r| r.to_dict()).collect();
            insert_value!(ipv4, "route-data", routes);
        }

        insert_value!(ipv4, "route-metric", value.route_metric);
        insert_value!(ipv4, "route-table", value.route_table);
        insert_value!(ipv4, "routed-dns", i32::from(value.routed_dns));
        insert_value!(ipv4, "shared-dhcp-lease-time", value.shared_dhcp_lease_time);

        insert_opt!(
            ipv4,
            "shared-dhcp-range",
            value.shared_dhcp_range.map(|range| range.to_string())
        );
        insert_opt!(ipv4, "gateway", value.gateway);

        if !value.routing_rules.is_empty() {
            let rules: Vec<HashMap<String, Value<'static>>> = value
                .routing_rules
                .into_iter()
                .map(Ipv4RoutingRule::into_dict)
                .collect();
            insert_value!(ipv4, "routing-rules", rules);
        }

        ipv4
    }
}

impl TryFrom<&HashMap<String, OwnedValue>> for IpV4Section {
    type Error = ConnectionError;

    fn try_from(value: &HashMap<String, OwnedValue>) -> Result<Self, Self::Error> {
        let address_data = match value.get("address-data") {
            Some(v) => {
                let arr = v
                    .downcast_ref::<Array<'_>>()
                    .map_err(|_| SettingsError::FailedDowncast(("address-data", "Array")))?;
                let mut out = Vec::new();
                for entry in arr.iter() {
                    let dict = entry
                        .downcast_ref::<Dict<'_, '_>>()
                        .map_err(|_| SettingsError::FailedDowncast(("address-data", "Dict")))?;
                    out.push(Ipv4AddressData::from_dict(dict)?);
                }
                out
            }
            None => Vec::new(),
        };

        let route_data = match value.get("route-data") {
            Some(v) => {
                let arr = v
                    .downcast_ref::<Array<'_>>()
                    .map_err(|_| SettingsError::FailedDowncast(("route-data", "Array")))?;
                let mut out = Vec::new();
                for entry in arr.iter() {
                    let dict = entry
                        .downcast_ref::<Dict<'_, '_>>()
                        .map_err(|_| SettingsError::FailedDowncast(("route-data", "Dict")))?;
                    out.push(Ipv4RouteData::from_dict(dict)?);
                }
                out
            }
            None => Vec::new(),
        };

        let shared_dhcp_range_str = extract_optional_field!(value, "shared-dhcp-range", String)?;

        let shared_dhcp_range = match shared_dhcp_range_str {
            Some(s) => Some(SharedDhcpRangeV4::from_str(&s)?),
            None => None,
        };

        let dhcp_dscp_str = extract_optional_field!(value, "dhcp-dscp", String)?;
        let mut dhcp_dscp = None;

        if let Some(s) = dhcp_dscp_str {
            dhcp_dscp = Some(DhcpDscp::from(s));
        }

        let forwarding_int = extract_field!(value, "forwarding", i32).unwrap_or(-1);
        let forwarding = Forwarding::from(forwarding_int);

        Ok(IpV4Section {
            address_data,
            auto_route_ext_gw: extract_optional_field!(value, "auto-route-ext-gw", i32)?
                .map(BoolWithDefault::from),
            dad_timeout: extract_field!(value, "dad-timeout", i32).unwrap_or(-1),
            dhcp_client_id: extract_optional_field!(value, "dhcp-client-id", String)?,
            dhcp_dscp,
            dhcp_fqdn: extract_optional_field!(value, "dhcp-fqdn", String)?,
            dhcp_hostname: extract_optional_field!(value, "dhcp-hostname", String)?,
            dhcp_hostname_flags: extract_field!(value, "dhcp-hostname-flags", u32).unwrap_or(0),
            dhcp_iaid: extract_optional_field!(value, "dhcp-iaid", String)?,
            dhcp_ipv6_only_preferred: BoolWithDefault::from(
                extract_field!(value, "dhcp-ipv6-only-preferred", i32).unwrap_or(-1),
            ),
            dhcp_reject_servers: extract_vec_field_or_default!(
                value,
                "dhcp-reject-servers",
                String
            )?,
            dhcp_send_hostname_v2: BoolWithDefault::from(
                extract_field!(value, "dhcp-send-hostname-v2", i32).unwrap_or(-1),
            ),
            dhcp_send_release: BoolWithDefault::from(
                extract_field!(value, "dhcp-send-release", i32).unwrap_or(-1),
            ),
            dhcp_timeout: extract_field!(value, "dhcp-timeout", i32).unwrap_or(0),
            dhcp_vendor_class_identifier: extract_optional_field!(
                value,
                "dhcp-vendor-class-identifier",
                String
            )?,
            dns_data: parse_dns_v4(value)?,
            dns_options: extract_vec_field_or_default!(value, "dns-options", String)?,
            dns_priority: extract_field!(value, "dns-priority", i32).unwrap_or(0),
            dns_search: extract_vec_field_or_default!(value, "dns-search", String)?,
            forwarding,
            ignore_auto_dns: extract_field!(value, "ignore-auto-dns", bool).unwrap_or(false),
            ignore_auto_routes: extract_field!(value, "ignore-auto-routes", bool).unwrap_or(false),
            link_local: LinkLocal::from(extract_field!(value, "link-local", i32).unwrap_or(0)),
            may_fail: extract_field!(value, "may-fail", bool).unwrap_or(true),
            method: extract_optional_field!(value, "method", String)?
                .map(IpMethod::from)
                .unwrap_or(IpMethod::Auto),
            never_default: extract_field!(value, "never-default", bool).unwrap_or(false),
            replace_local_rule: extract_optional_field!(value, "replace-local-rule", i32)?
                .map(BoolWithDefault::from),
            required_timeout: extract_field!(value, "required-timeout", i32).unwrap_or(-1),
            route_data,
            route_metric: extract_field!(value, "route-metric", i64).unwrap_or(-1),
            route_table: extract_field!(value, "route-table", u32).unwrap_or(0),
            routed_dns: BoolWithDefault::from(
                extract_field!(value, "routed-dns", i32).unwrap_or(-1),
            ),
            shared_dhcp_lease_time: extract_field!(value, "shared-dhcp-lease-time", i32)
                .unwrap_or(0),
            shared_dhcp_range,
            gateway: extract_optional_field!(value, "gateway", String)?,
            routing_rules: match value.get("routing-rules") {
                Some(v) => {
                    let arr = v
                        .downcast_ref::<Array<'_>>()
                        .map_err(|_| SettingsError::FailedDowncast(("routing-rules", "Array")))?;
                    let mut out = Vec::new();
                    for entry in arr.iter() {
                        let dict = entry.downcast_ref::<Dict<'_, '_>>().map_err(|_| {
                            SettingsError::FailedDowncast(("routing-rules", "Dict"))
                        })?;
                        out.push(Ipv4RoutingRule::from_dict(dict)?);
                    }
                    out
                }
                None => Vec::new(),
            },
        })
    }
}

/// An IPv4 route in NetworkManager's `ipv4.route-data` array.
#[non_exhaustive]
#[derive(Debug, Clone)]
pub struct Ipv4RouteData {
    /// The `dest` value in a `ipv4.route-data` entry.
    pub dest: Ipv4Addr,
    /// The `prefix` value in a `ipv4.route-data` entry.
    pub prefix: u32,
    /// The `next-hop` value in a `ipv4.route-data` entry.
    pub next_hop: Option<Ipv4Addr>,
    /// The `metric` value in a `ipv4.route-data` entry. `None` leaves the
    /// metric to NetworkManager.
    pub metric: Option<u32>,
    /// Attributes with no field of their own, such as `table` or `onlink`.
    attributes: HashMap<String, OwnedValue>,
}

impl Ipv4RouteData {
    /// A route to `dest`/`prefix` with no next hop and no explicit metric.
    #[must_use]
    pub fn new(dest: Ipv4Addr, prefix: u32) -> Self {
        Self {
            dest,
            prefix,
            next_hop: None,
            metric: None,
            attributes: HashMap::new(),
        }
    }

    pub(crate) fn from_dict(dict: Dict) -> Result<Ipv4RouteData, SettingsError> {
        let dest_s: String = dict
            .get(&"dest")?
            .ok_or(SettingsError::MissingField("ipv4 route dest"))?;
        let dest = Ipv4Addr::from_str(&dest_s).map_err(|e| {
            SettingsError::FromStrError(format!("ipv4 route dest {dest_s}: {e}"), "Ipv4Addr")
        })?;

        let prefix: u32 = dict
            .get(&"prefix")?
            .ok_or(SettingsError::MissingField("ipv4 route prefix"))?;
        if prefix > 32 {
            return Err(SettingsError::FromStrError(
                prefix.to_string(),
                "IPv4 route prefix (0..=32)",
            ));
        }

        let mut next_hop = None;
        if let Some(next_hop_s) = dict.get::<_, String>(&"next-hop")? {
            next_hop = Some(Ipv4Addr::from_str(&next_hop_s).map_err(|e| {
                SettingsError::FromStrError(
                    format!("ipv4 route next-hop {next_hop_s}: {e}"),
                    "Ipv4Addr",
                )
            })?);
        }

        Ok(Ipv4RouteData {
            dest,
            prefix,
            next_hop,
            metric: dict.get(&"metric")?,
            attributes: unmodeled_attributes(&dict, &["dest", "prefix", "next-hop", "metric"])?,
        })
    }

    pub(crate) fn to_dict(&self) -> HashMap<String, Value<'static>> {
        let mut dict = HashMap::new();
        insert_value!(dict, "dest", self.dest.to_string());
        insert_value!(dict, "prefix", self.prefix);
        insert_opt!(
            dict,
            "next-hop",
            self.next_hop.map(|next_hop| next_hop.to_string())
        );
        insert_opt!(dict, "metric", self.metric);
        with_attributes(dict, &self.attributes)
    }
}

/// An IPv4 address in NetworkManager's `ipv4.address-data` array.
#[non_exhaustive]
#[derive(Debug, Clone)]
pub struct Ipv4AddressData {
    /// The `address` value in a `ipv4.address-data` entry.
    pub address: Ipv4Addr,
    /// The address prefix length in bits.
    pub prefix: u32,
    /// Attributes with no field of their own, such as `label`.
    attributes: HashMap<String, OwnedValue>,
}

impl Ipv4AddressData {
    /// An address with the given prefix length.
    #[must_use]
    pub fn new(address: Ipv4Addr, prefix: u32) -> Self {
        Self {
            address,
            prefix,
            attributes: HashMap::new(),
        }
    }

    pub(crate) fn from_dict(dict: Dict) -> Result<Ipv4AddressData, SettingsError> {
        let address_s: String = dict
            .get(&"address")?
            .ok_or(SettingsError::MissingField("ipv4 address"))?;
        let address = Ipv4Addr::from_str(&address_s).map_err(|e| {
            SettingsError::FromStrError(format!("ipv4 address {address_s}: {e}"), "Ipv4Addr")
        })?;

        let prefix: u32 = dict
            .get(&"prefix")?
            .ok_or(SettingsError::MissingField("ipv4 address prefix"))?;
        if prefix > 32 {
            return Err(SettingsError::FromStrError(
                prefix.to_string(),
                "IPv4 prefix (0..=32)",
            ));
        }

        Ok(Ipv4AddressData {
            address,
            prefix,
            attributes: unmodeled_attributes(&dict, &["address", "prefix"])?,
        })
    }

    pub(crate) fn to_dict(&self) -> HashMap<String, Value<'static>> {
        let mut dict = HashMap::new();
        insert_value!(dict, "address", self.address.to_string());
        insert_value!(dict, "prefix", self.prefix);
        with_attributes(dict, &self.attributes)
    }
}

string_enum!(#[derive(Hash)] DhcpDscp {
    CS0 => "CS0",
    CS4 => "CS4",
    CS6 => "CS6",
} default CS0);

int_enum!(#[derive(Hash)] Forwarding {
    Default = -1,
    No = 0,
    Yes = 1,
    Auto = 2,
} default Default);

int_enum!(LinkLocal : i32 {
    Default = 0,
    Auto = 1,
    Disabled = 2,
    Enabled = 3,
    Fallback = 4,
} default Default);

/// Start and end addresses for a shared IPv4 DHCP range.
#[non_exhaustive]
#[derive(Debug, Clone)]
pub struct SharedDhcpRangeV4 {
    /// The start IPv4 address in the shared DHCP range.
    pub start_add: Ipv4Addr,
    /// The end IPv4 address in the shared DHCP range.
    pub end_add: Ipv4Addr,
}

impl SharedDhcpRangeV4 {
    /// A range from `start_add` through `end_add`.
    #[must_use]
    pub fn new(start_add: Ipv4Addr, end_add: Ipv4Addr) -> Self {
        Self { start_add, end_add }
    }
}

impl Display for SharedDhcpRangeV4 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{},{}", self.start_add, self.end_add)
    }
}

impl FromStr for SharedDhcpRangeV4 {
    type Err = ConnectionError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (start, end) = s.split_once(',').ok_or(SettingsError::FromStrError(
            s.to_string(),
            "SharedDhcpRange",
        ))?;

        let start_add = Ipv4Addr::from_str(start.trim())
            .map_err(|_| SettingsError::FromStrError(s.to_string(), "SharedDhcpRange"))?;

        let end_add = Ipv4Addr::from_str(end.trim())
            .map_err(|_| SettingsError::FromStrError(s.to_string(), "SharedDhcpRange"))?;

        Ok(SharedDhcpRangeV4::new(start_add, end_add))
    }
}

/// An IPv4 policy-routing rule.
#[non_exhaustive]
#[derive(Debug, Default, Clone)]
pub struct Ipv4RoutingRule {
    /// The `action` value in a `ipv4.routing-rules` entry.
    pub action: Option<u8>,
    /// The `dport-end` value in a `ipv4.routing-rules` entry.
    pub dport_end: Option<u16>,
    /// The `dport-start` value in a `ipv4.routing-rules` entry.
    pub dport_start: Option<u16>,
    /// The `family` value in a `ipv4.routing-rules` entry.
    pub family: Option<i32>,
    /// The `from` value in a `ipv4.routing-rules` entry.
    pub from: Option<String>,
    /// The `from-len` value in a `ipv4.routing-rules` entry.
    pub from_len: Option<u8>,
    /// The `fwmark` value in a `ipv4.routing-rules` entry.
    pub fwmark: Option<u32>,
    /// The `fwmask` value in a `ipv4.routing-rules` entry.
    pub fwmask: Option<u32>,
    /// The `iifname` value in a `ipv4.routing-rules` entry.
    pub iifname: Option<String>,
    /// The `invert` value in a `ipv4.routing-rules` entry.
    pub invert: Option<bool>,
    /// The `ipproto` value in a `ipv4.routing-rules` entry.
    pub ipproto: Option<u8>,
    /// The `oifname` value in a `ipv4.routing-rules` entry.
    pub oifname: Option<String>,
    /// The `priority` value in a `ipv4.routing-rules` entry.
    pub priority: Option<u32>,
    /// The `sport-end` value in a `ipv4.routing-rules` entry.
    pub sport_end: Option<u16>,
    /// The `sport-start` value in a `ipv4.routing-rules` entry.
    pub sport_start: Option<u16>,
    /// The route-table lookup suppression prefix length (`suppress-prefixlength`).
    pub suppress_prefixlength: Option<i32>,
    /// The `table` value in a `ipv4.routing-rules` entry.
    pub table: Option<u32>,
    /// The `to` value in a `ipv4.routing-rules` entry.
    pub to: Option<String>,
    /// The `tos` value in a `ipv4.routing-rules` entry.
    pub tos: Option<u8>,
    /// The `to-len` value in a `ipv4.routing-rules` entry.
    pub to_len: Option<u8>,
    /// The `uid-range-end` value in a `ipv4.routing-rules` entry.
    pub uid_range_end: Option<u32>,
    /// The `uid-range-start` value in a `ipv4.routing-rules` entry.
    pub uid_range_start: Option<u32>,
    /// Attributes with no field of their own.
    attributes: HashMap<String, OwnedValue>,
}

impl Ipv4RoutingRule {
    pub(crate) fn into_dict(self) -> HashMap<String, Value<'static>> {
        let mut map = HashMap::new();

        insert_opt!(map, "action", self.action);
        insert_opt!(map, "dport-end", self.dport_end);
        insert_opt!(map, "dport-start", self.dport_start);
        insert_opt!(map, "family", self.family);
        insert_opt!(map, "from", self.from);
        insert_opt!(map, "from-len", self.from_len);
        insert_opt!(map, "fwmark", self.fwmark);
        insert_opt!(map, "fwmask", self.fwmask);
        insert_opt!(map, "iifname", self.iifname);
        insert_opt!(map, "invert", self.invert);
        insert_opt!(map, "ipproto", self.ipproto);
        insert_opt!(map, "oifname", self.oifname);
        insert_opt!(map, "priority", self.priority);
        insert_opt!(map, "sport-end", self.sport_end);
        insert_opt!(map, "sport-start", self.sport_start);
        insert_opt!(map, "suppress-prefixlength", self.suppress_prefixlength);
        insert_opt!(map, "table", self.table);
        insert_opt!(map, "to", self.to);
        insert_opt!(map, "tos", self.tos);
        insert_opt!(map, "to-len", self.to_len);
        insert_opt!(map, "uid-range-end", self.uid_range_end);
        insert_opt!(map, "uid-range-start", self.uid_range_start);

        with_attributes(map, &self.attributes)
    }

    pub(crate) fn from_dict(dict: Dict) -> Result<Ipv4RoutingRule, SettingsError> {
        let action: Option<u8> = dict.get(&"action")?;
        let dport_end: Option<u16> = dict.get(&"dport-end")?;
        let dport_start: Option<u16> = dict.get(&"dport-start")?;
        let family: Option<i32> = dict.get(&"family")?;
        let from: Option<String> = dict.get(&"from")?;
        let from_len: Option<u8> = dict.get(&"from-len")?;
        let fwmark: Option<u32> = dict.get(&"fwmark")?;
        let fwmask: Option<u32> = dict.get(&"fwmask")?;
        let iifname: Option<String> = dict.get(&"iifname")?;
        let invert: Option<bool> = dict.get(&"invert")?;
        let ipproto: Option<u8> = dict.get(&"ipproto")?;
        let oifname: Option<String> = dict.get(&"oifname")?;
        let priority: Option<u32> = dict.get(&"priority")?;
        let sport_end: Option<u16> = dict.get(&"sport-end")?;
        let sport_start: Option<u16> = dict.get(&"sport-start")?;
        let suppress_prefixlength: Option<i32> = dict.get(&"suppress-prefixlength")?;
        let table: Option<u32> = dict.get(&"table")?;
        let to: Option<String> = dict.get(&"to")?;
        let tos: Option<u8> = dict.get(&"tos")?;
        let to_len: Option<u8> = dict.get(&"to-len")?;
        let uid_range_end: Option<u32> = dict.get(&"uid-range-end")?;
        let uid_range_start: Option<u32> = dict.get(&"uid-range-start")?;

        Ok(Ipv4RoutingRule {
            action,
            dport_end,
            dport_start,
            family,
            from,
            from_len,
            fwmark,
            fwmask,
            iifname,
            invert,
            ipproto,
            oifname,
            priority,
            sport_end,
            sport_start,
            suppress_prefixlength,
            table,
            to,
            tos,
            to_len,
            uid_range_end,
            uid_range_start,
            attributes: unmodeled_attributes(
                &dict,
                &[
                    "action",
                    "dport-end",
                    "dport-start",
                    "family",
                    "from",
                    "from-len",
                    "fwmark",
                    "fwmask",
                    "iifname",
                    "invert",
                    "ipproto",
                    "oifname",
                    "priority",
                    "sport-end",
                    "sport-start",
                    "suppress-prefixlength",
                    "table",
                    "to",
                    "tos",
                    "to-len",
                    "uid-range-end",
                    "uid-range-start",
                ],
            )?,
        })
    }
}

impl Default for IpV4Section {
    /// Every key at NetworkManager's default, which is what a section with
    /// nothing in it means: automatic configuration.
    fn default() -> Self {
        Self {
            address_data: Vec::new(),
            auto_route_ext_gw: None,
            dad_timeout: -1,
            dhcp_client_id: None,
            dhcp_dscp: None,
            dhcp_fqdn: None,
            dhcp_hostname: None,
            dhcp_hostname_flags: 0,
            dhcp_iaid: None,
            dhcp_ipv6_only_preferred: BoolWithDefault::Default,
            dhcp_reject_servers: Vec::new(),
            dhcp_send_hostname_v2: BoolWithDefault::Default,
            dhcp_send_release: BoolWithDefault::Default,
            dhcp_timeout: 0,
            dhcp_vendor_class_identifier: None,
            dns_data: Vec::new(),
            dns_options: Vec::new(),
            dns_priority: 0,
            dns_search: Vec::new(),
            forwarding: Forwarding::Default,
            ignore_auto_dns: false,
            ignore_auto_routes: false,
            link_local: LinkLocal::Default,
            may_fail: true,
            method: IpMethod::Auto,
            never_default: false,
            replace_local_rule: None,
            required_timeout: -1,
            route_data: Vec::new(),
            route_metric: -1,
            route_table: 0,
            routed_dns: BoolWithDefault::Default,
            shared_dhcp_lease_time: 0,
            shared_dhcp_range: None,
            gateway: None,
            routing_rules: Vec::new(),
        }
    }
}

impl From<IpSettings<Ipv4Addr>> for IpV4Section {
    fn from(value: IpSettings<Ipv4Addr>) -> Self {
        Self {
            address_data: value
                .addresses
                .into_iter()
                .map(|a| Ipv4AddressData::new(a.address, u32::from(a.prefix)))
                .collect(),
            dns_data: value.dns.iter().map(ToString::to_string).collect(),
            dns_search: value.dns_search,
            ignore_auto_dns: value.ignore_auto_dns,
            method: value.method,
            never_default: value.never_default,
            route_data: value
                .routes
                .into_iter()
                .map(|r| Ipv4RouteData {
                    next_hop: r.next_hop,
                    metric: r.metric,
                    ..Ipv4RouteData::new(r.dest.address, u32::from(r.dest.prefix))
                })
                .collect(),
            gateway: value.gateway.map(|g| g.to_string()),
            ..Self::default()
        }
    }
}

impl From<IpV4Section> for IpSettings<Ipv4Addr> {
    fn from(value: IpV4Section) -> Self {
        Self {
            method: value.method,
            addresses: value
                .address_data
                .into_iter()
                .map(|a| IpAddress::new(a.address, a.prefix as u8))
                .collect(),
            gateway: value.gateway.and_then(|g| g.parse().ok()),
            dns: value
                .dns_data
                .into_iter()
                .filter_map(|d| d.parse().ok())
                .collect(),
            dns_search: value.dns_search,
            routes: value
                .route_data
                .into_iter()
                .map(|r| IpRoute {
                    dest: IpAddress::new(r.dest, r.prefix as u8),
                    next_hop: r.next_hop,
                    metric: r.metric,
                })
                .collect(),
            never_default: value.never_default,
            ignore_auto_dns: value.ignore_auto_dns,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_what_an_empty_section_parses_to() {
        let parsed = IpV4Section::try_from(&HashMap::new()).expect("empty section parses");
        assert_eq!(
            HashMap::<&str, Value<'_>>::from(IpV4Section::default()),
            HashMap::<&str, Value<'_>>::from(parsed)
        );
    }

    #[test]
    fn shared_dhcp_range_displays_the_form_it_parses() {
        let range: SharedDhcpRangeV4 = "192.0.2.100,192.0.2.200".parse().expect("valid range");
        assert_eq!(range.to_string(), "192.0.2.100,192.0.2.200");
    }
}
