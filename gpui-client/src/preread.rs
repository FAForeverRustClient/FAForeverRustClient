//! Reads the client's own program file once, shortly after the start.
//!
//! Windows loads a program's pages from disk only when they are first used.
//! After a cold start, the first visit to a tab therefore waited for the disk:
//! on an SSD about 40 ms for Replays instead of 10, on a hard disk far longer.
//! Read once in the background, the whole file is in the system's file cache
//! by then. That cache is free memory Windows takes back when it needs it, so
//! the client itself does not grow.

use std::io::Read;
use std::time::{Duration, Instant};

use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN,
};

/// What the first screen still loads goes first.
const AFTER: Duration = Duration::from_millis(500);
const CHUNK: usize = 1024 * 1024;

pub fn start() {
    let started = std::thread::Builder::new()
        .name("preread".into())
        .spawn(|| {
            std::thread::sleep(AFTER);
            // Anything else that wants the disk or the processor goes first.
            // SAFETY: the handle of the running thread is always valid.
            if let Err(error) =
                unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) }
            {
                tracing::debug!(%error, "program file is read ahead at normal priority");
            }
            let begin = Instant::now();
            match read_program() {
                Ok(bytes) => {
                    tracing::debug!(bytes, elapsed = ?begin.elapsed(), "program file read ahead");
                }
                Err(error) => tracing::debug!(%error, "program file not read ahead"),
            }
        });
    if let Err(error) = started {
        tracing::debug!(%error, "program file not read ahead");
    }
}

fn read_program() -> std::io::Result<usize> {
    let mut file = std::fs::File::open(std::env::current_exe()?)?;
    let mut chunk = vec![0; CHUNK];
    let mut bytes = 0;
    loop {
        match file.read(&mut chunk)? {
            0 => return Ok(bytes),
            read => bytes += read,
        }
    }
}
