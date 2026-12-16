//! Secret agent builder, handle, and lifecycle management.

use std::collections::HashMap;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};

use futures::channel::{mpsc, oneshot};
use futures::{StreamExt, stream};
use log::debug;
use zbus::Connection;

use crate::ConnectionError;
use crate::dbus::AgentManagerProxy;

use super::iface::SecretAgentInterface;
use super::request::{CancelReason, SecretAgentCapabilities, SecretRequest, SecretStoreEvent};
use super::reregister::{SecretRegistrationEvent, name_owner_stream, run_reregistration};

const DEFAULT_IDENTIFIER: &str = "com.system76.CosmicApplets.nmrs.secret_agent";
const DEFAULT_OBJECT_PATH: &str = "/org/freedesktop/NetworkManager/SecretAgent";
const DEFAULT_QUEUE_DEPTH: usize = 32;
const AGENT_MANAGER_ERROR_PREFIX: &str = "org.freedesktop.NetworkManager.AgentManager.";

#[derive(Debug, PartialEq, Eq)]
enum AgentManagerFailure {
    AlreadyRegistered,
    Registration,
    NotRegistered,
    Other,
}

fn classify_agent_manager_failure(name: &str, detail: Option<&str>) -> AgentManagerFailure {
    if !name.starts_with(AGENT_MANAGER_ERROR_PREFIX) {
        return AgentManagerFailure::Other;
    }

    match name.strip_prefix(AGENT_MANAGER_ERROR_PREFIX) {
        Some("PermissionDenied")
            if detail.is_some_and(|detail| {
                detail.to_ascii_lowercase().contains("already registered")
            }) =>
        {
            AgentManagerFailure::AlreadyRegistered
        }
        Some("NotRegistered") => AgentManagerFailure::NotRegistered,
        _ => AgentManagerFailure::Registration,
    }
}

fn classify_zbus_agent_manager_failure(error: &zbus::Error) -> AgentManagerFailure {
    match error {
        zbus::Error::MethodError(name, detail, _) => {
            classify_agent_manager_failure(name.as_str(), detail.as_deref())
        }
        _ => AgentManagerFailure::Other,
    }
}

fn registration_error(error: zbus::Error, operation: &str) -> ConnectionError {
    match classify_zbus_agent_manager_failure(&error) {
        AgentManagerFailure::AlreadyRegistered => ConnectionError::AgentAlreadyRegistered,
        AgentManagerFailure::Registration | AgentManagerFailure::NotRegistered => {
            ConnectionError::AgentRegistration {
                context: format!("{operation}: {error}"),
            }
        }
        AgentManagerFailure::Other => ConnectionError::DbusOperation {
            context: operation.into(),
            source: error,
        },
    }
}

async fn reregister_agent(
    conn: &Connection,
    identifier: &str,
    capabilities: SecretAgentCapabilities,
) -> crate::Result<()> {
    let proxy = AgentManagerProxy::new(conn)
        .await
        .map_err(|e| ConnectionError::DbusOperation {
            context: "creating AgentManager proxy for re-registration".into(),
            source: e,
        })?;
    proxy
        .register_with_capabilities(identifier, capabilities.bits())
        .await
        .map_err(|error| {
            registration_error(error, "re-registering secret agent with NetworkManager")
        })?;
    debug!("Re-registered secret agent '{identifier}'");
    Ok(())
}

fn unregistration_error(error: zbus::Error) -> ConnectionError {
    if classify_zbus_agent_manager_failure(&error) == AgentManagerFailure::NotRegistered {
        ConnectionError::AgentNotRegistered
    } else {
        ConnectionError::DbusOperation {
            context: "unregistering secret agent".into(),
            source: error,
        }
    }
}

