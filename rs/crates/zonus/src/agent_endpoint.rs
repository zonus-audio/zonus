//! Local transport. The worker authenticates and decodes each call, then wakes the app.
//! Only the message thread can run a queued operation against the project.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TryRecvError, TrySendError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use zonus_agent_protocol::{
    Call, ENDPOINT_DIR, Failure, PROTOCOL_VERSION, Reply, ReplyBody, Request, TOKEN_FILE,
};

#[cfg(unix)]
#[path = "agent_endpoint_unix.rs"]
mod platform;
#[cfg(windows)]
#[path = "agent_endpoint_windows.rs"]
mod platform;

/// Room for a batch over a whole project: a song's worth of devices is about 100 KiB.
const MAX_CALL_BYTES: usize = 1024 * 1024;
const POLL_INTERVAL: Duration = Duration::from_millis(20);
const IO_TIMEOUT: Duration = Duration::from_secs(3);
const APP_TIMEOUT: Duration = Duration::from_secs(120);

pub(crate) type Wake = Arc<dyn Fn() + Send + Sync>;

pub(crate) struct Pending {
    pub request: Request,
    pub reply: Answer,
}

pub(crate) struct Answer {
    tx: Sender<Reply>,
    waiting: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    deadline: Instant,
}

impl Answer {
    pub fn is_waiting(&self) -> bool {
        !self.stop.load(Ordering::Acquire)
            && self.waiting.load(Ordering::Acquire)
            && Instant::now() < self.deadline
    }

    pub fn send(self, reply: Reply) {
        let _ = self.tx.send(reply);
    }
}

pub(crate) struct Endpoint {
    requests: Receiver<Pending>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    failure: Receiver<io::Error>,
    /// Set by the worker on every authenticated call, taken by the message thread.
    activity: Arc<AtomicBool>,
    #[cfg(test)]
    fail_listener: Arc<AtomicBool>,
    lock: File,
}

impl Endpoint {
    pub fn start(settings: &Path, wake: Wake) -> io::Result<Self> {
        fs::create_dir_all(settings)?;
        let dir = settings.join(ENDPOINT_DIR);
        platform::private_dir(&dir)?;

        // Hold the lock until both the listener and credentials are gone. A second app must
        // never unlink the first app's socket or replace its token.
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join("lock"))?;
        lock.try_lock().map_err(io::Error::from)?;

        let secret = random_hex()?;
        let mut listener = platform::Listener::bind(&dir)?;
        let token = PublishedFile::write(dir.join(TOKEN_FILE), &secret)?;

        let (tx, requests) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let (report, failure) = mpsc::channel();
        let activity = Arc::new(AtomicBool::new(false));
        let seen = activity.clone();
        #[cfg(test)]
        let fail_listener = Arc::new(AtomicBool::new(false));
        #[cfg(test)]
        let fail = fail_listener.clone();
        let thread = thread::Builder::new()
            .name("zonus-agent".into())
            .spawn(move || {
                let result = serve(
                    || {
                        #[cfg(test)]
                        if fail.load(Ordering::Acquire) {
                            return Err(io::Error::other("test listener failure"));
                        }
                        listener.accept()
                    },
                    &secret,
                    &tx,
                    &wake,
                    &stopping,
                    &seen,
                );
                drop(token);
                drop(listener);
                if let Err(error) = result {
                    let _ = report.send(error);
                    wake();
                }
            })?;
        Ok(Self {
            requests,
            stop,
            thread: Some(thread),
            failure,
            activity,
            #[cfg(test)]
            fail_listener,
            lock,
        })
    }

    pub fn take_failure(&self) -> Option<io::Error> {
        self.failure.try_recv().ok()
    }

    #[cfg(test)]
    pub fn fail_listener(&self) {
        self.fail_listener.store(true, Ordering::Release);
    }

    pub fn take(&self) -> Option<Pending> {
        self.requests.try_recv().ok()
    }

    /// Whether an authenticated call arrived since the last time this was asked.
    pub fn take_activity(&self) -> bool {
        self.activity.swap(false, Ordering::AcqRel)
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
        // Closing the file is not enough: a process being started holds a copy of the handle until
        // it execs, and the lock with it.
        let _ = self.lock.unlock();
    }
}

fn random_hex() -> io::Result<String> {
    use std::fmt::Write as _;

    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
    let mut token = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(token, "{byte:02x}").expect("writing to a String cannot fail");
    }
    Ok(token)
}

