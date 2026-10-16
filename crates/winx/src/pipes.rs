//! Inbound named pipes: the launcher's end of Dragon's `-progress` stream (BB-BUILD-10).
//!
//! The pipe is created before the linker starts; the linker connects as a client and writes lines. [`InboundPipe::accept`]
//! blocks until it does, so it runs on its own thread; [`release`] unblocks a wait the linker never ended (it exited
//! without connecting, or the build was cancelled).
//!
//! [`Server`] is the other kind: a line server that keeps several instances listening so a sender always finds one,
//! reads each client against a deadline, is shut down by dropping it, and admits only the current user.
//! [`connect_verified`] is its client: it checks the server is the current user's before sending anything.

use std::fs::File;
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{ERROR_NO_DATA, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeServerProcessId, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
    PIPE_WAIT, WaitNamedPipeW,
};
use windows::core::PCWSTR;

use crate::Error;
use crate::handle::{own, raw, wide};
use crate::identity::process_is_current_user;
use crate::processes::{session_id, session_id_of};

mod server;

pub use server::{DEFAULT_READ_TIMEOUT, MAX_INSTANCES, Server};

/// A single-instance, byte-mode, local-only pipe that only reads.
#[derive(Debug)]
pub struct InboundPipe {
    handle: OwnedHandle,
}

impl InboundPipe {
    /// Creates `\\.\pipe\<name>`; `name` is the full path. Fails if the name is already taken.
    pub fn create(name: &str) -> Result<Self, Error> {
        let wide_name = wide("CreateNamedPipeW", name.as_ref())?;
        // SAFETY: `wide_name` is NUL-terminated and outlives the call; default security; the handle is owned below.
        let handle = unsafe {
            CreateNamedPipeW(
                PCWSTR(wide_name.as_ptr()),
                PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                0,
                4096,
                0,
                None,
            )
        };
        if handle == INVALID_HANDLE_VALUE || handle.is_invalid() {
            return Err(Error::last("CreateNamedPipeW"));
        }
        Ok(InboundPipe { handle: own(handle) })
    }

    /// Waits for the client, then hands back the pipe as a file to read until the client closes it.
    pub fn accept(self) -> Result<File, Error> {
        // SAFETY: the handle is a live pipe we own; no OVERLAPPED, so the call blocks until a client connects.
        match unsafe { ConnectNamedPipe(raw(&self.handle), None) } {
            Ok(()) => {}
            // Connected before we waited; or connected, wrote and closed already (what it wrote is still readable).
            Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() || e.code() == ERROR_NO_DATA.to_hresult() => {}
            Err(e) => return Err(Error::win("ConnectNamedPipe", &e)),
        }
        Ok(File::from(self.handle))
    }
}

/// Connects to `name` and closes at once, so a pending [`InboundPipe::accept`] returns (and its reader sees the end).
/// Does nothing when the pipe is gone or already has its client.
pub fn release(name: &str) {
    drop(std::fs::OpenOptions::new().write(true).open(name));
}

