//! A line server on a named pipe that keeps several instances listening, for one process to hear from many.
//!
//! One thread per instance. Each loops: wait for a client (overlapped, so shutdown can interrupt), read until the
//! client closes or the deadline passes, hand every complete line to the callback, disconnect, listen again. All
//! instances exist before [`Server::new`] returns and none is ever closed while the server lives, so while one client
//! is being read the others still find a free instance. The pipe is local-only and admits only the current user.

use std::os::windows::io::OwnedHandle;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_NO_DATA, ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE,
    WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_INBOUND, ReadFile};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, ResetEvent, SetEvent, WaitForMultipleObjects};
use windows::core::PCWSTR;

use crate::Error;
use crate::handle::{own, raw, wide};
use crate::identity::SecurityDescriptor;

/// How long a client gets, from connecting, to send its lines and close. A client that connects and goes quiet is
/// cut off after this.
pub const DEFAULT_READ_TIMEOUT: Duration = Duration::from_secs(2);

/// The most instances a server may keep (255 is Windows' "unlimited").
pub const MAX_INSTANCES: usize = 254;

type OnLine = dyn Fn(String) + Send + Sync + 'static;

/// A running pipe server. Dropping it stops the threads: pending waits and reads are cancelled and joined.
pub struct Server {
    shutdown: Arc<OwnedHandle>,
    threads: Vec<JoinHandle<()>>,
}

impl std::fmt::Debug for Server {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Server").field("instances", &self.threads.len()).finish_non_exhaustive()
    }
}

impl Server {
    /// Listens on `\\.\pipe\<name>` (`name` is the full path) with `instances` instances (1 to [`MAX_INSTANCES`]),
    /// calling `on_line` for every `\n`-terminated line a client writes, without the line ending. `on_line` runs on
    /// the server's threads, possibly several at once.
    ///
    /// Lines longer than `max_line` bytes are dropped; a client that sends more than `max_line` bytes without a
    /// newline is disconnected. Empty lines are skipped, text that isn't UTF-8 is converted lossily, and a final
    /// line with no newline counts if the client then closes. Only the current user can connect. Fails if the name
    /// is already in use (the first instance is created exclusively).
    pub fn new(
        name: &str,
        instances: usize,
        max_line: usize,
        on_line: impl Fn(String) + Send + Sync + 'static,
    ) -> Result<Self, Error> {
        Self::with_read_timeout(name, instances, max_line, DEFAULT_READ_TIMEOUT, on_line)
    }

    /// [`Server::new`] with a different [`DEFAULT_READ_TIMEOUT`].
    pub fn with_read_timeout(
        name: &str,
        instances: usize,
        max_line: usize,
        read_timeout: Duration,
        on_line: impl Fn(String) + Send + Sync + 'static,
    ) -> Result<Self, Error> {
        if instances == 0 || instances > MAX_INSTANCES {
            return Err(Error::invalid_input("CreateNamedPipeW", format!("{instances} instances; need 1 to {MAX_INSTANCES}")));
        }
        let wide_name = wide("CreateNamedPipeW", name.as_ref())?;
        let descriptor = SecurityDescriptor::current_user_only()?;
        let attributes = descriptor.attributes();
        #[allow(clippy::cast_possible_truncation)]
        let max_instances = instances as u32;
        // Every instance is made here, so the caller sees a failure and no thread starts half-way.
        let mut pipes = Vec::with_capacity(instances);
        for index in 0..instances {
            pipes.push(create_instance(&wide_name, index == 0, max_instances, &attributes)?);
        }
        let shutdown = Arc::new(new_event()?);
        let on_line: Arc<OnLine> = Arc::new(on_line);
        let mut threads = Vec::with_capacity(instances);
        for pipe in pipes {
            let worker = Worker {
                pipe,
                io_event: new_event()?,
                shutdown: Arc::clone(&shutdown),
                max_line,
                read_timeout,
                on_line: Arc::clone(&on_line),
            };
            threads.push(std::thread::spawn(move || worker.run()));
        }
        Ok(Server { shutdown, threads })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // SAFETY: the event is live; setting it wakes every worker, which cancels its I/O and returns.
        unsafe { SetEvent(raw(&*self.shutdown)) }.ok();
        for thread in self.threads.drain(..) {
            thread.join().ok();
        }
    }
}