struct PublishedFile(PathBuf);

impl PublishedFile {
    fn write(path: PathBuf, value: &str) -> io::Result<Self> {
        remove_if_present(&path)?;
        let mut file = platform::create_private_file(&path)?;
        let guard = Self(path);
        writeln!(file, "{value}")?;
        Ok(guard)
    }
}

impl Drop for PublishedFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn serve<C: Read + Write + Send>(
    mut accept: impl FnMut() -> io::Result<Option<C>>,
    token: &str,
    queue: &SyncSender<Pending>,
    wake: &Wake,
    stop: &Arc<AtomicBool>,
    activity: &AtomicBool,
) -> io::Result<()> {
    let dispatching = AtomicBool::new(false);
    let dispatching = &dispatching;
    thread::scope(|scope| {
        let mut jobs: [Option<thread::ScopedJoinHandle<'_, ()>>; 2] = [None, None];
        let result = (|| {
            while !stop.load(Ordering::Acquire) {
                for job in &mut jobs {
                    if job.as_ref().is_some_and(|job| job.is_finished()) {
                        let _ = job.take().expect("finished job").join();
                    }
                }
                if let Some(slot) = jobs.iter_mut().find(|job| job.is_none())
                    && let Some(mut connection) = accept()?
                {
                    *slot = Some(
                        thread::Builder::new()
                            .name("zonus-agent-call".into())
                            .spawn_scoped(scope, move || {
                                let _ = handle_connection(
                                    &mut connection,
                                    token,
                                    queue,
                                    wake,
                                    stop,
                                    dispatching,
                                    activity,
                                );
                            })?,
                    );
                } else {
                    thread::park_timeout(POLL_INTERVAL);
                }
            }
            Ok(())
        })();
        // Cancel any queued or pending confirmation before joining its connection workers.
        stop.store(true, Ordering::Release);
        result
    })
}

fn handle_connection(
    connection: &mut (impl Read + Write),
    token: &str,
    queue: &SyncSender<Pending>,
    wake: &Wake,
    stop: &Arc<AtomicBool>,
    dispatching: &AtomicBool,
    activity: &AtomicBool,
) -> io::Result<()> {
    let line = read_call(connection, stop)?;
    let request = authenticate(&line, token);
    if let Ok(request) = &request {
        // The status bar shows a working agent. A probe never reaches the queue, which wakes the
        // app for every other call, so it wakes the app itself.
        activity.store(true, Ordering::Release);
        if matches!(request, Request::Probe(_)) {
            wake();
        }
    }
    let reply = match request {
        Ok(Request::Probe(probe)) => Reply::Ok {
            result: ReplyBody::Probe(probe),
        },
        Ok(request) if !dispatching.swap(true, Ordering::AcqRel) => {
            let reply = dispatch(request, connection, queue, wake, stop);
            dispatching.store(false, Ordering::Release);
            reply?
        }
        Ok(_) => Reply::Error {
            error: Failure::Busy,
        },
        Err(error) => Reply::Error { error },
    };

    let mut bytes = serde_json::to_vec(&reply)?;
    bytes.push(b'\n');
    let deadline = Instant::now() + IO_TIMEOUT;
    let mut rest = bytes.as_slice();
    while !rest.is_empty() {
        let chunk = &rest[..rest.len().min(4096)];
        let written = poll_io(stop, deadline, || match connection.write(chunk) {
            Ok(0) => Err(io::ErrorKind::WouldBlock.into()),
            result => result,
        })?;
        rest = &rest[written..];
    }
    // DisconnectNamedPipe discards unread bytes. The client closes after reading the reply
    // line, so wait briefly for that close before the connection guard disconnects the pipe.
    #[cfg(windows)]
    let _ = poll_io(stop, deadline, || connection.read(&mut [0]));
    Ok(())
}

fn read_call(connection: &mut impl Read, stop: &AtomicBool) -> io::Result<Vec<u8>> {
    let mut data = Vec::new();
    let mut chunk = [0; 4096];
    let deadline = Instant::now() + IO_TIMEOUT;
    loop {
        let count = poll_io(stop, deadline, || connection.read(&mut chunk))?;
        if count == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let line_end = chunk[..count].iter().position(|&b| b == b'\n');
        let used = line_end.unwrap_or(count);
        if data.len() + used > MAX_CALL_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "agent call is too large",
            ));
        }
        data.extend_from_slice(&chunk[..used]);
        if line_end.is_some() {
            return Ok(data);
        }
    }
}