/// Entry point for creating a NetworkManager secret agent.
///
/// A secret agent receives credential requests from NetworkManager over D-Bus
/// whenever a connection needs secrets the system does not already have (Wi-Fi
/// password forgotten, VPN token expired, etc.).
///
/// Use [`SecretAgent::builder()`] to configure and register the agent.
///
/// # Example
///
/// ```no_run
/// use futures::StreamExt;
/// use nmrs::agent::{SecretAgent, SecretSetting};
///
/// # async fn example() -> nmrs::Result<()> {
/// let (handle, mut requests) = SecretAgent::builder().register().await?;
///
/// while let Some(req) = requests.next().await {
///     if let SecretSetting::WifiPsk { ref ssid } = req.setting {
///         println!("password requested for {ssid}");
///         req.responder.wifi_psk("my-password").await?;
///     }
/// }
/// # Ok(())
/// # }
/// ```
pub struct SecretAgent;

impl SecretAgent {
    /// Returns a builder for configuring and registering a secret agent.
    #[must_use]
    pub fn builder() -> SecretAgentBuilder {
        SecretAgentBuilder::default()
    }
}

/// Builder for configuring and registering a [`SecretAgent`].
///
/// Use the `with_*` methods to override defaults, then call
/// [`register()`](Self::register) to connect to the system bus and start
/// serving.
///
/// # Defaults
///
/// | Setting | Default |
/// |---------|---------|
/// | identifier | `com.system76.CosmicApplets.nmrs.secret_agent` |
/// | capabilities | [`SecretAgentCapabilities::VPN_HINTS`] |
/// | object path | `/org/freedesktop/NetworkManager/SecretAgent` |
/// | queue depth | 32 |
/// | auto re-register | off |
#[derive(Debug)]
pub struct SecretAgentBuilder {
    identifier: String,
    capabilities: SecretAgentCapabilities,
    object_path: String,
    queue_depth: usize,
    auto_reregister: bool,
}

impl Default for SecretAgentBuilder {
    fn default() -> Self {
        Self {
            identifier: DEFAULT_IDENTIFIER.into(),
            capabilities: SecretAgentCapabilities::VPN_HINTS,
            object_path: DEFAULT_OBJECT_PATH.into(),
            queue_depth: DEFAULT_QUEUE_DEPTH,
            auto_reregister: false,
        }
    }
}

impl SecretAgentBuilder {
    /// Sets the identifier passed to NetworkManager for this agent.
    ///
    /// This is not a D-Bus bus name and `nmrs` will not try to own it on the
    /// system bus. NetworkManager requires it to be unique within the user's
    /// agent session and to follow D-Bus bus-name formatting rules, except
    /// that `:` is not allowed.
    #[must_use]
    pub fn with_identifier(mut self, identifier: impl Into<String>) -> Self {
        self.identifier = identifier.into();
        self
    }

    /// Sets the capabilities advertised to NetworkManager.
    ///
    /// Defaults to [`SecretAgentCapabilities::VPN_HINTS`].
    #[must_use]
    pub fn with_capabilities(mut self, capabilities: SecretAgentCapabilities) -> Self {
        self.capabilities = capabilities;
        self
    }

    /// Sets the D-Bus object path where the agent interface is served.
    ///
    /// NetworkManager calls secret agents at
    /// `/org/freedesktop/NetworkManager/SecretAgent`; overriding this is only
    /// useful for tests or custom callers that use the same non-standard path.
    #[must_use]
    pub fn with_object_path(mut self, path: impl Into<String>) -> Self {
        self.object_path = path.into();
        self
    }

    /// Sets the maximum number of `GetSecrets` requests to buffer before
    /// back-pressure kicks in. Defaults to 32.
    #[must_use]
    pub fn with_queue_depth(mut self, depth: usize) -> Self {
        self.queue_depth = depth;
        self
    }

    /// Re-registers the agent whenever NetworkManager's D-Bus name gets a new
    /// owner, like after a restart. Off by default.
    ///
    /// A failed attempt is retried with exponential backoff, capped at one
    /// minute, until it succeeds or NetworkManager goes away again. Outcomes
    /// are reported through
    /// [`SecretAgentHandle::registration_events()`] or
    /// [`SecretAgentHandle::next_event()`]. Re-registration stops
    /// when the handle is unregistered or dropped.
    #[must_use]
    pub fn with_auto_reregister(mut self, enabled: bool) -> Self {
        self.auto_reregister = enabled;
        self
    }

