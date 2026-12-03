//! WireGuard VPN connection builder with validation.
//!
//! Provides a type-safe builder API for constructing WireGuard VPN connections
//! with comprehensive validation of keys, addresses, and peer configurations.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::Path;
use uuid::Uuid;
use zvariant::Value;

use super::connection_builder::{ConnectionBuilder, IpConfig};
use crate::api::models::{ConnectionError, ConnectionOptions, WireGuardPeer};
use crate::core::wireguard_conf;
use crate::types::constants::secret_flags;

/// Builder for WireGuard VPN connections.
///
/// This builder provides a fluent API for creating WireGuard VPN connection settings
/// with validation at build time.
///
/// # Example
///
/// ```rust
/// use nmrs::builders::WireGuardBuilder;
/// use nmrs::{WireGuardPeer, ConnectionOptions};
///
/// let peer = WireGuardPeer::new(
///     "HIgo9xNzJMWLKAShlKl6/bUT1VI9Q0SDBXGtLXkPFXc=",
///     "vpn.example.com:51820",
///     vec!["0.0.0.0/0".into()],
/// ).with_persistent_keepalive(25);
///
/// let settings = WireGuardBuilder::new("MyVPN")
///     .private_key("YBk6X3pP8KjKz7+HFWzVHNqL3qTZq8hX9VxFQJ4zVmM=")
///     .address("10.0.0.2/24")
///     .add_peer(peer)
///     .autoconnect(false)
///     .build()
///     .expect("Failed to build WireGuard connection");
/// ```
#[non_exhaustive]
pub struct WireGuardBuilder {
    inner: ConnectionBuilder,
    name: String,
    private_key: Option<String>,
    addresses: Vec<String>,
    peers: Vec<WireGuardPeer>,
    dns: Option<Vec<String>>,
    mtu: Option<u32>,
    uuid: Option<Uuid>,
}

impl WireGuardBuilder {
    /// Creates a new WireGuard connection builder.
    ///
    /// # Arguments
    ///
    /// * `name` - Human-readable connection name
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        let name = name.into();
        let inner = ConnectionBuilder::new("wireguard", &name);