fn new_event() -> Result<OwnedHandle, Error> {
    // SAFETY: an unnamed manual-reset event with default security; the handle is owned.
    unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.map(own).map_err(|e| Error::win("CreateEventW", &e))
}

fn create_instance(
    name: &[u16],
    first: bool,
    max_instances: u32,
    attributes: &SECURITY_ATTRIBUTES,
) -> Result<OwnedHandle, Error> {
    let mut open_mode = PIPE_ACCESS_INBOUND | FILE_FLAG_OVERLAPPED;
    if first {
        open_mode |= FILE_FLAG_FIRST_PIPE_INSTANCE;
    }
    // SAFETY: `name` is NUL-terminated and outlives the call; `attributes` points at a live security descriptor that
    // Windows copies; the handle is owned below.
    let handle = unsafe {
        CreateNamedPipeW(
            PCWSTR(name.as_ptr()),
            open_mode,
            PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            max_instances,
            0,
            4096,
            0,
            Some(std::ptr::from_ref(attributes)),
        )
    };
    if handle == INVALID_HANDLE_VALUE || handle.is_invalid() {
        return Err(Error::last("CreateNamedPipeW"));
    }
    Ok(own(handle))
}

struct Worker {
    pipe: OwnedHandle,
    io_event: OwnedHandle,
    shutdown: Arc<OwnedHandle>,
    max_line: usize,
    read_timeout: Duration,
    on_line: Arc<OnLine>,
}

/// How an overlapped call ended.
enum Io {
    /// Finished, with this many bytes.
    Done(u32),
    /// The call failed (or the I/O did), with this error.
    Failed(windows::core::Error),
    /// The time limit passed; the I/O was cancelled.
    TimedOut,
    /// The server is shutting down; the I/O was cancelled.
    Shutdown,
}

impl Worker {
    fn run(&self) {
        while !self.stopping() {
            if self.accept() {
                self.read_client();
            }
            // SAFETY: the pipe is a live server instance; this ends the client's session so the next can connect.
            unsafe { DisconnectNamedPipe(raw(&self.pipe)) }.ok();
        }
    }

    fn stopping(&self) -> bool {
        // SAFETY: the shutdown event is live; a zero-timeout wait only polls it.
        let signalled = unsafe { WaitForMultipleObjects(&[raw(&*self.shutdown)], false, 0) };
        signalled == WAIT_OBJECT_0
    }