    /// Connects to the system bus, registers the agent with NetworkManager,
    /// and returns a handle and a stream of incoming secret requests.
    ///
    /// The returned [`mpsc::Receiver`](futures::channel::mpsc::Receiver)
    /// implements [`Stream`](futures::Stream) and yields
    /// [`SecretRequest`] items as they arrive from NetworkManager.
    ///
    /// # Errors
    ///
    /// - [`ConnectionError::AgentRegistration`] if NetworkManager rejected
    ///   the registration.
    /// - [`ConnectionError::Dbus`] for other D-Bus failures.
    pub async fn register(
        self,
    ) -> crate::Result<(SecretAgentHandle, mpsc::Receiver<SecretRequest>)> {
        let (request_tx, request_rx) = mpsc::channel(self.queue_depth);
        let (cancel_tx, cancel_rx) = mpsc::unbounded();
        let (store_tx, store_rx) = mpsc::unbounded();
        let (registration_tx, registration_rx) = mpsc::unbounded();

        let iface = SecretAgentInterface {
            request_tx,
            cancel_tx,
            store_tx,
            pending: Arc::new(Mutex::new(HashMap::new())),
            next_request_id: AtomicU64::new(1),
            response_timeout: crate::types::constants::timeouts::secret_agent_response_timeout(),
        };

        let conn = Connection::system()
            .await
            .map_err(|e| ConnectionError::DbusOperation {
                context: "connecting to system bus for secret agent".into(),
                source: e,
            })?;

        conn.object_server()
            .at(&*self.object_path, iface)
            .await
            .map_err(|e| ConnectionError::DbusOperation {
                context: format!("serving SecretAgent interface at {}", self.object_path),
                source: e,
            })?;

        debug!(
            "Serving secret agent '{}' at '{}'",
            self.identifier, self.object_path
        );

        let owners = if self.auto_reregister {
            Some(name_owner_stream(&conn).await?)
        } else {
            None
        };

        let agent_proxy =
            AgentManagerProxy::new(&conn)
                .await
                .map_err(|e| ConnectionError::DbusOperation {
                    context: "creating AgentManager proxy".into(),
                    source: e,
                })?;

        agent_proxy
            .register_with_capabilities(&self.identifier, self.capabilities.bits())
            .await
            .map_err(|error| {
                registration_error(error, "registering secret agent with NetworkManager")
            })?;

        debug!(
            "Registered secret agent '{}' with capabilities {:?}",
            self.identifier, self.capabilities
        );

        let reregister_stop = owners.map(|owners| {
            let (stop_tx, stop_rx) = oneshot::channel();
            let conn = conn.clone();
            let identifier = self.identifier.clone();
            let capabilities = self.capabilities;
            let register = move || {
                let conn = conn.clone();
                let identifier = identifier.clone();
                async move { reregister_agent(&conn, &identifier, capabilities).await }
            };
            tokio::spawn(run_reregistration(
                owners,
                register,
                registration_tx,
                stop_rx,
            ));
            stop_tx
        });

        let handle = SecretAgentHandle {
            conn,
            identifier: self.identifier,
            capabilities: self.capabilities,
            object_path: self.object_path,
            cancel_rx,
            store_rx,
            registration_rx,
            reregister_stop,
        };

        Ok((handle, request_rx))
    }
}

/// Handle to a running secret agent.
///
/// Provides methods to re-register after a NetworkManager restart, access
/// the cancellation and store-event streams, and shut the agent down.
///
/// GUI apps should keep this handle alive for as long as they want to answer
/// NetworkManager credential prompts. Dropping the handle drops the D-Bus
/// connection that serves the secret-agent object.
pub struct SecretAgentHandle {
    conn: Connection,
    identifier: String,
    capabilities: SecretAgentCapabilities,
    object_path: String,
    cancel_rx: mpsc::UnboundedReceiver<CancelReason>,
    store_rx: mpsc::UnboundedReceiver<SecretStoreEvent>,
    registration_rx: mpsc::UnboundedReceiver<SecretRegistrationEvent>,
    reregister_stop: Option<oneshot::Sender<()>>,
}