        Self {
            inner,
            name,
            private_key: None,
            addresses: Vec::new(),
            peers: Vec::new(),
            dns: None,
            mtu: None,
            uuid: None,
        }
    }

    /// Creates a builder pre-populated from a WireGuard `.conf` file on disk.
    ///
    /// Reads a file in the wg-quick format and pre-populates the builder. The
    /// connection name defaults to the file stem (e.g. `"home"` for
    /// `home.conf`). See [`from_conf_str`](Self::from_conf_str) for what is
    /// read from the file.
    ///
    /// The caller can override any field before calling [`build()`](Self::build).
    ///
    /// # Errors
    ///
    /// - `ConnectionError::VpnFailed` if the file cannot be read
    /// - Any error [`from_conf_str`](Self::from_conf_str) returns
    pub fn from_conf_file(path: impl AsRef<Path>) -> Result<Self, ConnectionError> {
        let path = path.as_ref();
        let content = std::fs::read_to_string(path).map_err(|e| {
            ConnectionError::VpnFailed(format!("failed to read {}: {e}", path.display()))
        })?;
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("wireguard")
            .to_string();
        Self::from_conf_str(&content, name)
    }

    /// Creates a builder pre-populated from WireGuard `.conf` content.
    ///
    /// Reads `PrivateKey`, `Address`, `DNS`, and `MTU` from `[Interface]`, and
    /// `PublicKey`, `Endpoint`, `AllowedIPs`, `PresharedKey`, and
    /// `PersistentKeepalive` from every `[Peer]`. Section names and keys are
    /// case-insensitive. Keys NetworkManager has no setting for, such as
    /// `PostUp` or `Table`, are skipped.
    ///
    /// Every `Address` is kept, so a dual-stack file produces a dual-stack
    /// profile. An address without a prefix gets `/32` (`/128` for IPv6), as
    /// wg-quick assigns it.
    ///
    /// Two things differ from wg-quick, because of what a profile built here
    /// can hold:
    ///
    /// - Search domains in `DNS` are dropped; only server addresses are kept.
    /// - Every peer needs an `Endpoint`.
    ///
    /// A file with no `PrivateKey`, `Address`, or `[Peer]` still parses, so
    /// the caller can supply the missing piece; [`build()`](Self::build)
    /// reports whatever is still missing.
    ///
    /// # Example
    ///
    /// ```rust
    /// use nmrs::builders::WireGuardBuilder;
    ///
    /// let conf = "\
    /// [Interface]
    /// PrivateKey = YBk6X3pP8KjKz7+HFWzVHNqL3qTZq8hX9VxFQJ4zVmM=
    /// Address = 10.0.0.2/24
    /// DNS = 1.1.1.1
    ///
    /// [Peer]
    /// PublicKey = HIgo9xNzJMWLKAShlKl6/bUT1VI9Q0SDBXGtLXkPFXc=
    /// Endpoint = vpn.example.com:51820
    /// AllowedIPs = 0.0.0.0/0
    /// ";
    ///
    /// let settings = WireGuardBuilder::from_conf_str(conf, "home")?
    ///     .autoconnect(false)
    ///     .build()?;
    /// # Ok::<(), nmrs::ConnectionError>(())
    /// ```
    ///
    /// # Errors
    ///
    /// - `ConnectionError::InvalidInput` if a line is malformed, naming the line
    /// - `ConnectionError::InvalidPeers` if a `[Peer]` is missing `PublicKey`,
    ///   `Endpoint`, or `AllowedIPs`
    pub fn from_conf_str(content: &str, name: impl Into<String>) -> Result<Self, ConnectionError> {
        let conf = wireguard_conf::parse(content)?;
        let addresses = conf.interface_addresses();
        let dns = conf.dns_servers();

        let mut builder = Self::new(name).add_peers(conf.peers);
        if let Some(key) = conf.private_key {
            builder = builder.private_key(key);
        }
        for address in addresses {
            builder = builder.add_address(address);
        }
        if !dns.is_empty() {
            builder = builder.dns(dns);
        }
        if let Some(mtu) = conf.mtu {
            builder = builder.mtu(mtu);
        }
        Ok(builder)
    }

    /// Sets the WireGuard private key.
    ///
    /// The key must be a valid base64-encoded 32-byte WireGuard key (44 characters).
    #[must_use]
    pub fn private_key(mut self, key: impl Into<String>) -> Self {
        self.private_key = Some(key.into());
        self
    }

    /// Sets the VPN interface IP address with CIDR notation.
    ///
    /// Replaces any address already set. Use
    /// [`add_address`](Self::add_address) to give the interface more than
    /// one, such as an IPv4 and an IPv6 address.
    ///
    /// # Example
    ///
    /// ```rust
    /// # use nmrs::builders::WireGuardBuilder;
    /// let builder = WireGuardBuilder::new("MyVPN")
    ///     .address("10.0.0.2/24");
    /// ```
    #[must_use]
    pub fn address(mut self, address: impl Into<String>) -> Self {
        self.addresses = vec![address.into()];
        self
    }

    /// Adds another interface IP address with CIDR notation.
    ///
    /// IPv4 and IPv6 addresses can be mixed. With both families present the
    /// profile is dual-stack; a family with no address stays off.
    ///
    /// # Example
    ///
    /// ```rust
    /// # use nmrs::builders::WireGuardBuilder;
    /// let builder = WireGuardBuilder::new("MyVPN")
    ///     .add_address("10.0.0.2/32")
    ///     .add_address("fd00::2/128");
    /// ```
    #[must_use]
    pub fn add_address(mut self, address: impl Into<String>) -> Self {
        self.addresses.push(address.into());
        self
    }

    /// Adds a WireGuard peer to the connection.
    ///
    /// At least one peer must be added before building.
    #[must_use]
    pub fn add_peer(mut self, peer: WireGuardPeer) -> Self {
        self.peers.push(peer);
        self
    }

    /// Adds multiple WireGuard peers at once.
    #[must_use]
    pub fn add_peers(mut self, peers: impl IntoIterator<Item = WireGuardPeer>) -> Self {
        self.peers.extend(peers);
        self
    }

    /// Sets DNS servers for the VPN connection.
    ///
    /// A server is applied only when the interface has an address of the
    /// same IP family.
    ///
    /// # Example
    ///
    /// ```rust
    /// # use nmrs::builders::WireGuardBuilder;
    /// let builder = WireGuardBuilder::new("MyVPN")
    ///     .dns(vec!["1.1.1.1".into(), "8.8.8.8".into()]);
    /// ```
    #[must_use]
    pub fn dns(mut self, servers: Vec<String>) -> Self {
        self.dns = Some(servers);
        self
    }

    /// Sets the MTU (Maximum Transmission Unit) for the WireGuard interface.
    ///
    /// Typical value is 1420 for WireGuard over IPv4.
    #[must_use]
    pub fn mtu(mut self, mtu: u32) -> Self {
        self.mtu = Some(mtu);
        self
    }

    /// Sets a specific UUID for the connection.
    ///
    /// If not set, a deterministic UUID will be generated based on the
    /// connection name.
    #[must_use]
    pub fn uuid(mut self, uuid: Uuid) -> Self {
        self.uuid = Some(uuid);
        self
    }

    // Delegation methods to inner ConnectionBuilder

    /// Applies connection options.
    #[must_use]
    pub fn options(mut self, opts: &ConnectionOptions) -> Self {
        self.inner = self.inner.options(opts);
        self
    }

    /// Enables or disables automatic connection.
    #[must_use]
    pub fn autoconnect(mut self, enabled: bool) -> Self {
        self.inner = self.inner.autoconnect(enabled);
        self
    }

    /// Sets autoconnect priority.
    #[must_use]
    pub fn autoconnect_priority(mut self, priority: i32) -> Self {
        self.inner = self.inner.autoconnect_priority(priority);
        self
    }

    /// Sets autoconnect retry limit.
    #[must_use]
    pub fn autoconnect_retries(mut self, retries: i32) -> Self {
        self.inner = self.inner.autoconnect_retries(retries);
        self
    }

    /// Builds the final WireGuard connection settings.
    ///
    /// This method validates all required fields and returns an error if
    /// any validation fails.
    ///
    /// # Errors
    ///
    /// - `ConnectionError::InvalidPrivateKey` if private key is missing or invalid
    /// - `ConnectionError::InvalidAddress` if address is missing or invalid
    /// - `ConnectionError::InvalidPeers` if no peers are configured or peer validation fails
    /// - `ConnectionError::InvalidGateway` if any peer gateway is invalid
    #[must_use = "the connection settings must be passed to NetworkManager"]
    pub fn build(
        mut self,
    ) -> Result<HashMap<&'static str, HashMap<&'static str, Value<'static>>>, ConnectionError> {
        // Validate required fields
        let private_key = self
            .private_key
            .ok_or_else(|| ConnectionError::InvalidPrivateKey("Private key not set".into()))?;

        if self.addresses.is_empty() {
            return Err(ConnectionError::InvalidAddress("Address not set".into()));
        }

        if self.peers.is_empty() {
            return Err(ConnectionError::InvalidPeers("No peers configured".into()));
        }

        // Validate private key
        validate_wireguard_key(&private_key, "Private key")?;

        // Validate addresses, split by family
        let mut ipv4_addresses = Vec::new();
        let mut ipv6_addresses = Vec::new();
        for address in &self.addresses {
            let (ip, prefix) = validate_address(address)?;
            let config = IpConfig::new(ip.to_string(), prefix);
            match ip {
                IpAddr::V4(_) => ipv4_addresses.push(config),
                IpAddr::V6(_) => ipv6_addresses.push(config),
            }
        }

        // Validate each peer
        for (i, peer) in self.peers.iter().enumerate() {
            validate_wireguard_key(&peer.public_key, &format!("Peer {} public key", i))?;
            validate_gateway(&peer.gateway)?;

            if peer.allowed_ips.is_empty() {
                return Err(ConnectionError::InvalidPeers(format!(
                    "Peer {} has no allowed IPs",
                    i
                )));
            }
        }

        // Generate interface name
        let interface_name = format!(
            "wg-{}",
            self.name
                .to_lowercase()
                .chars()
                .filter(|c| c.is_alphanumeric() || *c == '-')
                .take(10)
                .collect::<String>()
        );

        self.inner = self.inner.interface_name(&interface_name);

        // Set UUID (deterministic or provided)
        let uuid = self.uuid.unwrap_or_else(|| {
            // Generate deterministic UUID based on name
            Uuid::new_v5(&Uuid::NAMESPACE_DNS, format!("wg:{}", self.name).as_bytes())
        });

        self.inner = self.inner.uuid(uuid);

        // Build wireguard section
        let mut wireguard = HashMap::new();
        wireguard.insert("private-key", Value::from(private_key));

        // Build peers array
        let mut peers_array: Vec<HashMap<String, zvariant::Value<'static>>> = Vec::new();

        for peer in self.peers {
            let mut peer_dict: HashMap<String, zvariant::Value<'static>> = HashMap::new();

            peer_dict.insert("public-key".into(), Value::from(peer.public_key));
            peer_dict.insert("endpoint".into(), Value::from(peer.gateway));
            peer_dict.insert("allowed-ips".into(), Value::from(peer.allowed_ips));

            if let Some(psk) = peer.preshared_key {
                peer_dict.insert("preshared-key".into(), Value::from(psk));
                // Peers default to NOT_REQUIRED, and NM drops not-required secrets on save.
                peer_dict.insert(
                    "preshared-key-flags".into(),
                    Value::from(secret_flags::NONE),
                );
            }

            if let Some(ka) = peer.persistent_keepalive {
                peer_dict.insert("persistent-keepalive".into(), Value::from(ka));
            }

            peers_array.push(peer_dict);
        }

        wireguard.insert("peers", Value::from(peers_array));

        if let Some(mtu) = self.mtu {
            wireguard.insert("mtu", Value::from(mtu));
        }

        self.inner = self.inner.with_section("wireguard", wireguard);

        // A family with no address stays off, as it did when the builder
        // held a single address.
        let has_ipv4_address = !ipv4_addresses.is_empty();
        let has_ipv6_address = !ipv6_addresses.is_empty();
        self.inner = if has_ipv4_address {
            self.inner.ipv4_manual(ipv4_addresses)
        } else {
            self.inner.ipv4_disabled()
        };
        self.inner = if has_ipv6_address {
            self.inner.ipv6_manual(ipv6_addresses)
        } else {
            self.inner.ipv6_ignore()
        };

        if let Some(dns) = self.dns {
            let mut ipv4_dns = Vec::<Ipv4Addr>::new();
            let mut ipv6_dns = Vec::<Ipv6Addr>::new();
            for server in dns {
                match server.parse::<IpAddr>() {
                    Ok(IpAddr::V4(address)) => ipv4_dns.push(address),
                    Ok(IpAddr::V6(address)) => ipv6_dns.push(address),
                    Err(_) => {
                        return Err(ConnectionError::VpnFailed(format!(
                            "Invalid DNS server address: {server}"
                        )));
                    }
                }
            }
            if has_ipv4_address && !ipv4_dns.is_empty() {
                self.inner = self.inner.ipv4_dns(ipv4_dns);
            }
            if has_ipv6_address && !ipv6_dns.is_empty() {
                self.inner = self.inner.ipv6_dns(ipv6_dns);
            }
        }

        Ok(self.inner.build())
    }
}