/// Opens `name` (the full pipe path) for writing and checks, before the caller sends anything, that the process
/// serving it runs as the current user in the current session. Anything else is refused, so a link or a path isn't
/// handed to a pipe another user squatted on. While every instance is busy it waits, up to `wait`.
///
/// The server's side of this is [`Server`], which only admits the current user; this is the client's half, for a
/// pipe whose name is predictable.
pub fn connect_verified(name: &str, wait: Duration) -> Result<File, Error> {
    // ERROR_PIPE_BUSY: every instance has a client right now.
    const BUSY: i32 = 231;
    let wide_name = wide("WaitNamedPipeW", name.as_ref())?;
    let deadline = Instant::now() + wait;
    let file = loop {
        match std::fs::OpenOptions::new().write(true).open(name) {
            Ok(file) => break file,
            Err(e) if e.raw_os_error() == Some(BUSY) => {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(Error::io("CreateFileW", &e));
                }
                #[allow(clippy::cast_possible_truncation)]
                let millis = left.as_millis().min(u128::from(u32::MAX - 1)) as u32;
                // SAFETY: `wide_name` is NUL-terminated and outlives the call. A false result (timeout, or the
                // pipe vanished) is handled by the retry's own open and the deadline.
                let _waited = unsafe { WaitNamedPipeW(PCWSTR(wide_name.as_ptr()), millis) };
            }
            Err(e) => return Err(Error::io("CreateFileW", &e)),
        }
    };
    let mut pid = 0u32;
    // SAFETY: the handle is the live pipe client end we just opened; `pid` is ours.
    unsafe { GetNamedPipeServerProcessId(HANDLE(file.as_raw_handle()), &raw mut pid) }
        .map_err(|e| Error::win("GetNamedPipeServerProcessId", &e))?;
    if !process_is_current_user(pid)? {
        return Err(Error::access_denied("connect_verified", format!("{name} is served by another user's process")));
    }
    if session_id_of(pid) != session_id() {
        return Err(Error::access_denied("connect_verified", format!("{name} is served from another session")));
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};

    use super::*;

    fn name(tag: &str) -> String {
        format!(r"\\.\pipe\winx-test-{tag}-{}", std::process::id())
    }

    #[test]
    fn a_client_writes_lines_and_the_server_reads_them() {
        let name = name("lines");
        let pipe = InboundPipe::create(&name).unwrap();
        let reader = std::thread::spawn(move || {
            let file = pipe.accept().unwrap();
            BufReader::new(file).lines().map_while(Result::ok).collect::<Vec<_>>()
        });
        let mut client = loop {
            if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&name) {
                break f;
            }
            std::thread::yield_now();
        };
        client.write_all(b"one\ntwo\n").unwrap();
        drop(client);
        assert_eq!(reader.join().unwrap(), vec!["one".to_string(), "two".to_string()]);
    }

    #[test]
    fn release_ends_a_wait_with_no_client() {
        let name = name("release");
        let pipe = InboundPipe::create(&name).unwrap();
        let reader = std::thread::spawn(move || pipe.accept().map(|f| BufReader::new(f).lines().count()));
        release(&name);
        assert_eq!(reader.join().unwrap().unwrap(), 0);
    }

    #[test]
    fn a_taken_name_is_refused() {
        let name = name("taken");
        let _first = InboundPipe::create(&name).unwrap();
        assert!(InboundPipe::create(&name).is_err());
    }

    mod server {
        use std::io::Write;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{Arc, Condvar, Mutex};

        use super::super::*;

        static COUNTER: AtomicUsize = AtomicUsize::new(0);

        fn unique() -> String {
            format!(r"\\.\pipe\winx-server-test-{}-{}", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed))
        }

        /// Lines received so far, with a way to wait for more.
        #[derive(Default)]
        struct Collected {
            lines: Mutex<Vec<String>>,
            arrived: Condvar,
        }

        type Lines = Arc<Collected>;

        fn push(lines: &Lines, line: String) {
            lines.lines.lock().unwrap().push(line);
            lines.arrived.notify_all();
        }

        fn snapshot(lines: &Lines) -> Vec<String> {
            lines.lines.lock().unwrap().clone()
        }

        fn collecting(name: &str, instances: usize, timeout: Duration) -> (Server, Lines) {
            let lines: Lines = Arc::default();
            let sink = Arc::clone(&lines);
            let server =
                Server::with_read_timeout(name, instances, 256, timeout, move |l| push(&sink, l)).unwrap();
            (server, lines)
        }

        /// Waits up to `limit` for `count` lines and returns what has arrived by then.
        fn wait_up_to(lines: &Lines, count: usize, limit: Duration) -> Vec<String> {
            let guard = lines.lines.lock().unwrap();
            let (guard, _) = lines.arrived.wait_timeout_while(guard, limit, |l| l.len() < count).unwrap();
            guard.clone()
        }

        fn wait_for(lines: &Lines, count: usize) -> Vec<String> {
            wait_up_to(lines, count, Duration::from_secs(5))
        }

        fn send(name: &str, text: &str) {
            let mut client = connect_verified(name, Duration::from_secs(5)).unwrap();
            client.write_all(text.as_bytes()).unwrap();
        }

        #[test]
        fn lines_arrive_without_their_endings() {
            let name = unique();
            let (_server, lines) = collecting(&name, 2, DEFAULT_READ_TIMEOUT);
            send(&name, "one\r\ntwo\n\nthree");
            assert_eq!(wait_for(&lines, 3), ["one", "two", "three"]);
        }

        #[test]
        fn a_second_sender_is_served_while_the_first_holds_its_connection() {
            let name = unique();
            let (_server, lines) = collecting(&name, 2, Duration::from_secs(30));
            // The first client connects and stays quiet, occupying one instance; the second must find the other.
            let _holder = connect_verified(&name, Duration::from_secs(5)).unwrap();
            let started = Instant::now();
            send(&name, "from the second\n");
            assert_eq!(wait_for(&lines, 1), ["from the second"]);
            assert!(started.elapsed() < Duration::from_secs(5));
        }

        #[test]
        fn many_concurrent_senders_all_get_through() {
            let name = unique();
            let (_server, lines) = collecting(&name, 2, DEFAULT_READ_TIMEOUT);
            let senders: Vec<_> = (0..8)
                .map(|i| {
                    let name = name.clone();
                    std::thread::spawn(move || {
                        for j in 0..5 {
                            send(&name, &format!("{i}-{j}\n"));
                        }
                    })
                })
                .collect();
            for sender in senders {
                sender.join().unwrap();
            }
            let mut got = wait_for(&lines, 40);
            got.sort();
            let mut want: Vec<_> = (0..8).flat_map(|i| (0..5).map(move |j| format!("{i}-{j}"))).collect();
            want.sort();
            assert_eq!(got, want);
        }

        #[test]
        fn a_silent_client_times_out_and_frees_the_instance() {
            let name = unique();
            let (_server, lines) = collecting(&name, 1, Duration::from_millis(300));
            let silent = connect_verified(&name, Duration::from_secs(5)).unwrap();
            let started = Instant::now();
            // The only instance is busy with the silent client; this waits for it to be cut off, then gets through.
            send(&name, "after the silence\n");
            assert_eq!(wait_for(&lines, 1), ["after the silence"]);
            assert!(started.elapsed() >= Duration::from_millis(250), "the silent client was not held to its deadline");
            assert!(started.elapsed() < Duration::from_secs(4));
            drop(silent);
        }

        #[test]
        fn a_slow_trickle_is_cut_off_at_the_deadline_but_earlier_lines_count() {
            let name = unique();
            let (_server, lines) = collecting(&name, 1, Duration::from_millis(300));
            let mut client = connect_verified(&name, Duration::from_secs(5)).unwrap();
            client.write_all(b"whole\npartial").unwrap();
            assert_eq!(wait_for(&lines, 1), ["whole"]);
            // Past the deadline the unfinished line is dropped, not delivered.
            assert_eq!(wait_up_to(&lines, 2, Duration::from_millis(700)), ["whole"]);
        }

        #[test]
        fn an_overlong_line_is_dropped_and_an_unending_one_disconnects() {
            let name = unique();
            let lines: Lines = Arc::default();
            let sink = Arc::clone(&lines);
            let _server = Server::new(&name, 1, 8, move |l| push(&sink, l)).unwrap();
            send(&name, "ok\nthis line is far too long\nfine\n");
            assert_eq!(wait_for(&lines, 2), ["ok", "fine"]);
            let mut client = connect_verified(&name, Duration::from_secs(5)).unwrap();
            let _ = client.write_all(&[b'x'; 64]);
            // Disconnected: writing keeps failing once the server has hung up.
            let until = Instant::now() + Duration::from_secs(5);
            let mut broke = false;
            while !broke && Instant::now() < until {
                broke = client.write_all(b"y").is_err();
                std::thread::yield_now();
            }
            assert!(broke);
            assert_eq!(snapshot(&lines).len(), 2);
        }

        #[test]
        fn dropping_the_server_stops_it_even_with_a_client_mid_read() {
            let name = unique();
            let (server, _lines) = collecting(&name, 3, Duration::from_secs(60));
            let holder = connect_verified(&name, Duration::from_secs(5)).unwrap();
            std::thread::yield_now();
            let started = Instant::now();
            drop(server);
            assert!(started.elapsed() < Duration::from_secs(2), "shutdown waited on a client");
            assert!(std::fs::OpenOptions::new().write(true).open(&name).is_err(), "the pipe outlived the server");
            drop(holder);
        }

        #[test]
        fn the_name_is_exclusive_while_running_and_free_after_shutdown() {
            let name = unique();
            let (server, _lines) = collecting(&name, 2, DEFAULT_READ_TIMEOUT);
            assert!(Server::new(&name, 2, 64, |_| {}).is_err());
            drop(server);
            drop(Server::new(&name, 2, 64, |_| {}).unwrap());
        }

        #[test]
        fn instance_counts_are_checked() {
            assert!(Server::new(&unique(), 0, 64, |_| {}).is_err());
            assert!(Server::new(&unique(), MAX_INSTANCES + 1, 64, |_| {}).is_err());
        }

        #[test]
        fn the_pipe_admits_only_the_current_user() {
            let sddl = crate::identity::current_user_only_sddl().unwrap();
            assert!(sddl.starts_with("D:P(A;;GA;;;S-1-"), "{sddl}");
            assert_eq!(sddl.matches("(A;").count(), 1);
        }

        #[test]
        fn a_missing_pipe_is_an_error_not_a_hang() {
            let started = Instant::now();
            assert!(connect_verified(&unique(), Duration::from_secs(5)).is_err());
            assert!(started.elapsed() < Duration::from_secs(2));
        }
    }
}