impl std::fmt::Debug for SecretAgentHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SecretAgentHandle")
            .field("identifier", &self.identifier)
            .field("object_path", &self.object_path)
            .finish_non_exhaustive()
    }
}

impl SecretAgentHandle {
    /// Re-registers the agent with NetworkManager.
    ///
    /// Call this after detecting that NetworkManager restarted (e.g. its
    /// D-Bus name owner changed). Calling it while the agent is still registered
    /// returns [`ConnectionError::AgentAlreadyRegistered`]. The same long-lived
    /// handle can be kept and re-registered whenever NetworkManager comes back.
    /// [`SecretAgentBuilder::with_auto_reregister`] does this automatically.
    ///
    /// # Errors
    ///
    /// Returns an error if the D-Bus call to `RegisterWithCapabilities` fails.
    pub async fn reregister(&self) -> crate::Result<()> {
        reregister_agent(&self.conn, &self.identifier, self.capabilities).await
    }

    /// Unregisters the agent from NetworkManager and stops serving its object.
    ///
    /// After this call, the request stream returned by
    /// [`SecretAgentBuilder::register`] will complete and the agent's object
    /// path is released, even if NetworkManager is no longer reachable.
    ///
    /// # Errors
    ///
    /// Returns an error if the D-Bus `Unregister` call fails or if the agent's
    /// object could not be removed from the object server.
    pub async fn unregister(self) -> crate::Result<()> {
        drop(self.reregister_stop);

        let unregistered = async {
            let proxy = AgentManagerProxy::new(&self.conn).await.map_err(|e| {
                ConnectionError::DbusOperation {
                    context: "creating AgentManager proxy for unregistration".into(),
                    source: e,
                }
            })?;
            proxy.unregister().await.map_err(unregistration_error)
        }
        .await;

        self.conn
            .object_server()
            .remove::<SecretAgentInterface, _>(&*self.object_path)
            .await
            .map_err(|e| ConnectionError::DbusOperation {
                context: format!("removing SecretAgent interface at {}", self.object_path),
                source: e,
            })?;

        unregistered?;
        debug!("Unregistered secret agent '{}'", self.identifier);
        Ok(())
    }

    /// Returns a mutable reference to the cancellation stream.
    ///
    /// Yields [`CancelReason`] items when NetworkManager calls
    /// `CancelGetSecrets` for an in-flight request. By the time the
    /// consumer receives this event, the agent has already replied to
    /// NetworkManager.
    ///
    /// Use with [`StreamExt::next()`](futures::StreamExt::next):
    ///
    /// ```ignore
    /// while let Some(reason) = handle.cancellations().next().await {
    ///     println!("cancelled: {}", reason.setting_name);
    /// }
    /// ```
    pub fn cancellations(&mut self) -> &mut mpsc::UnboundedReceiver<CancelReason> {
        &mut self.cancel_rx
    }

    /// Returns a mutable reference to the save/delete event stream.
    ///
    /// Yields [`SecretStoreEvent`] items when NetworkManager sends
    /// `SaveSecrets` or `DeleteSecrets`. These are informational — the agent
    /// always acknowledges them immediately.
    pub fn store_events(&mut self) -> &mut mpsc::UnboundedReceiver<SecretStoreEvent> {
        &mut self.store_rx
    }

    /// Returns a mutable reference to the re-registration event stream.
    ///
    /// Yields [`SecretRegistrationEvent`] items when the agent was built with
    /// [`with_auto_reregister(true)`](SecretAgentBuilder::with_auto_reregister)
    /// and NetworkManager restarted. Otherwise the stream ends without
    /// yielding.
    pub fn registration_events(&mut self) -> &mut mpsc::UnboundedReceiver<SecretRegistrationEvent> {
        &mut self.registration_rx
    }