// Validation functions (same as in vpn.rs)

fn validate_wireguard_key(key: &str, key_type: &str) -> Result<(), ConnectionError> {
    if key.trim().is_empty() {
        return Err(invalid_wireguard_key(
            key_type,
            format!("{} cannot be empty", key_type),
        ));
    }

    let len = key.trim().len();
    if !(40..=50).contains(&len) {
        return Err(invalid_wireguard_key(
            key_type,
            format!(
                "{} has invalid length: {} (expected ~44 characters)",
                key_type, len
            ),
        ));
    }

    let is_valid_base64 = key
        .trim()
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '/' || c == '=');

    if !is_valid_base64 {
        return Err(invalid_wireguard_key(
            key_type,
            format!("{} contains invalid base64 characters", key_type),
        ));
    }

    Ok(())
}

fn invalid_wireguard_key(key_type: &str, message: String) -> ConnectionError {
    if key_type.contains("public key") {
        ConnectionError::InvalidPublicKey(message)
    } else {
        ConnectionError::InvalidPrivateKey(message)
    }
}

fn validate_address(address: &str) -> Result<(IpAddr, u32), ConnectionError> {
    let (ip, prefix) = address.split_once('/').ok_or_else(|| {
        ConnectionError::InvalidAddress(format!(
            "missing CIDR prefix (e.g., '10.0.0.2/24'): {}",
            address
        ))
    })?;

    let ip = ip.trim().parse::<IpAddr>().map_err(|_| {
        ConnectionError::InvalidAddress(format!("invalid IP address: {}", ip.trim()))
    })?;

    let prefix: u32 = prefix
        .parse()
        .map_err(|_| ConnectionError::InvalidAddress(format!("invalid CIDR prefix: {}", prefix)))?;

    let max_prefix = if ip.is_ipv4() { 32 } else { 128 };
    if prefix > max_prefix {
        return Err(ConnectionError::InvalidAddress(format!(
            "CIDR prefix too large: {prefix} (max {max_prefix})"
        )));
    }

    Ok((ip, prefix))
}

