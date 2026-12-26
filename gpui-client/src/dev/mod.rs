//! Development tools, in debug builds only: the inspector F9 opens over the
//! client, recordings of a session, and the settings in `.env.local`. The
//! counterpart of `ui/src/dev`, whose recordings have the same format, so
//! one made in either client plays in the other.
//!
//! The text here is English and in no catalogue: players never see it.

mod env;
mod inspector;
mod playback;
mod recording;
mod redact;
mod state_diff;
mod traffic;

use std::cell::{Cell, RefCell};
use std::sync::Arc;

use faf_domain::{AppCommand, AppEvent, AppState};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

pub use env::load as load_env;
pub use inspector::Inspector;
use traffic::Traffic;

/// The core's end of the tools: it reports what crosses it, and shows a
/// recorded state in place of the real one while a recording is open.
pub struct Tap {
    feed: Feed,
    received: Cell<Option<UnboundedReceiver<Traffic>>>,
    /// The state the traffic starts from.
    first: Arc<AppState>,
    recorded: RefCell<Option<Box<AppState>>>,
}

/// Reports traffic from any thread, in order.
#[derive(Clone)]
pub struct Feed(UnboundedSender<Traffic>);

impl Feed {
    pub fn command(&self, command: &AppCommand) {
        let _ = self.0.send(Traffic::Command(Arc::new(command.clone())));
    }

    pub fn event(&self, event: Arc<AppEvent>) {
        let _ = self.0.send(Traffic::Event(event));
    }

    /// Events were missed: this is the state after them.
    pub fn snapshot(&self, state: AppState) {
        let _ = self.0.send(Traffic::Snapshot(Arc::new(state)));
    }
}

impl Tap {
    pub fn new(first: AppState) -> Self {
        let (sender, received) = unbounded_channel();
        Self {
            feed: Feed(sender),
            received: Cell::new(Some(received)),
            first: Arc::new(first),
            recorded: RefCell::new(None),
        }
    }

    pub fn feed(&self) -> Feed {
        self.feed.clone()
    }

    /// Whether a recording is on screen. Commands are then listed, never
    /// carried out.
    pub fn playing(&self) -> bool {
        self.recorded.borrow().is_some()
    }

    /// Read from the recorded state, or give `read` back when there is none.
    pub fn read<T, F: FnOnce(&AppState) -> T>(&self, read: F) -> Result<T, F> {
        match self.recorded.borrow().as_deref() {
            Some(state) => Ok(read(state)),
            None => Err(read),
        }
    }

    fn show(&self, state: Option<Box<AppState>>) {
        self.recorded.replace(state);
    }
}
