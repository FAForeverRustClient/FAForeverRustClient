//! A Windows process held by its handle, and text the way Windows takes it.
//!
//! Shared by whatever has to follow a process it is not the parent of: the
//! launcher, for a game the Steam status helper started, that helper, the
//! borderless window and the companion programs. By handle rather than by
//! process id, because Windows hands the id of a process that has gone to
//! another one, but not while a handle to the first is open.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt as _;
use std::os::windows::io::{AsRawHandle, FromRawHandle as _, OwnedHandle, RawHandle};

/// From `winnt.h`: the rights to wait on a process, to end it, and to ask when
/// it ran.
const SYNCHRONIZE: u32 = 0x0010_0000;
pub(crate) const PROCESS_TERMINATE: u32 = 0x0001;
pub(crate) const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
/// From `winbase.h`.
const WAIT_TIMEOUT: u32 = 0x0000_0102;

#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(access: u32, inherit: i32, process_id: u32) -> RawHandle;
    fn GetProcessId(process: RawHandle) -> u32;
    fn WaitForSingleObject(handle: RawHandle, milliseconds: u32) -> u32;
    fn TerminateProcess(process: RawHandle, exit_code: u32) -> i32;
    fn GetExitCodeProcess(process: RawHandle, exit_code: *mut u32) -> i32;
}

#[derive(Debug)]
pub(crate) struct Process {
    handle: OwnedHandle,
    id: u32,
}

impl Process {
    /// Hold the running process `id`, to wait for it.
    pub(crate) fn open(id: u32) -> std::io::Result<Self> {
        Self::open_with(id, 0)
    }

    /// [`Self::open`], for what `access` allows as well: [`Self::end`] needs
    /// [`PROCESS_TERMINATE`].
    pub(crate) fn open_with(id: u32, access: u32) -> std::io::Result<Self> {
        // Sound: plain integer arguments; a failure returns a null handle.
        let handle = unsafe { OpenProcess(SYNCHRONIZE | access, 0, id) };
        if handle.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        // Sound: a handle just opened, which nothing else owns.
        let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
        Ok(Self { handle, id })
    }

    pub(crate) fn id(&self) -> u32 {
        self.id
    }

    /// Wait up to `milliseconds` for it to end. Anything but a timeout counts
    /// as ended: it exited, or the handle stopped being waitable, and either
    /// way nothing will be heard from it again.
    pub(crate) fn still_running_after(&self, milliseconds: u32) -> bool {
        // Sound: an open process handle with `SYNCHRONIZE` access.
        unsafe { WaitForSingleObject(self.as_raw_handle(), milliseconds) == WAIT_TIMEOUT }
    }

    /// The exit code of a process that has ended, signed as the standard
    /// library gives it. `None` when it cannot be read, as through a handle
    /// opened without [`PROCESS_QUERY_LIMITED_INFORMATION`]. A process still
    /// running answers 259 like one that ended with it, so ask
    /// [`Self::still_running_after`] first.
    pub(crate) fn exit_code(&self) -> Option<i32> {
        let mut code = 0;
        // Sound: an open process handle and a place for the answer, which is
        // only read when the call says it wrote one.
        let read = unsafe { GetExitCodeProcess(self.as_raw_handle(), &mut code) } != 0;
        read.then_some(code as i32)
    }

    /// End it, without waiting until it is gone. One that had ended by itself
    /// is no failure.
    pub(crate) fn end(&self) -> std::io::Result<()> {
        // Sound: an open process handle with `PROCESS_TERMINATE` access.
        if unsafe { TerminateProcess(self.as_raw_handle(), 1) } != 0 {
            return Ok(());
        }
        let error = std::io::Error::last_os_error();
        if self.still_running_after(0) {
            Err(error)
        } else {
            Ok(())
        }
    }
}

/// A process handle with full access, as whoever started the process gets it.
impl From<OwnedHandle> for Process {
    fn from(handle: OwnedHandle) -> Self {
        // Sound: an open process handle.
        let id = unsafe { GetProcessId(handle.as_raw_handle()) };
        Self { handle, id }
    }
}

impl AsRawHandle for Process {
    fn as_raw_handle(&self) -> RawHandle {
        self.handle.as_raw_handle()
    }
}

/// Text as the wide Windows calls take it: UTF-16, ending in a NUL.
pub(crate) fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain(std::iter::once(0)).collect()
}
