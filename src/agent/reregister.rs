//! Automatic secret agent re-registration after NetworkManager restarts.

use std::pin::pin;
use std::time::Duration;

use futures::channel::{mpsc, oneshot};
use futures::future::{self, Either};
use futures::{Stream, StreamExt};
use log::debug;
use zbus::Connection;

use crate::ConnectionError;

const NM_BUS_NAME: &str = "org.freedesktop.NetworkManager";
const REREGISTER_INITIAL_BACKOFF: Duration = Duration::from_secs(1);
const REREGISTER_MAX_BACKOFF: Duration = Duration::from_secs(60);

/// Outcome of an automatic re-registration attempt.
///
/// Yielded by [`SecretAgentHandle::registration_events()`](super::SecretAgentHandle::registration_events)
/// when the agent was built with
/// [`with_auto_reregister(true)`](super::SecretAgentBuilder::with_auto_reregister).
#[non_exhaustive]
#[derive(Debug)]
pub enum SecretRegistrationEvent {
    Reregistered,
    Failed { error: ConnectionError },
}

/// Subscribes to owner changes of NetworkManager's bus name. Each item is
/// `true` when the name has a new owner and `false` when it was released.
pub(crate) async fn name_owner_stream(
    conn: &Connection,
) -> crate::Result<impl Stream<Item = bool> + Unpin + Send + 'static> {
    let dbus =
        zbus::fdo::DBusProxy::new(conn)
            .await
            .map_err(|e| ConnectionError::DbusOperation {
                context: "creating DBus proxy for NetworkManager owner changes".into(),
                source: e,
            })?;
    let changes = dbus
        .receive_name_owner_changed_with_args(&[(0, NM_BUS_NAME)])
        .await
        .map_err(|e| ConnectionError::DbusOperation {
            context: format!("subscribing to NameOwnerChanged for {NM_BUS_NAME}"),
            source: e,
        })?;
    Ok(changes.filter_map(|signal| {
        future::ready(match signal.args() {
            Ok(args) => Some(args.new_owner.is_some()),
            Err(e) => {
                debug!("Ignoring unparsable NameOwnerChanged for {NM_BUS_NAME}: {e}");
                None
            }
        })
    }))
}

/// Re-registers through `register` whenever NetworkManager's bus name gets a
/// new owner, until `stop` resolves or `owners` ends.
///
/// A failed attempt is retried with exponential backoff while the owner is
/// present. Losing the owner pauses retries; a new owner retries at once.
pub(crate) async fn run_reregistration<S, F, Fut>(
    owners: S,
    register: F,
    events: mpsc::UnboundedSender<SecretRegistrationEvent>,
    stop: oneshot::Receiver<()>,
) where
    S: Stream<Item = bool> + Unpin,
    F: FnMut() -> Fut,
    Fut: Future<Output = crate::Result<()>>,
{
    let run = pin!(reregister_on_new_owner(owners, register, events));
    future::select(stop, run).await;
}

async fn reregister_on_new_owner<S, F, Fut>(
    mut owners: S,
    mut register: F,
    events: mpsc::UnboundedSender<SecretRegistrationEvent>,
) where
    S: Stream<Item = bool> + Unpin,
    F: FnMut() -> Fut,
    Fut: Future<Output = crate::Result<()>>,
{
    while let Some(present) = owners.next().await {
        if present && !reregister_with_backoff(&mut owners, &mut register, &events).await {
            return;
        }
    }
}

/// Retries `register` until it succeeds or the owner goes away. Returns
/// `false` when `owners` ended.
async fn reregister_with_backoff<S, F, Fut>(
    owners: &mut S,
    register: &mut F,
    events: &mpsc::UnboundedSender<SecretRegistrationEvent>,
) -> bool
where
    S: Stream<Item = bool> + Unpin,
    F: FnMut() -> Fut,
    Fut: Future<Output = crate::Result<()>>,
{
    let mut delay = REREGISTER_INITIAL_BACKOFF;
    loop {
        match register().await {
            Ok(()) | Err(ConnectionError::AgentAlreadyRegistered) => {
                let _ = events.unbounded_send(SecretRegistrationEvent::Reregistered);
                return true;
            }
            Err(error) => {
                debug!("Secret agent re-registration failed, retrying in {delay:?}: {error}");
                let _ = events.unbounded_send(SecretRegistrationEvent::Failed { error });
            }
        }

        let backoff = pin!(tokio::time::sleep(delay));
        match future::select(owners.next(), backoff).await {
            Either::Left((None, _)) => return false,
            Either::Left((Some(true), _)) => delay = REREGISTER_INITIAL_BACKOFF,
            Either::Left((Some(false), _)) => return true,
            Either::Right(_) => delay = (delay * 2).min(REREGISTER_MAX_BACKOFF),
        }
    }
}

