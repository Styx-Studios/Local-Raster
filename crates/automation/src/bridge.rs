//! Client for the desktop app's JSON-lines control protocol
//! (`docs/control-protocol.md`): one JSON request per line, replies matched
//! by `id`. Keeps one connection, reconnecting after a failure — or before
//! a call, once the connection has been idle long enough that the app
//! (which closes idle control connections after
//! [`IO_TIMEOUT`](crate::security::IO_TIMEOUT)) may already have closed it.

use std::future::Future;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::Mutex;

use crate::AutomationError;
use crate::budgets::MAX_RESPONSE_BYTES;
use crate::security::{AUTH_METHOD, IO_TIMEOUT, MAX_REQUEST_BYTES, validate_token};

type Conn = (BufReader<tokio::net::tcp::OwnedReadHalf>, tokio::net::tcp::OwnedWriteHalf);

/// Reconnect before sending when the cached connection has been idle this long: the app
/// drops idle control connections after [`IO_TIMEOUT`], and reconnecting before the send
/// keeps the request out of the "was it applied?" state. The margin covers a request
/// still in flight when the idle clock runs out.
const IDLE_RECONNECT: Duration = IO_TIMEOUT.saturating_sub(Duration::from_secs(5));

/// The default call timeout sits strictly below the app's 60s reply deadline, so this
/// client's error — not the app's deadline reply, not the caller's own cutoff — is the
/// one the caller sees.
pub const DEFAULT_CALL_TIMEOUT: Duration = Duration::from_secs(55);

const NO_REPLY_CAUSES: &str =
    "the command may still be running, or the app was not drawing frames (display asleep, window fully occluded, or a long operation blocked the frame loop)";

pub struct BridgeClient {
    addr: String,
    token: String,
    conn: Mutex<Option<(Conn, Instant)>>,
    next_id: AtomicU64,
    timeout: Duration,
    idle_reconnect: Duration,
    net: Net,
}

type NetFuture<T> = std::pin::Pin<Box<dyn Future<Output = std::io::Result<T>> + Send>>;

/// How the client resolves its address and opens a connection to one resolved address. Tests
/// swap these to see which addresses the loopback check lets through; the check itself
/// ([`connect_first`]) always sits between the two.
#[derive(Clone)]
pub(crate) struct Net {
    resolve: std::sync::Arc<dyn Fn(String) -> NetFuture<Vec<SocketAddr>> + Send + Sync>,
    connect: std::sync::Arc<dyn Fn(SocketAddr) -> NetFuture<TcpStream> + Send + Sync>,
}

impl Default for Net {
    fn default() -> Self {
        Net {
            resolve: std::sync::Arc::new(|addr| Box::pin(async move { Ok(tokio::net::lookup_host(addr).await?.collect()) })),
            connect: std::sync::Arc::new(|sa| Box::pin(TcpStream::connect(sa))),
        }
    }
}

impl BridgeClient {
    /// `addr` such as `127.0.0.1:7878`. Only loopback addresses are accepted,
    /// matching the server, which binds to loopback only.
    pub fn new(addr: impl Into<String>, token: impl Into<String>) -> Result<Self, AutomationError> {
        let addr = addr.into();
        let token = token.into();
        let host = addr.rsplit_once(':').map(|(h, _)| h).unwrap_or(&addr);
        if !matches!(host, "127.0.0.1" | "localhost" | "[::1]" | "::1") {
            return Err(AutomationError::BadRequest(format!("bridge address must be loopback, got `{addr}`")));
        }
        validate_token(&token)?;
        Ok(BridgeClient {
            addr,
            token: token.to_ascii_lowercase(),
            conn: Mutex::new(None),
            next_id: AtomicU64::new(1),
            timeout: DEFAULT_CALL_TIMEOUT,
            idle_reconnect: IDLE_RECONNECT,
            net: Net::default(),
        })
    }

    /// Resolve and connect through `net` instead of the system's resolver and sockets.
    #[cfg(test)]
    pub(crate) fn with_net(mut self, net: Net) -> Self {
        self.net = net;
        self
    }

    pub fn with_timeout(mut self, t: Duration) -> Self {
        self.timeout = t;
        self
    }

    /// Shrink the idle-reconnect threshold; tests use it to run the reconnect path quickly.
    pub fn with_idle_reconnect(mut self, t: Duration) -> Self {
        self.idle_reconnect = t;
        self
    }

