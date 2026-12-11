//! Automatic secret agent re-registration after NetworkManager restarts.

use std::pin::pin;
use std::time::Duration;

use futures::channel::{mpsc, oneshot};
use futures::future::{self, Either};
use futures::{Stream, StreamExt};
use log::{debug, warn};
use zbus::Connection;

use crate::ConnectionError;

const NM_BUS_NAME: &str = "org.freedesktop.NetworkManager";
const REREGISTER_INITIAL_BACKOFF: Duration = Duration::from_secs(1);
const REREGISTER_MAX_BACKOFF: Duration = Duration::from_secs(60);

/// Outcome of an automatic re-registration attempt.
///
/// Yielded by [`SecretAgentHandle::registration_events()`](super::SecretAgentHandle::registration_events),
/// and by [`SecretAgentHandle::next_event()`](super::SecretAgentHandle::next_event) as
/// [`SecretAgentEvent::Registration`](super::SecretAgentEvent::Registration),
/// when the agent was built with
/// [`with_auto_reregister(true)`](super::SecretAgentBuilder::with_auto_reregister).
#[non_exhaustive]
#[derive(Debug)]
pub enum SecretRegistrationEvent {
    /// The agent is registered with the NetworkManager instance that just
    /// started.
    Reregistered,
    /// An attempt failed. Another follows after a backoff, or as soon as
    /// NetworkManager's bus name gets a new owner.
    Failed {
        /// Why NetworkManager did not accept the registration.
        error: ConnectionError,
    },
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
                warn!("Secret agent re-registration failed, retrying in {delay:?}: {error}");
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

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    use tokio::time::Instant;

    use super::*;

    struct Harness {
        owners: mpsc::UnboundedSender<bool>,
        events: mpsc::UnboundedReceiver<SecretRegistrationEvent>,
        attempts: Arc<Mutex<Vec<Instant>>>,
        stop: Option<oneshot::Sender<()>>,
        task: tokio::task::JoinHandle<()>,
    }

    /// Runs the re-registration loop against a fake bus. Each attempt takes
    /// the next result from `results` and succeeds once they run out.
    fn harness(results: Vec<crate::Result<()>>) -> Harness {
        let (owners_tx, owners_rx) = mpsc::unbounded();
        let (events_tx, events_rx) = mpsc::unbounded();
        let (stop_tx, stop_rx) = oneshot::channel();
        let attempts = Arc::new(Mutex::new(Vec::new()));
        let results = Arc::new(Mutex::new(VecDeque::from(results)));

        let recorded = attempts.clone();
        let register = move || {
            recorded.lock().unwrap().push(Instant::now());
            let result = results.lock().unwrap().pop_front().unwrap_or(Ok(()));
            future::ready(result)
        };
        let task = tokio::spawn(run_reregistration(owners_rx, register, events_tx, stop_rx));

        Harness {
            owners: owners_tx,
            events: events_rx,
            attempts,
            stop: Some(stop_tx),
            task,
        }
    }

    fn registration_failure() -> ConnectionError {
        ConnectionError::AgentRegistration {
            context: "NetworkManager is still starting".into(),
        }
    }

    impl Harness {
        fn attempt_count(&self) -> usize {
            self.attempts.lock().unwrap().len()
        }

        async fn next_event(&mut self) -> SecretRegistrationEvent {
            self.events.next().await.expect("registration event")
        }
    }

    async fn idle() {
        tokio::time::sleep(Duration::from_secs(600)).await;
    }

