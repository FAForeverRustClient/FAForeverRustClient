//! Keeping the client reachable while the browser has the sign-in.
//!
//! The browser hands the sign-in back over the loopback, to a client that is
//! in the background at that moment. Android cuts a background app off the
//! network, its own loopback listener included: the browser's connection is
//! dropped without an answer and the page loads for ever. Coming back to the
//! client does not help, as that puts the browser in the background and cuts
//! it off instead. So the shell names a hold there ([`set_hold`]), which runs
//! a foreground service for as long as a sign-in waits.
//!
//! No other platform sets one, and there a [`Hold`] does nothing.

use std::sync::{Arc, Mutex, OnceLock, PoisonError};

type Switch = Arc<dyn Fn(bool) + Send + Sync>;

static HOLD: OnceLock<Holds> = OnceLock::new();

/// Call `switch` with `true` when a sign-in starts to wait and with `false`
/// when none does any more. Set once at start-up, by the Android shell; a
/// later call is ignored.
pub fn set_hold(switch: Switch) {
    let _ = HOLD.set(Holds::new(switch));
}

/// The switch, and how many sign-ins need it on: a second attempt can start
/// before the first has given up, and must not lose the hold when it does.
#[derive(Clone)]
struct Holds {
    switch: Switch,
    waiting: Arc<Mutex<usize>>,
}

impl Holds {
    fn new(switch: Switch) -> Self {
        Self {
            switch,
            waiting: Arc::default(),
        }
    }

    /// The count stays locked while the switch is thrown, so that two changes
    /// cannot reach the shell in the wrong order.
    fn add(&self) {
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        *waiting += 1;
        if *waiting == 1 {
            (self.switch)(true);
        }
    }

    fn remove(&self) {
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        *waiting -= 1;
        if *waiting == 0 {
            (self.switch)(false);
        }
    }
}

/// Keeps the client reachable until it is dropped.
pub(crate) struct Hold(Option<Holds>);

impl Hold {
    /// Returns once the hold is on, so before the browser is opened. The
    /// switch waits for the shell, hence the blocking thread.
    pub(crate) async fn start() -> Self {
        Self::on(HOLD.get().cloned()).await
    }

    async fn on(holds: Option<Holds>) -> Self {
        let Some(holds) = holds else {
            return Self(None);
        };
        // Made before the wait: a sign-in given up during it still lets go,
        // and only after the switch has been thrown.
        let added = holds.clone();
        let task = tokio::task::spawn_blocking(move || {
            added.add();
            Self(Some(added))
        });
        task.await.unwrap_or(Self(None))
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        if let Some(holds) = self.0.take() {
            std::thread::spawn(move || holds.remove());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Hold, Holds};
    use std::sync::{mpsc, Arc};
    use std::time::Duration;

    #[tokio::test]
    async fn the_hold_lasts_until_the_last_sign_in_is_over() {
        let (sender, thrown) = mpsc::channel();
        let holds = Holds::new(Arc::new(move |on| sender.send(on).unwrap()));

        let first = Hold::on(Some(holds.clone())).await;
        assert_eq!(thrown.try_recv(), Ok(true), "on before the browser opens");
        let second = Hold::on(Some(holds)).await;

        drop(first);
        assert!(
            thrown.recv_timeout(Duration::from_millis(100)).is_err(),
            "the second sign-in still waits"
        );
        drop(second);
        assert_eq!(thrown.recv_timeout(Duration::from_secs(5)), Ok(false));
    }

    #[tokio::test]
    async fn without_a_shell_that_needs_it_nothing_is_held() {
        assert!(Hold::on(None).await.0.is_none());
    }
}