    pub fn addr(&self) -> &str {
        &self.addr
    }

    /// Call a control method; returns its `result` or the app's error. Never resends after
    /// a transport failure: the request may have been applied (#1007).
    pub async fn call(&self, method: &str, params: Value) -> Result<Value, AutomationError> {
        self.dispatch(method, &params, false).await
    }

    /// [`Self::call`] for a method the caller knows only reads state. A transport failure
    /// applied nothing, so one fresh attempt is made on a new connection.
    pub async fn call_read(&self, method: &str, params: Value) -> Result<Value, AutomationError> {
        self.dispatch(method, &params, true).await
    }

    async fn dispatch(&self, method: &str, params: &Value, read: bool) -> Result<Value, AutomationError> {
        match self.attempt(method, params).await {
            Ok(v) => Ok(v),
            // A dropped socket or an unsent request applied nothing: safe to retry once,
            // and only for a call the caller vouched is a read.
            Err(Failure::NotSent(_)) | Err(Failure::Transport(_)) if read => match self.attempt(method, params).await {
                Ok(v) => Ok(v),
                Err(retry) => Err(self.failure(method, retry, read)),
            },
            Err(f) => Err(self.failure(method, f, read)),
        }
    }

    /// The message for a failed attempt, worded by what the failure proves.
    fn failure(&self, method: &str, f: Failure, read: bool) -> AutomationError {
        match f {
            Failure::NotSent(e) => AutomationError::Bridge(format!("`{method}` failed: {e}; the request was not sent")),
            Failure::Transport(e) => AutomationError::Bridge(format!("`{method}` failed: {e}; operation may have completed; inspect state before retrying")),
            Failure::TimedOut(_) => {
                let what = if read { "a read may be retried safely" } else { "operation may have completed; inspect state before retrying" };
                AutomationError::Bridge(format!("`{method}` timed out after {:?}; {NO_REPLY_CAUSES}; {what}", self.timeout))
            }
            Failure::Definite(e) => e,
        }
    }

    /// One exchange over one connection, reconnecting first when the cached one may be dead.
    async fn attempt(&self, method: &str, params: &Value) -> Result<Value, Failure> {
        let mut guard = self.conn.lock().await;
        if let Some((_, last_used)) = guard.as_ref()
            && last_used.elapsed() >= self.idle_reconnect
        {
            // The request below goes to a fresh socket, not one the app may have dropped.
            *guard = None;
        }
        if guard.is_none() {
            let s = tokio::time::timeout(Duration::from_secs(5), connect_loopback(&self.addr, &self.net))
                .await
                .map_err(|_| Failure::NotSent(format!("timed out connecting to {}", self.addr)))?
                .map_err(|e| {
                    if is_not_loopback(&e) {
                        // Every resolved address was outside this machine: no hint to start the app.
                        return Failure::NotSent(e.to_string());
                    }
                    Failure::NotSent(format!(
                        "cannot connect to {} ({e}); start the app with `localraster --control <port>` and matching control credentials",
                        self.addr
                    ))
                })?;
            let (r, w) = s.into_split();
            let mut conn = (BufReader::new(r), w);
            let auth_id = self.next_id.fetch_add(1, Ordering::Relaxed);
            let auth = tokio::time::timeout(Duration::from_secs(5), exchange(&mut conn, auth_id, AUTH_METHOD, &json!({"token": self.token})))
                .await
                .map_err(|_| Failure::NotSent("control authentication timed out".into()))?
                .map_err(|e| Failure::NotSent(e.to_string()))?;
            if let Err(e) = auth {
                return Err(Failure::Definite(e));
            }
            *guard = Some((conn, Instant::now()));
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let Some((conn, _)) = guard.as_mut() else {
            return Err(Failure::NotSent(format!("not connected to {}", self.addr)));
        };
        let outcome = tokio::time::timeout(self.timeout, exchange(conn, id, method, params)).await;
        match outcome {
            Ok(Ok(Err(error @ AutomationError::BadRequest(_)))) => {
                // An oversized frame leaves unread bytes. Drop this connection and
                // report the budget failure without retrying a possibly completed edit.
                *guard = None;
                Err(Failure::Definite(error))
            }
            Ok(Ok(Ok(v))) => {
                if let Some((_, last_used)) = guard.as_mut() {
                    *last_used = Instant::now();
                }
                Ok(v)
            }
            Ok(Ok(Err(e))) => {
                // The app answered: the operation did not apply — except the app's own
                // deadline reply, which fires while the command may still be running.
                if let Some((_, last_used)) = guard.as_mut() {
                    *last_used = Instant::now();
                }
                Err(Failure::Definite(e))
            }
            // A failed write or lost reply does not prove the edit was not applied.
            // Reconnect on the next call; only a vouched read may resend (#1007).
            Ok(Err(e)) => {
                *guard = None;
                Err(Failure::Transport(e.to_string()))
            }
            Err(_) => {
                *guard = None;
                Err(Failure::TimedOut(()))
            }
        }
    }
}

/// Resolve `addr` once and connect to the first loopback address that takes the connection. The
/// connection goes to the resolved address itself, so nothing is resolved again between the
/// check and the connect.
async fn connect_loopback(addr: &str, net: &Net) -> std::io::Result<TcpStream> {
    let addrs = (net.resolve)(addr.to_owned()).await?;
    connect_first(addr, addrs, |sa| (net.connect)(sa)).await
}

/// The first of `addrs` that `connect` reaches. The token is written to every new connection,
/// so it only goes to this machine: an address that isn't loopback (a `localhost` the hosts file
/// sends elsewhere, say) is skipped without connecting. The error of a real attempt wins over that
/// of an address skipped before or after it.
async fn connect_first<T, F, Fut>(label: &str, addrs: impl IntoIterator<Item = SocketAddr>, mut connect: F) -> std::io::Result<T>
where
    F: FnMut(SocketAddr) -> Fut,
    Fut: Future<Output = std::io::Result<T>>,
{
    let mut tried = None;
    let mut skipped = None;
    for sa in addrs {
        if !sa.ip().is_loopback() {
            skipped.get_or_insert_with(|| std::io::Error::new(std::io::ErrorKind::PermissionDenied, NotLoopback { label: label.to_owned(), ip: sa.ip() }));
            continue;
        }
        match connect(sa).await {
            Ok(s) => return Ok(s),
            Err(e) => tried = Some(e),
        }
    }
    Err(tried.or(skipped).unwrap_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, format!("cannot resolve {label}"))))
}