fn poll_io<T>(
    stop: &AtomicBool,
    deadline: Instant,
    mut action: impl FnMut() -> io::Result<T>,
) -> io::Result<T> {
    while !stop.load(Ordering::Acquire) && Instant::now() < deadline {
        match action() {
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => thread::park_timeout(POLL_INTERVAL),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            result => return result,
        }
    }
    Err(io::ErrorKind::TimedOut.into())
}

/// The token and the version are read before the request itself: a newer client may send a
/// request or a field this version does not know, and must be told the versions differ.
fn authenticate(line: &[u8], secret: &str) -> Result<Request, Failure> {
    let call: serde_json::Value =
        serde_json::from_slice(line).map_err(|_| Failure::InvalidRequest)?;
    let presented = call
        .get("token")
        .and_then(serde_json::Value::as_str)
        .ok_or(Failure::Unauthorized)?;
    // Compare all token bytes without early exit on a wrong prefix.
    if presented.len() != secret.len()
        || presented
            .bytes()
            .zip(secret.bytes())
            .fold(0, |diff, (a, b)| diff | (a ^ b))
            != 0
    {
        return Err(Failure::Unauthorized);
    }
    let client_version = call
        .get("protocol_version")
        .and_then(serde_json::Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .ok_or(Failure::InvalidRequest)?;
    if client_version != PROTOCOL_VERSION {
        return Err(Failure::VersionMismatch {
            client_version,
            server_version: PROTOCOL_VERSION,
        });
    }
    let call: Call = serde_json::from_value(call).map_err(|_| Failure::InvalidRequest)?;
    Ok(call.request)
}

fn dispatch(
    request: Request,
    connection: &mut impl Read,
    queue: &SyncSender<Pending>,
    wake: &Wake,
    stop: &Arc<AtomicBool>,
) -> io::Result<Reply> {
    let (tx, rx) = mpsc::channel();
    let waiting = Arc::new(AtomicBool::new(true));
    let deadline = Instant::now() + APP_TIMEOUT;
    let pending = Pending {
        request,
        reply: Answer {
            tx,
            waiting: waiting.clone(),
            stop: stop.clone(),
            deadline,
        },
    };
    match queue.try_send(pending) {
        Ok(()) => {}
        Err(TrySendError::Full(_)) => {
            return Ok(Reply::Error {
                error: Failure::Busy,
            });
        }
        Err(TrySendError::Disconnected(_)) => return Err(io::ErrorKind::BrokenPipe.into()),
    }
    wake();
    let result = poll_io(stop, deadline, || match rx.try_recv() {
        Ok(reply) => Ok(reply),
        Err(TryRecvError::Disconnected) => Err(io::ErrorKind::BrokenPipe.into()),
        Err(TryRecvError::Empty) => match connection.read(&mut [0]) {
            // Each connection carries only one request. A closed client must not leave behind
            // an actionable confirmation dialog.
            Ok(_) => Err(io::ErrorKind::BrokenPipe.into()),
            Err(e) => Err(e),
        },
    });
    waiting.store(false, Ordering::Release);
    if result.is_err() && !stop.load(Ordering::Acquire) {
        wake();
    }
    match result {
        Err(e) if e.kind() == io::ErrorKind::TimedOut && !stop.load(Ordering::Acquire) => {
            Ok(Reply::Error {
                error: Failure::TimedOut,
            })
        }
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A process started on another thread holds a copy of the lock's handle until it execs.
    #[test]
    fn a_stopped_endpoint_frees_its_lock_though_a_starting_process_holds_a_copy() {
        // A short path on Unix, so that the folder fits in a socket address.
        let base = if cfg!(unix) {
            "/tmp".into()
        } else {
            std::env::temp_dir()
        };
        let dir = base.join(format!(
            "zonus-agent-{}",
            zonus_box::Uuid::new_v4().simple()
        ));
        let wake: Wake = Arc::new(|| {});
        let first = Endpoint::start(&dir, wake.clone()).unwrap();
        let copy = first.lock.try_clone().unwrap();
        drop(first);
        let second = Endpoint::start(&dir, wake).map(drop);
        drop(copy);
        fs::remove_dir_all(&dir).unwrap();
        second.unwrap();
    }
}