    /// Waits for the next item from the cancellation, store, or
    /// re-registration stream.
    ///
    /// [`cancellations()`](Self::cancellations),
    /// [`store_events()`](Self::store_events), and
    /// [`registration_events()`](Self::registration_events) each borrow the
    /// handle mutably, so only one of them can be awaited at a time. This
    /// method waits on all three, so a single `select!` arm next to the
    /// request stream handles them. Dropping the future before it completes
    /// loses no items. An item read here is not yielded by its own stream
    /// accessor, and the reverse.
    ///
    /// Returns `None` once all three streams have ended. Without
    /// [`with_auto_reregister(true)`](SecretAgentBuilder::with_auto_reregister)
    /// the re-registration stream ends without yielding, and cancellation and
    /// store events are still returned.
    ///
    /// ```no_run
    /// use futures::StreamExt;
    /// use nmrs::agent::{SecretAgent, SecretAgentEvent};
    ///
    /// # async fn run() -> nmrs::Result<()> {
    /// let (mut handle, mut requests) = SecretAgent::builder()
    ///     .with_auto_reregister(true)
    ///     .register()
    ///     .await?;
    ///
    /// loop {
    ///     tokio::select! {
    ///         req = requests.next() => match req {
    ///             Some(req) => req.responder.no_secrets().await?,
    ///             None => break,
    ///         },
    ///         Some(event) = handle.next_event() => match event {
    ///             SecretAgentEvent::Cancellation(reason) => {
    ///                 println!("cancelled: {}", reason.setting_name);
    ///             }
    ///             SecretAgentEvent::Registration(event) => println!("{event:?}"),
    ///             _ => {}
    ///         },
    ///     }
    /// }
    ///
    /// handle.unregister().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn next_event(&mut self) -> Option<SecretAgentEvent> {
        let cancellations = self.cancel_rx.by_ref().map(SecretAgentEvent::Cancellation);
        let store = self.store_rx.by_ref().map(SecretAgentEvent::Store);
        let registration = self
            .registration_rx
            .by_ref()
            .map(SecretAgentEvent::Registration);
        stream::select(stream::select(cancellations, store), registration)
            .next()
            .await
    }
}

/// An item from one of a [`SecretAgentHandle`]'s event streams.
///
/// Returned by [`SecretAgentHandle::next_event()`].
#[non_exhaustive]
#[derive(Debug)]
pub enum SecretAgentEvent {
    /// NetworkManager cancelled an in-flight request. Wraps the item type of
    /// [`SecretAgentHandle::cancellations()`].
    Cancellation(CancelReason),
    /// NetworkManager sent `SaveSecrets` or `DeleteSecrets`. Wraps the item
    /// type of [`SecretAgentHandle::store_events()`].
    Store(SecretStoreEvent),
    /// An automatic re-registration attempt finished. Wraps the item type of
    /// [`SecretAgentHandle::registration_events()`].
    Registration(SecretRegistrationEvent),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_manager_errors_map_to_public_lifecycle_failures() {
        let cases = [
            (
                "org.freedesktop.NetworkManager.AgentManager.PermissionDenied",
                Some("An agent with this ID is already registered for this user."),
                AgentManagerFailure::AlreadyRegistered,
            ),
            (
                "org.freedesktop.NetworkManager.AgentManager.PermissionDenied",
                Some("Not authorized"),
                AgentManagerFailure::Registration,
            ),
            (
                "org.freedesktop.NetworkManager.AgentManager.InvalidIdentifier",
                Some("Identifier contains invalid character ':'"),
                AgentManagerFailure::Registration,
            ),
            (
                "org.freedesktop.NetworkManager.AgentManager.NotRegistered",
                None,
                AgentManagerFailure::NotRegistered,
            ),
            (
                "org.freedesktop.DBus.Error.NoReply",
                Some("timed out"),
                AgentManagerFailure::Other,
            ),
        ];

        for (name, detail, expected) in cases {
            assert_eq!(classify_agent_manager_failure(name, detail), expected);
        }
    }