    #[tokio::test(start_paused = true)]
    async fn reregister_waits_for_a_new_networkmanager_owner() {
        let mut harness = harness(vec![]);

        harness.owners.unbounded_send(false).unwrap();
        idle().await;
        assert_eq!(harness.attempt_count(), 0);

        harness.owners.unbounded_send(true).unwrap();
        assert!(matches!(
            harness.next_event().await,
            SecretRegistrationEvent::Reregistered
        ));
        idle().await;
        assert_eq!(harness.attempt_count(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn reregister_reports_failures_and_retries_with_growing_backoff() {
        let mut harness = harness(vec![
            Err(registration_failure()),
            Err(registration_failure()),
            Err(registration_failure()),
        ]);

        harness.owners.unbounded_send(true).unwrap();
        for _ in 0..3 {
            assert!(matches!(
                harness.next_event().await,
                SecretRegistrationEvent::Failed {
                    error: ConnectionError::AgentRegistration { .. }
                }
            ));
        }
        assert!(matches!(
            harness.next_event().await,
            SecretRegistrationEvent::Reregistered
        ));

        let attempts = harness.attempts.lock().unwrap().clone();
        let gaps: Vec<Duration> = attempts.windows(2).map(|w| w[1] - w[0]).collect();
        assert_eq!(
            gaps,
            [
                Duration::from_secs(1),
                Duration::from_secs(2),
                Duration::from_secs(4)
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn reregister_backoff_is_capped() {
        let mut harness = harness((0..8).map(|_| Err(registration_failure())).collect());

        harness.owners.unbounded_send(true).unwrap();
        while !matches!(
            harness.next_event().await,
            SecretRegistrationEvent::Reregistered
        ) {}

        let attempts = harness.attempts.lock().unwrap().clone();
        let longest = attempts.windows(2).map(|w| w[1] - w[0]).max();
        assert_eq!(longest, Some(REREGISTER_MAX_BACKOFF));
    }

    #[tokio::test(start_paused = true)]
    async fn reregister_treats_already_registered_as_success() {
        let mut harness = harness(vec![Err(ConnectionError::AgentAlreadyRegistered)]);

        harness.owners.unbounded_send(true).unwrap();
        assert!(matches!(
            harness.next_event().await,
            SecretRegistrationEvent::Reregistered
        ));
        idle().await;
        assert_eq!(harness.attempt_count(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn reregister_pauses_retries_while_networkmanager_is_gone() {
        let mut harness = harness(vec![Err(registration_failure())]);

        harness.owners.unbounded_send(true).unwrap();
        assert!(matches!(
            harness.next_event().await,
            SecretRegistrationEvent::Failed { .. }
        ));
        harness.owners.unbounded_send(false).unwrap();
        idle().await;
        assert_eq!(harness.attempt_count(), 1);

        let returned = Instant::now();
        harness.owners.unbounded_send(true).unwrap();
        assert!(matches!(
            harness.next_event().await,
            SecretRegistrationEvent::Reregistered
        ));
        assert_eq!(harness.attempts.lock().unwrap()[1], returned);
    }

    #[tokio::test(start_paused = true)]
    async fn reregister_retries_immediately_on_a_new_owner_during_backoff() {
        let mut harness = harness(vec![
            Err(registration_failure()),
            Err(registration_failure()),
            Err(registration_failure()),
        ]);

        harness.owners.unbounded_send(true).unwrap();
        harness.next_event().await;
        harness.next_event().await;
        harness.owners.unbounded_send(true).unwrap();
        harness.next_event().await;

        let attempts = harness.attempts.lock().unwrap().clone();
        assert_eq!(attempts[2] - attempts[1], Duration::ZERO);
        harness.next_event().await;
        let attempts = harness.attempts.lock().unwrap().clone();
        assert_eq!(attempts[3] - attempts[2], REREGISTER_INITIAL_BACKOFF);
    }

    #[tokio::test(start_paused = true)]
    async fn reregister_runs_again_after_each_restart() {
        let mut harness = harness(vec![]);

        harness.owners.unbounded_send(true).unwrap();
        harness.next_event().await;
        harness.owners.unbounded_send(false).unwrap();
        harness.owners.unbounded_send(true).unwrap();
        assert!(matches!(
            harness.next_event().await,
            SecretRegistrationEvent::Reregistered
        ));
        assert_eq!(harness.attempt_count(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn reregister_stop_ends_retries_and_closes_event_stream() {
        let mut harness = harness((0..8).map(|_| Err(registration_failure())).collect());

        harness.owners.unbounded_send(true).unwrap();
        harness.next_event().await;
        drop(harness.stop.take());
        (&mut harness.task).await.unwrap();

        idle().await;
        assert_eq!(harness.attempt_count(), 1);
        assert!(harness.events.next().await.is_none());
    }
}