    /// Waits for a client. False on shutdown or failure (after a short pause, so a persistent error doesn't spin).
    fn accept(&self) -> bool {
        let mut overlapped = self.overlapped();
        // SAFETY: the pipe is a live overlapped server instance and `overlapped` outlives the I/O (`wait` never
        // returns while it is pending).
        let started = unsafe { ConnectNamedPipe(raw(&self.pipe), Some(&raw mut overlapped)) };
        match self.wait(&mut overlapped, started, INFINITE) {
            Io::Done(_) => true,
            // The client connected between CreateNamedPipe and now, or connected, wrote and closed already (what it
            // wrote is still readable).
            Io::Failed(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() || e.code() == ERROR_NO_DATA.to_hresult() => true,
            Io::Failed(_) => {
                self.pause();
                false
            }
            Io::TimedOut | Io::Shutdown => false,
        }
    }

    /// Reads one client's lines until it closes, goes quiet past the deadline, misbehaves or the server stops.
    fn read_client(&self) {
        let deadline = Instant::now() + self.read_timeout;
        let mut chunk = [0u8; 1024];
        let mut pending: Vec<u8> = Vec::new();
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            let mut overlapped = self.overlapped();
            // SAFETY: the pipe is a live overlapped instance; `chunk` and `overlapped` outlive the I/O (`wait` never
            // returns while it is pending).
            let started = unsafe { ReadFile(raw(&self.pipe), Some(&mut chunk), None, Some(&raw mut overlapped)) };
            #[allow(clippy::cast_possible_truncation)]
            let millis = left.as_millis().min(u128::from(INFINITE - 1)) as u32;
            match self.wait(&mut overlapped, started, millis) {
                Io::Done(0) => break,
                Io::Done(n) => {
                    pending.extend_from_slice(&chunk[..n as usize]);
                    if !self.deliver(&mut pending) {
                        return;
                    }
                }
                // The client closed: whatever it left without a newline is its last line.
                Io::Failed(e) if e.code() == ERROR_BROKEN_PIPE.to_hresult() => break,
                Io::Failed(_) | Io::TimedOut | Io::Shutdown => return,
            }
        }
        if !pending.is_empty() {
            self.line(&pending);
        }
    }

    /// Hands out each complete line in `pending`. False if the client sent too much without a newline.
    fn deliver(&self, pending: &mut Vec<u8>) -> bool {
        while let Some(end) = pending.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = pending.drain(..=end).collect();
            self.line(&line[..end]);
        }
        pending.len() <= self.max_line
    }

    fn line(&self, bytes: &[u8]) {
        let bytes = bytes.strip_suffix(b"\r").unwrap_or(bytes);
        if !bytes.is_empty() && bytes.len() <= self.max_line {
            (self.on_line)(String::from_utf8_lossy(bytes).into_owned());
        }
    }

    fn overlapped(&self) -> OVERLAPPED {
        // SAFETY: the event is live; clearing it before a new I/O is how an event is reused.
        unsafe { ResetEvent(raw(&self.io_event)) }.ok();
        OVERLAPPED { hEvent: raw(&self.io_event), ..Default::default() }
    }

    /// Finishes an overlapped call that returned `started`: waits for it (up to `millis`, or shutdown), and cancels
    /// it if it didn't finish, so nothing is left writing into `overlapped` or the caller's buffer afterwards.
    fn wait(&self, overlapped: &mut OVERLAPPED, started: windows::core::Result<()>, millis: u32) -> Io {
        match started {
            Ok(()) => {}
            Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {
                let events = [raw(&self.io_event), raw(&*self.shutdown)];
                // SAFETY: both events are live.
                let woke = unsafe { WaitForMultipleObjects(&events, false, millis) };
                if woke != WAIT_OBJECT_0 {
                    // SAFETY: cancels exactly this I/O on a live pipe; then wait for it to finish so the buffer and
                    // `overlapped` are no longer in use. The result (usually "aborted") is irrelevant.
                    unsafe {
                        CancelIoEx(raw(&self.pipe), Some(&raw const *overlapped)).ok();
                        let mut ignored = 0u32;
                        GetOverlappedResult(raw(&self.pipe), &raw const *overlapped, &raw mut ignored, true).ok();
                    }
                    return if woke == WAIT_TIMEOUT { Io::TimedOut } else { Io::Shutdown };
                }
            }
            Err(e) => return Io::Failed(e),
        }
        let mut bytes = 0u32;
        // SAFETY: the I/O has completed (or finished synchronously), so this only reads its result.
        match unsafe { GetOverlappedResult(raw(&self.pipe), &raw const *overlapped, &raw mut bytes, false) } {
            Ok(()) => Io::Done(bytes),
            Err(e) => Io::Failed(e),
        }
    }

    /// Sleeps a moment, but wakes for shutdown.
    fn pause(&self) {
        // SAFETY: the shutdown event is live.
        unsafe { WaitForMultipleObjects(&[raw(&*self.shutdown)], false, 50) };
    }
}