    #[test]
    fn defaults_match_networkmanager_secret_agent_contract() {
        let builder = SecretAgentBuilder::default();

        assert_eq!(builder.object_path, DEFAULT_OBJECT_PATH);
        assert_eq!(builder.identifier, DEFAULT_IDENTIFIER);
        assert_eq!(builder.capabilities, SecretAgentCapabilities::VPN_HINTS);
        assert_eq!(builder.queue_depth, DEFAULT_QUEUE_DEPTH);
        assert!(!builder.auto_reregister);
    }

    #[test]
    fn builder_methods_replace_every_registration_option() {
        let builder = SecretAgent::builder()
            .with_identifier("org.example.nmrs.agent")
            .with_capabilities(SecretAgentCapabilities::empty())
            .with_object_path("/org/example/nmrs/Agent")
            .with_queue_depth(7)
            .with_auto_reregister(true);

        assert_eq!(builder.identifier, "org.example.nmrs.agent");
        assert_eq!(builder.capabilities, SecretAgentCapabilities::empty());
        assert_eq!(builder.object_path, "/org/example/nmrs/Agent");
        assert_eq!(builder.queue_depth, 7);
        assert!(builder.auto_reregister);
    }

    /// A private peer-to-peer connection pair over a socketpair, so the tests
    /// never depend on the host's session bus. The agent serves its object on
    /// the first connection; the second stands in for the bus and answers
    /// anything it does not serve with a D-Bus error.
    async fn connection_pair() -> (Connection, Connection) {
        let (agent_socket, peer_socket) =
            std::os::unix::net::UnixStream::pair().expect("socketpair");
        // Serving an interface at build time makes `build()` wait until the
        // peer's object server is listening, so a call can't arrive before it
        // subscribes and be dropped without a reply.
        let peer = zbus::connection::Builder::unix_stream(peer_socket)
            .server(zbus::Guid::generate())
            .expect("p2p server guid")
            .p2p()
            .serve_at("/", StandInBus)
            .expect("serving the stand-in bus")
            .build();
        let agent = zbus::connection::Builder::unix_stream(agent_socket)
            .p2p()
            .method_timeout(std::time::Duration::from_secs(5))
            .build();
        let (peer, agent) = futures::join!(peer, agent);
        let peer = peer.expect("p2p server connection");
        let agent = agent.expect("p2p client connection");
        (agent, peer)
    }

    struct StandInBus;

    #[zbus::interface(name = "org.freedesktop.nmrs.test.StandInBus")]
    impl StandInBus {}

    async fn serve_agent(conn: &Connection, object_path: &str) -> SecretAgentHandle {
        let (request_tx, _request_rx) = mpsc::channel(DEFAULT_QUEUE_DEPTH);
        let (cancel_tx, cancel_rx) = mpsc::unbounded();
        let (store_tx, store_rx) = mpsc::unbounded();
        let (_registration_tx, registration_rx) = mpsc::unbounded();

        conn.object_server()
            .at(
                object_path,
                SecretAgentInterface {
                    request_tx,
                    cancel_tx,
                    store_tx,
                    pending: Arc::new(Mutex::new(HashMap::new())),
                    next_request_id: AtomicU64::new(1),
                    response_timeout:
                        crate::types::constants::timeouts::secret_agent_response_timeout(),
                },
            )
            .await
            .expect("serving the agent interface");

        SecretAgentHandle {
            conn: conn.clone(),
            identifier: DEFAULT_IDENTIFIER.to_owned(),
            capabilities: SecretAgentCapabilities::VPN_HINTS,
            object_path: object_path.to_owned(),
            cancel_rx,
            store_rx,
            registration_rx,
            reregister_stop: None,
        }
    }

