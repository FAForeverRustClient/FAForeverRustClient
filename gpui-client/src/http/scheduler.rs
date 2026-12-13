//! Network admission for pictures. The permit is handed to whichever waiting
//! picture is visible when a slot opens. Never interrupt an active transfer.
use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::{Global, Resource};
use tokio::sync::{oneshot, OwnedSemaphorePermit, Semaphore};

#[derive(Default, Clone, Copy)]
pub(crate) struct Totals {
    pub disk_hits: u64,
    pub disk_misses: u64,
    pub downloads: u64,
    pub decoded: u64,
    pub processing: Duration,
    pub waiting: usize,
    pub active: usize,
}

struct Waiting {
    source: Resource,
    reply: oneshot::Sender<OwnedSemaphorePermit>,
}

#[derive(Default)]
struct State {
    waiting: VecDeque<Waiting>,
    visible: HashSet<Resource>,
    totals: Totals,
}

impl State {
    fn next(&mut self) -> Option<Waiting> {
        let first = self
            .waiting
            .iter()
            .position(|job| self.visible.contains(&job.source));
        self.waiting.remove(first.unwrap_or(0))
    }
}

#[derive(Clone)]
pub(crate) struct Scheduler {
    state: Arc<Mutex<State>>,
    pub(super) slots: Arc<Semaphore>,
}

impl Global for Scheduler {}

impl Scheduler {
    pub(super) fn new(slots: Arc<Semaphore>) -> Self {
        Self {
            slots,
            state: Default::default(),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn visible(&self, sources: impl Iterator<Item = Resource>) {
        let mut state = self.state();
        state.visible.clear();
        state.visible.extend(sources);
    }

    pub(super) fn disk_result(&self, hit: bool) {
        let mut state = self.state();
        if hit {
            state.totals.disk_hits += 1;
        } else {
            state.totals.disk_misses += 1;
        }
    }

    pub(super) fn decoded(&self, work: Duration) {
        let mut state = self.state();
        state.totals.decoded += 1;
        state.totals.processing += work;
    }

    pub(crate) fn snapshot(&self) -> Totals {
        let state = self.state();
        Totals {
            waiting: state
                .waiting
                .iter()
                .filter(|job| !job.reply.is_closed())
                .count(),
            active: super::PICTURE_SLOTS - self.slots.available_permits(),
            ..state.totals
        }
    }

    pub(super) async fn acquire(&self, url: &str) -> anyhow::Result<OwnedSemaphorePermit> {
        let (reply, result) = oneshot::channel();
        {
            let mut state = self.state();
            if state.waiting.is_empty() {
                if let Ok(permit) = self.slots.clone().try_acquire_owned() {
                    state.totals.downloads += 1;
                    return Ok(permit);
                }
                // One dispatcher waits on the semaphore, independent of any
                // particular request. A cancelled waiter cannot strand others.
                let scheduler = self.clone();
                tokio::spawn(async move {
                    while let Ok(permit) = scheduler.slots.clone().acquire_owned().await {
                        let mut state = scheduler.state();
                        if let Some(job) = state.next() {
                            if job.reply.send(permit).is_ok() {
                                state.totals.downloads += 1;
                            }
                        }
                        if state.waiting.is_empty() {
                            break;
                        }
                    }
                });
            }
            state.waiting.push_back(Waiting {
                source: Resource::Uri(url.to_owned().into()),
                reply,
            });
        }
        Ok(result.await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::{poll_fn, Future};
    use std::task::Poll;

    #[test]
    fn visible_images_pass_older_waiters_and_cancellation_does_not_stall() {
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap()
            .block_on(async {
                let queue = Scheduler::new(Arc::new(Semaphore::new(1)));
                let active = queue.acquire("active").await.unwrap();
                let mut old = Box::pin(queue.acquire("old"));
                let mut cancelled = Box::pin(queue.acquire("cancelled"));
                let mut visible = Box::pin(queue.acquire("visible"));
                poll_fn(|cx| {
                    assert!(old.as_mut().poll(cx).is_pending());
                    assert!(cancelled.as_mut().poll(cx).is_pending());
                    assert!(visible.as_mut().poll(cx).is_pending());
                    Poll::Ready(())
                })
                .await;
                drop(cancelled);
                queue.visible(
                    ["cancelled", "visible"]
                        .map(|url| Resource::Uri(url.into()))
                        .into_iter(),
                );
                assert_eq!(queue.snapshot().waiting, 2);
                drop(active);
                let timeout = Duration::from_secs(2);
                let first = tokio::time::timeout(timeout, visible)
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(queue.snapshot().waiting, 1);
                drop(first);
                drop(tokio::time::timeout(timeout, old).await.unwrap().unwrap());
                assert_eq!(queue.snapshot().waiting, 0);
                assert_eq!(queue.snapshot().downloads, 3);
            });
    }
}