/// The error of an address [`connect_first`] skipped because it is not this machine's. Its own
/// type, so a real connect refused with `PermissionDenied` (a firewall blocking loopback) is not
/// mistaken for it.
#[derive(Debug, thiserror::Error)]
#[error("{label}: the control channel is loopback only, not {ip}")]
struct NotLoopback {
    label: String,
    ip: std::net::IpAddr,
}

/// Whether `e` is [`connect_first`]'s refusal of an address off the machine.
fn is_not_loopback(e: &std::io::Error) -> bool {
    e.get_ref().is_some_and(|inner| inner.is::<NotLoopback>())
}

/// How a single attempt failed, deciding the retry and the wording above.
enum Failure {
    /// The connection could not be established or authenticated: nothing was sent.
    NotSent(String),
    /// The request was sent and the reply was lost: the outcome is uncertain.
    Transport(String),
    /// The call's own timeout elapsed. Retrying would only double the wait.
    TimedOut(()),
    /// The app answered (ok or error) or the request was refused before it was sent.
    Definite(AutomationError),
}

/// Outer `Err` = transport failure with an uncertain outcome; inner = app-level result.
async fn exchange(conn: &mut Conn, id: u64, method: &str, params: &Value) -> Result<Result<Value, AutomationError>, AutomationError> {
    let mut line = serde_json::to_string(&json!({"id": id, "method": method, "params": params})).map_err(|e| AutomationError::Other(e.to_string()))?;
    line.push('\n');
    if line.len() > MAX_REQUEST_BYTES {
        return Ok(Err(AutomationError::BadRequest(format!("request is {} bytes; maximum is {MAX_REQUEST_BYTES}", line.len()))));
    }
    let io = |e: std::io::Error| AutomationError::Bridge(e.to_string());
    conn.1.write_all(line.as_bytes()).await.map_err(io)?;
    conn.1.flush().await.map_err(io)?;
    let mut buf = Vec::new();
    loop {
        buf.clear();
        // Read raw bytes so truncation inside a UTF-8 character still reports the
        // budget error instead of a decoding/transport error.
        let n = (&mut conn.0).take((MAX_RESPONSE_BYTES + 1) as u64).read_until(b'\n', &mut buf).await.map_err(io)?;
        if n > MAX_RESPONSE_BYTES {
            return Ok(Err(AutomationError::BadRequest(format!("bridge response exceeds {MAX_RESPONSE_BYTES} bytes; operation may have completed"))));
        }
        if n == 0 {
            return Err(AutomationError::Bridge("connection closed by the app".into()));
        }
        let Ok(v) = serde_json::from_slice::<Value>(&buf) else {
            continue;
        };
        if v.get("id").and_then(Value::as_u64) != Some(id) {
            continue; // stale reply from an earlier, timed-out request
        }
        return Ok(if v.get("ok").and_then(Value::as_bool) == Some(true) {
            Ok(v.get("result").cloned().unwrap_or(Value::Null))
        } else {
            Err(AutomationError::App(v.get("error").and_then(Value::as_str).unwrap_or("unknown error").to_owned()))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_call_timeout_stays_below_the_app_reply_deadline() {
        // At or above the app's 60s deadline, callers would see their own cutoff first.
        assert!(DEFAULT_CALL_TIMEOUT < Duration::from_secs(60));
    }

    #[test]
    fn idle_reconnect_stays_below_the_app_idle_cutoff() {
        // Reconnecting later than IO_TIMEOUT would send into a socket the app dropped.
        assert!(IDLE_RECONNECT < IO_TIMEOUT);
    }

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap()
    }

    /// Documentation addresses (RFC 5737, RFC 3849): nothing is ever sent to them.
    fn outside(port: u16) -> [SocketAddr; 2] {
        [SocketAddr::from(([192, 0, 2, 5], port)), SocketAddr::new("2001:db8::1".parse().unwrap(), port)]
    }

    /// A loopback port nothing listens on.
    fn closed_port() -> u16 {
        std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
    }

    /// Connects for real only to loopback, and records every address it was asked for.
    async fn guarded(sa: SocketAddr) -> std::io::Result<TcpStream> {
        if sa.ip().is_loopback() { TcpStream::connect(sa).await } else { Err(std::io::Error::other(format!("test refused to leave the machine for {sa}"))) }
    }

    /// The token is written to every new connection, so an address that is not this machine's
    /// (a `localhost` sent elsewhere by the hosts file, say) is never even connected to.
    #[test]
    fn an_address_outside_this_machine_is_never_connected_to() {
        let mut tried = Vec::new();
        let result = runtime().block_on(connect_first("example:7878", outside(7878), |sa| {
            tried.push(sa);
            guarded(sa)
        }));
        assert!(tried.is_empty(), "connected to {tried:?}");
        let err = result.err().unwrap();
        assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied, "{err}");
        assert!(err.to_string().contains("loopback only"), "{err}");
        assert!(is_not_loopback(&err), "{err}");
        assert!(!is_not_loopback(&std::io::Error::new(std::io::ErrorKind::PermissionDenied, "access denied")));
    }

    /// In a mixed list only the loopback address is tried, and its real failure is the error
    /// reported, wherever the skipped addresses fall.
    #[test]
    fn a_mixed_list_tries_only_loopback_and_keeps_its_real_error() {
        let port = closed_port();
        let refused = SocketAddr::from(([127, 0, 0, 1], port));
        let [v4, v6] = outside(port);
        for addrs in [vec![v4, refused, v6], vec![refused, v4], vec![v6, refused]] {
            let mut tried = Vec::new();
            let result = runtime().block_on(connect_first("mixed", addrs.clone(), |sa| {
                tried.push(sa);
                guarded(sa)
            }));
            assert_eq!(tried, vec![refused], "{addrs:?}");
            let err = result.err().unwrap();
            assert_eq!(err.kind(), std::io::ErrorKind::ConnectionRefused, "{addrs:?}: {err}");
        }
    }

    /// Loopback still connects.
    #[test]
    fn a_loopback_address_connects() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let stream = runtime().block_on(connect_loopback(&addr.to_string(), &Net::default())).unwrap();
        assert_eq!(stream.peer_addr().unwrap(), addr);
        let (_, from) = listener.accept().unwrap();
        assert_eq!(from, stream.local_addr().unwrap());
    }

    const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    /// A one-connection stand-in for the app on loopback: it answers the `auth` line and one
    /// request, and hands back every line it received.
    fn fake_app() -> (u16, std::thread::JoinHandle<Vec<String>>) {
        use std::io::{BufRead as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let handle = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(3);
            let stream = loop {
                match listener.accept() {
                    Ok((s, _)) => break s,
                    Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
                    Err(_) => return Vec::new(),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
            let mut writer = stream;
            let mut lines = Vec::new();
            for _ in 0..2 {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    break;
                }
                let id = serde_json::from_str::<Value>(&line).unwrap()["id"].clone();
                writeln!(writer, "{}", json!({"id": id, "ok": true, "result": {"seen": true}})).unwrap();
                lines.push(line);
            }
            lines
        });
        (port, handle)
    }

    /// A [`Net`] whose resolver answers `addrs` and whose connector records each address it is
    /// handed, connecting for real only on loopback.
    fn scripted(addrs: Vec<SocketAddr>, tried: std::sync::Arc<std::sync::Mutex<Vec<SocketAddr>>>) -> Net {
        Net {
            resolve: std::sync::Arc::new(move |_| {
                let addrs = addrs.clone();
                Box::pin(async move { Ok(addrs) })
            }),
            connect: std::sync::Arc::new(move |sa| {
                tried.lock().unwrap().push(sa);
                Box::pin(guarded(sa))
            }),
        }
    }

    /// The client itself goes through the check: with `localhost` resolved off the machine, no
    /// address is tried and the app listening on loopback never sees the token.
    #[test]
    fn the_client_never_sends_the_token_to_an_address_off_the_machine() {
        let (port, app) = fake_app();
        let tried = std::sync::Arc::default();
        let client = BridgeClient::new(format!("localhost:{port}"), TOKEN).unwrap().with_net(scripted(outside(port).to_vec(), std::sync::Arc::clone(&tried)));
        let err = runtime().block_on(client.call("methods", json!({}))).err().unwrap();
        assert!(err.to_string().contains("loopback only"), "{err}");
        assert!(tried.lock().unwrap().is_empty(), "tried {:?}", tried.lock().unwrap());
        assert!(app.join().unwrap().is_empty(), "the app received a connection");
    }

    /// In a mixed resolution the client connects only to the loopback address, and the token
    /// reaches the app there.
    #[test]
    fn the_client_connects_only_to_the_loopback_address_it_resolved() {
        let (port, app) = fake_app();
        let tried = std::sync::Arc::default();
        let local = SocketAddr::from(([127, 0, 0, 1], port));
        let [v4, v6] = outside(port);
        let client = BridgeClient::new(format!("localhost:{port}"), TOKEN).unwrap().with_net(scripted(vec![v4, local, v6], std::sync::Arc::clone(&tried)));
        let result = runtime().block_on(client.call("methods", json!({}))).unwrap();
        assert_eq!(result["seen"], true);
        assert_eq!(*tried.lock().unwrap(), vec![local]);
        let lines = app.join().unwrap();
        assert!(lines.first().is_some_and(|l| l.contains(TOKEN) && l.contains(AUTH_METHOD)), "{lines:?}");
    }

    /// A real connect to loopback refused with `PermissionDenied` (a firewall or antivirus
    /// blocking loopback) is reported as a failed connection to the app, with the address and
    /// the hint, not as an address that was skipped.
    #[test]
    fn a_permission_denied_from_a_real_connect_keeps_the_app_hint() {
        let net = Net {
            resolve: std::sync::Arc::new(|_| Box::pin(async { Ok(vec![SocketAddr::from(([127, 0, 0, 1], 7878))]) })),
            connect: std::sync::Arc::new(|_| Box::pin(async { Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "access denied")) })),
        };
        let client = BridgeClient::new("127.0.0.1:7878", TOKEN).unwrap().with_net(net);
        let err = runtime().block_on(client.call("methods", json!({}))).err().unwrap().to_string();
        assert!(err.contains("cannot connect to 127.0.0.1:7878") && err.contains("localraster --control <port>"), "{err}");
        assert!(!err.contains("loopback only"), "{err}");
    }

    /// Nothing resolved, or nothing left after the skip: a clear error, not a panic.
    #[test]
    fn an_empty_list_is_an_error() {
        let err = runtime().block_on(connect_first("nowhere", Vec::new(), guarded)).err().unwrap();
        assert_eq!(err.kind(), std::io::ErrorKind::NotFound, "{err}");
    }
}