    /// Whether the agent interface is currently served at `path` on `conn`.
    async fn agent_served_at(conn: &Connection, path: &str) -> bool {
        conn.object_server()
            .interface::<_, SecretAgentInterface>(path)
            .await
            .is_ok()
    }

    /// Introspects `path` on the agent connection from its peer. Calling
    /// `Introspect` on the connection that serves the object hangs
    /// intermittently on zbus 5 when several tests do it concurrently.
    async fn introspect(peer: &Connection, path: &str) -> String {
        zbus::fdo::IntrospectableProxy::builder(peer)
            .destination("org.freedesktop.NetworkManager.nmrs.Agent")
            .expect("destination")
            .path(path.to_owned())
            .expect("object path")
            .build()
            .await
            .expect("introspectable proxy")
            .introspect()
            .await
            .unwrap_or_default()
    }

    async fn exported_nodes(peer: &Connection) -> Vec<String> {
        introspect(peer, "/")
            .await
            .lines()
            .filter(|line| line.trim_start().starts_with("<node name="))
            .map(|line| line.trim().to_owned())
            .collect()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn unregister_releases_the_agent_object_path() {
        let (conn, _peer) = connection_pair().await;
        let handle = serve_agent(&conn, DEFAULT_OBJECT_PATH).await;
        assert!(agent_served_at(&conn, DEFAULT_OBJECT_PATH).await);

        // The peer is not NetworkManager, so `Unregister` fails; the object
        // path must be released regardless.
        assert!(handle.unregister().await.is_err());

        assert!(!agent_served_at(&conn, DEFAULT_OBJECT_PATH).await);
    }

    // zbus 5 removes the agent interface but leaves the auto-created ancestor
    // nodes (`/org`, `/org/freedesktop`, ...) in the object tree. zbus 6 prunes
    // them (z-galaxy/zbus#1916); enable this once nmrs is on zbus 6.
    #[ignore = "needs zbus 6: ObjectServer::remove prunes empty ancestor nodes"]
    #[tokio::test(flavor = "multi_thread")]
    async fn unregister_leaves_no_objects_exported_on_the_agent_connection() {
        let (conn, peer) = connection_pair().await;
        let handle = serve_agent(&conn, DEFAULT_OBJECT_PATH).await;

        assert!(handle.unregister().await.is_err());

        assert_eq!(exported_nodes(&peer).await, Vec::<String>::new());
    }

    struct EventSenders {
        cancellations: mpsc::UnboundedSender<CancelReason>,
        store_events: mpsc::UnboundedSender<SecretStoreEvent>,
        registration_events: mpsc::UnboundedSender<SecretRegistrationEvent>,
    }

    impl EventSenders {
        fn send(&self, event: SecretAgentEvent) {
            match event {
                SecretAgentEvent::Cancellation(reason) => {
                    self.cancellations.unbounded_send(reason).unwrap()
                }
                SecretAgentEvent::Store(event) => self.store_events.unbounded_send(event).unwrap(),
                SecretAgentEvent::Registration(event) => {
                    self.registration_events.unbounded_send(event).unwrap()
                }
            }
        }
    }

    /// A handle whose cancellation, store, and re-registration streams are fed
    /// by the returned senders instead of NetworkManager.
    fn handle_with_event_senders(conn: &Connection) -> (SecretAgentHandle, EventSenders) {
        let (cancellations, cancel_rx) = mpsc::unbounded();
        let (store_events, store_rx) = mpsc::unbounded();
        let (registration_events, registration_rx) = mpsc::unbounded();
        let handle = SecretAgentHandle {
            conn: conn.clone(),
            identifier: DEFAULT_IDENTIFIER.to_owned(),
            capabilities: SecretAgentCapabilities::VPN_HINTS,
            object_path: DEFAULT_OBJECT_PATH.to_owned(),
            cancel_rx,
            store_rx,
            registration_rx,
            reregister_stop: None,
        };
        let senders = EventSenders {
            cancellations,
            store_events,
            registration_events,
        };
        (handle, senders)
    }

    fn connection_path() -> zvariant::OwnedObjectPath {
        zvariant::OwnedObjectPath::try_from("/org/freedesktop/NetworkManager/Settings/1")
            .expect("valid object path")
    }

    fn cancel_reason(setting_name: &str) -> CancelReason {
        CancelReason {
            connection_path: connection_path(),
            setting_name: setting_name.to_owned(),
        }
    }

    #[test]
    fn public_agent_futures_are_send() {
        fn assert_send<T: Send>(_: T) {}
        let _ = |mut handle: SecretAgentHandle| {
            assert_send(handle.next_event());
            assert_send(handle.reregister());
            assert_send(handle.unregister());
        };
        let _ = |agent: SecretAgentBuilder| assert_send(agent.register());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn next_event_returns_events_from_all_three_streams() {
        let (conn, _peer) = connection_pair().await;
        let (mut handle, senders) = handle_with_event_senders(&conn);

        senders.send(SecretAgentEvent::Cancellation(cancel_reason("vpn")));
        senders.send(SecretAgentEvent::Store(SecretStoreEvent::Save {
            connection_path: connection_path(),
        }));
        senders.send(SecretAgentEvent::Registration(
            SecretRegistrationEvent::Reregistered,
        ));

        let mut events = Vec::new();
        for _ in 0..3 {
            events.push(handle.next_event().await.expect("agent event"));
        }

        assert!(events.iter().any(|event| matches!(
            event,
            SecretAgentEvent::Cancellation(reason) if reason.setting_name == "vpn"
        )));
        assert!(events.iter().any(|event| matches!(
            event,
            SecretAgentEvent::Store(SecretStoreEvent::Save { .. })
        )));
        assert!(events.iter().any(|event| matches!(
            event,
            SecretAgentEvent::Registration(SecretRegistrationEvent::Reregistered)
        )));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn next_event_loses_nothing_when_a_pending_call_is_dropped() {
        let (conn, _peer) = connection_pair().await;
        let (mut handle, senders) = handle_with_event_senders(&conn);

        assert!(
            futures::poll!(Box::pin(handle.next_event())).is_pending(),
            "no event is queued yet"
        );

        for setting_name in ["first", "second"] {
            senders.send(SecretAgentEvent::Cancellation(cancel_reason(setting_name)));
        }

        let mut names = Vec::new();
        for _ in 0..2 {
            match handle.next_event().await {
                Some(SecretAgentEvent::Cancellation(reason)) => names.push(reason.setting_name),
                other => panic!("expected cancellation event, got {other:?}"),
            }
        }

        assert_eq!(names, ["first", "second"]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn next_event_continues_after_the_registration_stream_closes() {
        let (conn, _peer) = connection_pair().await;
        let (mut handle, senders) = handle_with_event_senders(&conn);

        // Without auto re-registration the re-registration event stream is
        // closed from the start.
        senders.registration_events.close_channel();
        assert!(
            futures::poll!(Box::pin(handle.next_event())).is_pending(),
            "a closed registration stream alone doesn't end next_event"
        );
        senders.send(SecretAgentEvent::Cancellation(cancel_reason("vpn")));

        assert!(matches!(
            handle.next_event().await,
            Some(SecretAgentEvent::Cancellation(_))
        ));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn next_event_ends_once_all_three_streams_close() {
        let (conn, _peer) = connection_pair().await;
        let (mut handle, senders) = handle_with_event_senders(&conn);

        drop(senders);

        assert!(handle.next_event().await.is_none());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn unregister_releases_a_custom_object_path() {
        let (conn, _peer) = connection_pair().await;
        let handle = serve_agent(&conn, "/org/example/nmrs/Agent").await;
        assert!(agent_served_at(&conn, "/org/example/nmrs/Agent").await);

        assert!(handle.unregister().await.is_err());

        assert!(!agent_served_at(&conn, "/org/example/nmrs/Agent").await);
    }
}
