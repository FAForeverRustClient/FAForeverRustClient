//! Serialize local preferences off the UI thread, in submission order.
//! Two snapshots for the same file must never race over its temporary file.
use std::cell::Cell;
use std::future::Future;
use std::time::Duration;

use gpui_kit::{App, Global, Task};

#[derive(Default)]
struct Saves(Cell<Option<Task<()>>>);
impl Global for Saves {}

pub fn install(cx: &mut App) {
    cx.set_global(Saves::default());
}

pub fn enqueue(cx: &App, save: impl FnOnce() + Send + 'static) {
    if !cx.has_global::<Saves>() {
        return save();
    }
    enqueue_async(cx, async move { save() });
}

pub fn enqueue_async(cx: &App, save: impl Future<Output = ()> + Send + 'static) {
    let Some(saves) = cx.try_global::<Saves>() else {
        cx.background_executor().spawn(save).detach();
        return;
    };
    let previous = saves.0.take();
    saves.0.set(Some(cx.background_executor().spawn(async move {
        if let Some(previous) = previous {
            previous.await;
        }
        save.await;
    })));
}

/// GPUI limits the futures returned by quit hooks to 200 ms in total.
/// Drain the queue during the synchronous part of shutdown, when no more
/// input is accepted. Its jobs use only background workers and the core,
/// never the UI thread. Bound the wait in case a drive stops responding.
pub fn finish(cx: &App) {
    let Some(last) = cx.try_global::<Saves>().and_then(|saves| saves.0.take()) else {
        return;
    };
    if cx
        .foreground_executor()
        .block_with_timeout(Duration::from_secs(5), last)
        .is_err()
    {
        tracing::warn!("timed out saving local preferences at shutdown");
    }
}