fn validate_gateway(gateway: &str) -> Result<(), ConnectionError> {
    if gateway.trim().is_empty() {
        return Err(ConnectionError::InvalidGateway(
            "gateway cannot be empty".into(),
        ));
    }

    let (host, port_str) = gateway.rsplit_once(':').ok_or_else(|| {
        ConnectionError::InvalidGateway(format!("gateway must be in 'host:port' format: {gateway}"))
    })?;
    if host.trim().is_empty() {
        return Err(ConnectionError::InvalidGateway(
            "gateway host cannot be empty".into(),
        ));
    }
    if host.contains(':')
        && !(host.starts_with('[')
            && host.ends_with(']')
            && host[1..host.len() - 1].parse::<Ipv6Addr>().is_ok())
    {
        return Err(ConnectionError::InvalidGateway(format!(
            "IPv6 gateway must use '[address]:port' format: {gateway}"
        )));
    }

    let port: u16 = port_str
        .parse()
        .map_err(|_| ConnectionError::InvalidGateway(format!("invalid port number: {port_str}")))?;

    if port == 0 {
        return Err(ConnectionError::InvalidGateway("port cannot be 0".into()));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRIVATE_KEY: &str = "YBk6X3pP8KjKz7+HFWzVHNqL3qTZq8hX9VxFQJ4zVmM=";
    const PUBLIC_KEY: &str = "HIgo9xNzJMWLKAShlKl6/bUT1VI9Q0SDBXGtLXkPFXc=";

    fn address_data(address: &str, prefix: u32) -> Value<'static> {
        let mut entry = HashMap::new();
        entry.insert("address".to_string(), Value::from(address.to_string()));
        entry.insert("prefix".to_string(), Value::from(prefix));
        Value::from(vec![entry])
    }

    fn peer_string_array(peer: &zvariant::Dict<'_, '_>, key: &str) -> Vec<String> {
        let value = peer
            .iter()
            .find_map(|(candidate, value)| {
                matches!(candidate, Value::Str(candidate) if candidate.as_str() == key)
                    .then_some(value)
            })
            .unwrap_or_else(|| panic!("missing peer property {key}"));
        let Value::Value(value) = value else {
            panic!("peer property {key} must be stored as a variant");
        };
        let Value::Array(values) = value.as_ref() else {
            panic!("peer property {key} must be an array");
        };
        values
            .iter()
            .map(|value| match value {
                Value::Str(value) => value.as_str().to_string(),
                _ => panic!("peer property {key} entries must be strings"),
            })
            .collect()
    }

    fn create_test_peer() -> WireGuardPeer {
        WireGuardPeer {
            public_key: PUBLIC_KEY.into(),
            gateway: "vpn.example.com:51820".into(),
            allowed_ips: vec!["0.0.0.0/0".into()],
            preshared_key: None,
            persistent_keepalive: Some(25),
        }
    }

    fn build_test_connection(
        address: &str,
    ) -> HashMap<&'static str, HashMap<&'static str, Value<'static>>> {
        WireGuardBuilder::new("TestVPN")
            .private_key(PRIVATE_KEY)
            .address(address)
            .add_peer(create_test_peer())
            .autoconnect(false)
            .build()
            .expect("valid WireGuard settings")
    }

    #[test]
    fn builds_basic_wireguard_connection() {
        let settings = build_test_connection("10.0.0.2/24");

        let conn = settings.get("connection").unwrap();
        assert_eq!(conn.get("type"), Some(&Value::from("wireguard")));
        assert_eq!(conn.get("id"), Some(&Value::from("TestVPN")));
        assert_eq!(conn.get("interface-name"), Some(&Value::from("wg-testvpn")));
        assert_eq!(conn.get("autoconnect"), Some(&Value::from(false)));
        assert_eq!(
            conn.get("uuid"),
            Some(&Value::from(
                Uuid::new_v5(&Uuid::NAMESPACE_DNS, b"wg:TestVPN").to_string()
            ))
        );

        let ipv4 = settings.get("ipv4").unwrap();
        assert_eq!(ipv4.get("method"), Some(&Value::from("manual")));
        assert_eq!(
            ipv4.get("address-data"),
            Some(&address_data("10.0.0.2", 24))
        );
        assert_eq!(settings["ipv6"].get("method"), Some(&Value::from("ignore")));
    }

    #[test]
    fn serializes_complete_peer_payload() {
        let peer =
            create_test_peer().with_preshared_key("PSKABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklm=");
        let settings = WireGuardBuilder::new("TestVPN")
            .private_key(PRIVATE_KEY)
            .address("10.0.0.2/24")
            .add_peer(peer)
            .build()
            .unwrap();

        let wireguard = settings.get("wireguard").unwrap();
        assert_eq!(
            wireguard.get("private-key"),
            Some(&Value::from(PRIVATE_KEY))
        );
        let peers = wireguard.get("peers").unwrap();
        assert_eq!(peers.value_signature().to_string(), "aa{sv}");
        let Value::Array(peers) = peers else {
            panic!("wireguard.peers must be an array");
        };
        assert_eq!(peers.iter().count(), 1);
        let Value::Dict(peer) = peers.iter().next().unwrap() else {
            panic!("each wireguard peer must be a dictionary");
        };
        assert_eq!(
            peer.get::<Value, String>(&Value::from("public-key"))
                .unwrap()
                .as_deref(),
            Some(PUBLIC_KEY)
        );
        assert_eq!(
            peer.get::<Value, String>(&Value::from("endpoint"))
                .unwrap()
                .as_deref(),
            Some("vpn.example.com:51820")
        );
        assert_eq!(
            peer_string_array(peer, "allowed-ips"),
            vec!["0.0.0.0/0".to_string()]
        );
        assert_eq!(
            peer.get::<Value, String>(&Value::from("preshared-key"))
                .unwrap()
                .as_deref(),
            Some("PSKABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklm=")
        );
        // Regression: https://github.com/freedesktop-rs/nmrs/issues/550
        // Without this flag the peer stays NOT_REQUIRED and NetworkManager
        // drops the preshared key when it saves the profile.
        // NetworkManager drops the preshared key when it saves the profile.
        assert_eq!(
            peer.get::<Value, u32>(&Value::from("preshared-key-flags"))
                .unwrap(),
            Some(0)
        );
        assert_eq!(
            peer.get::<Value, u32>(&Value::from("persistent-keepalive"))
                .unwrap(),
            Some(25)
        );
    }

    #[test]
    fn requires_private_key() {
        let result = WireGuardBuilder::new("TestVPN")
            .address("10.0.0.2/24")
            .add_peer(create_test_peer())
            .build();

        assert!(matches!(
            result.unwrap_err(),
            ConnectionError::InvalidPrivateKey(message) if message == "Private key not set"
        ));
    }

    #[test]
    fn requires_address() {
        let result = WireGuardBuilder::new("TestVPN")
            .private_key(PRIVATE_KEY)
            .add_peer(create_test_peer())
            .build();

        assert!(matches!(
            result.unwrap_err(),
            ConnectionError::InvalidAddress(message) if message == "Address not set"
        ));
    }

    #[test]
    fn requires_at_least_one_peer() {
        let result = WireGuardBuilder::new("TestVPN")
            .private_key(PRIVATE_KEY)
            .address("10.0.0.2/24")
            .build();

        assert!(matches!(
            result.unwrap_err(),
            ConnectionError::InvalidPeers(message) if message == "No peers configured"
        ));
    }

    #[test]
    fn adds_dns_servers() {
        // Non-palindromic IPv4 on purpose: see #2108 on pop-os/cosmic-settings.
        let settings = WireGuardBuilder::new("TestVPN")
            .private_key(PRIVATE_KEY)
            .address("10.0.0.2/24")
            .add_address("fd00::2/128")
            .add_peer(create_test_peer())
            .dns(vec!["10.2.0.1".into(), "2001:4860:4860::8888".into()])
            .build()
            .expect("valid mixed-family DNS settings");

        let ipv4 = settings.get("ipv4").unwrap();
        let raw_v4 = <Vec<u32>>::try_from(ipv4.get("dns").unwrap().try_clone().unwrap()).unwrap();
        let decoded_v4: Vec<Ipv4Addr> = raw_v4
            .into_iter()
            .map(|raw| Ipv4Addr::from(raw.to_ne_bytes()))
            .collect();
        assert_eq!(decoded_v4, vec![Ipv4Addr::new(10, 2, 0, 1)]);
        assert_eq!(ipv4["dns"].value_signature().to_string(), "au");

        let ipv6 = settings.get("ipv6").unwrap();
        let expected_v6 = "2001:4860:4860::8888"
            .parse::<Ipv6Addr>()
            .unwrap()
            .octets()
            .to_vec();
        assert_eq!(ipv6.get("dns"), Some(&Value::from(vec![expected_v6])));
        assert_eq!(ipv6["dns"].value_signature().to_string(), "aay");
    }

    #[test]
    fn ipv6_only_profile_drops_ipv4_dns() {
        let settings = WireGuardBuilder::new("TestVPN")
            .private_key(PRIVATE_KEY)
            .address("fd00::2/128")
            .add_peer(create_test_peer())
            .dns(vec!["10.2.0.1".into(), "2001:4860:4860::8888".into()])
            .build()
            .expect("valid IPv6-only profile");

        // DNS must be absent from the disabled IPv4 section.
        assert_eq!(
            settings["ipv4"].get("method"),
            Some(&Value::from("disabled"))
        );
        assert!(!settings["ipv4"].contains_key("dns"));
        assert!(settings["ipv6"].contains_key("dns"));
    }

    #[test]
    fn sets_mtu() {
        let settings = WireGuardBuilder::new("TestVPN")
            .private_key(PRIVATE_KEY)
            .address("10.0.0.2/24")
            .add_peer(create_test_peer())
            .mtu(1420)
            .build()
            .expect("Failed to build");

        let wireguard = settings.get("wireguard").unwrap();
        assert_eq!(wireguard.get("mtu"), Some(&Value::from(1420u32)));
        assert!(!settings["ipv4"].contains_key("mtu"));
    }

    #[test]
    fn supports_multiple_peers() {
        let peer1 = create_test_peer();
        let peer2 = WireGuardPeer {
            public_key: "xScVkH3fUGUVRvGLFcjkx+GGD7cf5eBVyN3Gh4FLjmI=".into(),
            gateway: "peer2.example.com:51821".into(),
            allowed_ips: vec!["192.168.0.0/16".into()],
            preshared_key: None,
            persistent_keepalive: None,
        };

        let settings = WireGuardBuilder::new("TestVPN")
            .private_key(PRIVATE_KEY)
            .address("10.0.0.2/24")
            .add_peers(vec![peer1, peer2])
            .build()
            .expect("Failed to build");

        let Value::Array(peers) = &settings["wireguard"]["peers"] else {
            panic!("wireguard.peers must be an array");
        };
        assert_eq!(peers.signature().to_string(), "aa{sv}");
        let peers = peers.iter().collect::<Vec<_>>();
        assert_eq!(peers.len(), 2);
        assert_eq!(peers[0].value_signature().to_string(), "a{sv}");
        assert_eq!(peers[1].value_signature().to_string(), "a{sv}");

        let Value::Dict(first) = peers[0] else {
            panic!("first wireguard peer must be a dictionary");
        };
        assert_eq!(
            first
                .get::<Value, String>(&Value::from("public-key"))
                .unwrap()
                .as_deref(),
            Some(PUBLIC_KEY)
        );
        assert_eq!(
            first
                .get::<Value, String>(&Value::from("endpoint"))
                .unwrap()
                .as_deref(),
            Some("vpn.example.com:51820")
        );
        assert_eq!(
            peer_string_array(first, "allowed-ips"),
            vec!["0.0.0.0/0".to_string()]
        );
        assert_eq!(
            first
                .get::<Value, u32>(&Value::from("persistent-keepalive"))
                .unwrap(),
            Some(25)
        );

        let Value::Dict(second) = peers[1] else {
            panic!("second wireguard peer must be a dictionary");
        };
        assert_eq!(
            second
                .get::<Value, String>(&Value::from("public-key"))
                .unwrap()
                .as_deref(),
            Some("xScVkH3fUGUVRvGLFcjkx+GGD7cf5eBVyN3Gh4FLjmI=")
        );
        assert_eq!(
            second
                .get::<Value, String>(&Value::from("endpoint"))
                .unwrap()
                .as_deref(),
            Some("peer2.example.com:51821")
        );
        assert_eq!(
            peer_string_array(second, "allowed-ips"),
            vec!["192.168.0.0/16".to_string()]
        );
        assert!(
            second
                .get::<Value, String>(&Value::from("preshared-key"))
                .unwrap()
                .is_none()
        );
        assert!(
            second
                .get::<Value, u32>(&Value::from("preshared-key-flags"))
                .unwrap()
                .is_none()
        );
        assert!(
            second
                .get::<Value, u32>(&Value::from("persistent-keepalive"))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn serializes_ipv6_address_in_ipv6_section() {
        let settings = build_test_connection("fd00::2/64");

        assert_eq!(
            settings["ipv4"].get("method"),
            Some(&Value::from("disabled"))
        );
        assert!(!settings["ipv4"].contains_key("address-data"));
        assert_eq!(settings["ipv6"].get("method"), Some(&Value::from("manual")));
        assert_eq!(
            settings["ipv6"].get("address-data"),
            Some(&address_data("fd00::2", 64))
        );
    }

    #[test]
    fn rejects_invalid_ip_and_dns_addresses() {
        let invalid_address = WireGuardBuilder::new("TestVPN")
            .private_key(PRIVATE_KEY)
            .address("fd00::xyz/64")
            .add_peer(create_test_peer())
            .build();
        assert!(matches!(
            invalid_address.unwrap_err(),
            ConnectionError::InvalidAddress(message)
                if message == "invalid IP address: fd00::xyz"
        ));

        let invalid_dns = WireGuardBuilder::new("TestVPN")
            .private_key(PRIVATE_KEY)
            .address("10.0.0.2/24")
            .add_peer(create_test_peer())
            .dns(vec!["not-an-address".into()])
            .build();
        assert!(matches!(
            invalid_dns.unwrap_err(),
            ConnectionError::VpnFailed(message)
                if message == "Invalid DNS server address: not-an-address"
        ));
    }

    #[test]
    fn validates_gateway_host_and_ipv6_brackets() {
        for (gateway, expected) in [
            (":51820", "gateway host cannot be empty"),
            (
                "2001:db8::1:51820",
                "IPv6 gateway must use '[address]:port' format: 2001:db8::1:51820",
            ),
        ] {
            let mut peer = create_test_peer();
            peer.gateway = gateway.into();
            let result = WireGuardBuilder::new("TestVPN")
                .private_key(PRIVATE_KEY)
                .address("10.0.0.2/24")
                .add_peer(peer)
                .build();
            assert!(
                matches!(
                    result.unwrap_err(),
                    ConnectionError::InvalidGateway(message) if message == expected
                ),
                "gateway {gateway} should be rejected"
            );
        }

        let mut peer = create_test_peer();
        peer.public_key = "!".repeat(44);
        let result = WireGuardBuilder::new("TestVPN")
            .private_key(PRIVATE_KEY)
            .address("10.0.0.2/24")
            .add_peer(peer)
            .build();
        assert!(matches!(
            result.unwrap_err(),
            ConnectionError::InvalidPublicKey(message)
                if message == "Peer 0 public key contains invalid base64 characters"
        ));

        let mut peer = create_test_peer();
        peer.allowed_ips.clear();
        let result = WireGuardBuilder::new("TestVPN")
            .private_key(PRIVATE_KEY)
            .address("10.0.0.2/24")
            .add_peer(peer)
            .build();
        assert!(matches!(
            result.unwrap_err(),
            ConnectionError::InvalidPeers(message) if message == "Peer 0 has no allowed IPs"
        ));

        let mut peer = create_test_peer();
        peer.gateway = "[2001:db8::1]:51820".into();
        let settings = WireGuardBuilder::new("TestVPN")
            .private_key(PRIVATE_KEY)
            .address("fd00::2/64")
            .add_peer(peer)
            .build()
            .unwrap();
        assert_eq!(
            settings["ipv6"].get("address-data"),
            Some(&address_data("fd00::2", 64))
        );
    }

    fn conf(interface: &str) -> String {
        format!(
            "[Interface]\n{interface}\n\
             [Peer]\nPublicKey = {PUBLIC_KEY}\nEndpoint = vpn.example.com:51820\n\
             AllowedIPs = 0.0.0.0/0, ::/0\nPersistentKeepalive = 25\n"
        )
    }

    fn ipv4_dns(
        settings: &HashMap<&'static str, HashMap<&'static str, Value<'static>>>,
    ) -> Vec<Ipv4Addr> {
        <Vec<u32>>::try_from(settings["ipv4"]["dns"].try_clone().unwrap())
            .unwrap()
            .into_iter()
            .map(|raw| Ipv4Addr::from(raw.to_ne_bytes()))
            .collect()
    }

    #[test]
    fn from_conf_str_builds_the_profile_the_file_describes() {
        let content = conf(&format!(
            "PrivateKey = {PRIVATE_KEY}\nAddress = 10.0.0.2/24\n\
             DNS = 10.2.0.1, 2a07:b944::2:1\nMTU = 1380"
        ));

        let settings = WireGuardBuilder::from_conf_str(&content, "home")
            .unwrap()
            .build()
            .unwrap();

        assert_eq!(settings["connection"].get("id"), Some(&Value::from("home")));
        let wireguard = &settings["wireguard"];
        assert_eq!(
            wireguard.get("private-key"),
            Some(&Value::from(PRIVATE_KEY))
        );
        assert_eq!(wireguard.get("mtu"), Some(&Value::from(1380u32)));
        let Value::Array(peers) = &wireguard["peers"] else {
            panic!("wireguard.peers must be an array");
        };
        let Value::Dict(peer) = peers.iter().next().unwrap() else {
            panic!("each wireguard peer must be a dictionary");
        };
        assert_eq!(peers.iter().count(), 1);
        assert_eq!(
            peer.get::<Value, String>(&Value::from("endpoint"))
                .unwrap()
                .as_deref(),
            Some("vpn.example.com:51820")
        );
        assert_eq!(
            peer_string_array(peer, "allowed-ips"),
            vec!["0.0.0.0/0".to_string(), "::/0".to_string()]
        );
        assert_eq!(
            settings["ipv4"].get("address-data"),
            Some(&address_data("10.0.0.2", 24))
        );
        assert_eq!(ipv4_dns(&settings), [Ipv4Addr::new(10, 2, 0, 1)]);
        // NetworkManager rejects IPv6 DNS when the method is `ignore`.
        assert_eq!(settings["ipv6"].get("method"), Some(&Value::from("ignore")));
        assert!(!settings["ipv6"].contains_key("dns"));
    }

    /// A provider's full-tunnel file lists an address per family and routes
    /// `::/0` through the peer. Dropping the IPv6 address would leave IPv6
    /// traffic outside the tunnel.
    #[test]
    fn from_conf_str_keeps_a_dual_stack_file_dual_stack() {
        let content = conf(&format!(
            "PrivateKey = {PRIVATE_KEY}\nAddress = 10.64.0.2/32, fc00:bbbb::2/128"
        ));

        let settings = WireGuardBuilder::from_conf_str(&content, "home")
            .unwrap()
            .build()
            .unwrap();

        assert_eq!(settings["ipv4"].get("method"), Some(&Value::from("manual")));
        assert_eq!(
            settings["ipv4"].get("address-data"),
            Some(&address_data("10.64.0.2", 32))
        );
        assert_eq!(settings["ipv6"].get("method"), Some(&Value::from("manual")));
        assert_eq!(
            settings["ipv6"].get("address-data"),
            Some(&address_data("fc00:bbbb::2", 128))
        );
    }

    #[test]
    fn from_conf_str_gives_a_bare_address_the_host_prefix_and_drops_search_domains() {
        let content = conf(&format!(
            "PrivateKey = {PRIVATE_KEY}\nAddress = 10.0.0.2\n\
             DNS = corp.example.com, 10.2.0.1"
        ));

        let settings = WireGuardBuilder::from_conf_str(&content, "home")
            .unwrap()
            .build()
            .unwrap();

        assert_eq!(
            settings["ipv4"].get("address-data"),
            Some(&address_data("10.0.0.2", 32))
        );
        assert_eq!(ipv4_dns(&settings), [Ipv4Addr::new(10, 2, 0, 1)]);
    }

    #[test]
    fn add_address_builds_a_dual_stack_profile() {
        let settings = WireGuardBuilder::new("TestVPN")
            .private_key(PRIVATE_KEY)
            .add_address("10.0.0.2/24")
            .add_address("fd00::2/64")
            .add_peer(create_test_peer())
            .build()
            .unwrap();

        assert_eq!(
            settings["ipv4"].get("address-data"),
            Some(&address_data("10.0.0.2", 24))
        );
        assert_eq!(settings["ipv6"].get("method"), Some(&Value::from("manual")));
        assert_eq!(
            settings["ipv6"].get("address-data"),
            Some(&address_data("fd00::2", 64))
        );
    }

    #[test]
    fn address_replaces_addresses_already_set() {
        let settings = WireGuardBuilder::new("TestVPN")
            .private_key(PRIVATE_KEY)
            .add_address("10.0.0.2/24")
            .add_address("fd00::2/64")
            .address("10.9.9.9/32")
            .add_peer(create_test_peer())
            .build()
            .unwrap();

        assert_eq!(
            settings["ipv4"].get("address-data"),
            Some(&address_data("10.9.9.9", 32))
        );
        assert_eq!(settings["ipv6"].get("method"), Some(&Value::from("ignore")));
    }

    #[test]
    fn from_conf_str_leaves_a_missing_private_key_to_the_caller() {
        let content = conf("Address = 10.0.0.2/24");

        let missing = WireGuardBuilder::from_conf_str(&content, "home")
            .unwrap()
            .build();
        let supplied = WireGuardBuilder::from_conf_str(&content, "home")
            .unwrap()
            .private_key(PRIVATE_KEY)
            .build();

        assert!(matches!(
            missing,
            Err(ConnectionError::InvalidPrivateKey(_))
        ));
        assert!(supplied.is_ok());
    }

    #[test]
    fn from_conf_str_reports_the_malformed_line() {
        let content = conf(&format!("PrivateKey = {PRIVATE_KEY}\nAddress 10.0.0.2/24"));

        let error = WireGuardBuilder::from_conf_str(&content, "home").err();

        assert!(matches!(
            error,
            Some(ConnectionError::InvalidInput { reason, .. }) if reason.starts_with("line 3:")
        ));
    }

    #[test]
    fn from_conf_file_names_the_connection_after_the_file() {
        let dir = std::env::temp_dir().join(format!("nmrs-wg-conf-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("office.conf");
        std::fs::write(
            &path,
            conf(&format!(
                "PrivateKey = {PRIVATE_KEY}\nAddress = 10.0.0.2/24"
            )),
        )
        .unwrap();

        let settings = WireGuardBuilder::from_conf_file(&path)
            .unwrap()
            .build()
            .unwrap();
        std::fs::remove_dir_all(&dir).unwrap();

        assert_eq!(
            settings["connection"].get("id"),
            Some(&Value::from("office"))
        );
    }

    #[test]
    fn from_conf_file_reports_an_unreadable_file() {
        let path = std::env::temp_dir().join(format!("nmrs-wg-missing-{}.conf", Uuid::new_v4()));

        let error = WireGuardBuilder::from_conf_file(&path).err();

        assert!(
            matches!(error, Some(ConnectionError::VpnFailed(message)) if message.contains("failed to read"))
        );
    }
}
