use anarc_telemetry::counters::action_kind_for_tool;
use anarc_telemetry::schema::ErrorCode;

use super::protocol::{AgentRequest, AgentResponse};
#[cfg(windows)]
use super::transport;
use super::transport::{Endpoint, Stream};
use crate::paths::agent_socket::{lock_owner, record_owner, remove_dead_socket, resolve_socket};
use std::fs::{File, OpenOptions, create_dir_all, remove_file};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[cfg(windows)]
use crate::paths::agent_socket::write_endpoint;
#[cfg(windows)]
use std::net::TcpListener;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
#[cfg(unix)]
use std::os::unix::io::{AsRawFd, FromRawFd};
#[cfg(unix)]
use std::os::unix::net::UnixListener;

static RUNNING: AtomicBool = AtomicBool::new(false);
static ACTIVE_SOCKET: std::sync::Mutex<Option<(PathBuf, File, Option<String>)>> =
    std::sync::Mutex::new(None);

// Telemetry is best-effort: every helper below is infallible and never
// changes a reply or connection outcome. Only enums cross into the counters.
fn note_call(op: &str) {
    super::telemetry::telemetry()
        .counters
        .note_call(action_kind_for_tool(op));
}

fn note_error(code: ErrorCode) {
    super::telemetry::telemetry().counters.note_error(code);
}

enum Listener {
    #[cfg(unix)]
    Unix(UnixListener),
    #[cfg(windows)]
    Tcp(TcpListener),
}

impl Listener {
    fn set_nonblocking(&self, nonblocking: bool) -> std::io::Result<()> {
        match self {
            #[cfg(unix)]
            Self::Unix(listener) => listener.set_nonblocking(nonblocking),
            #[cfg(windows)]
            Self::Tcp(listener) => listener.set_nonblocking(nonblocking),
        }
    }

    fn accept(&self) -> std::io::Result<Stream> {
        match self {
            #[cfg(unix)]
            Self::Unix(listener) => listener.accept().map(|(stream, _)| Stream::Unix(stream)),
            #[cfg(windows)]
            Self::Tcp(listener) => listener.accept().map(|(stream, _)| Stream::Tcp(stream)),
        }
    }
}

struct Bound {
    listener: Listener,
    endpoint: Endpoint,
    path: PathBuf,
    owner: Option<File>,
    token: Option<String>,
}

#[cfg(unix)]
#[repr(C)]
struct UCred {
    pid: i32,
    uid: u32,
    gid: u32,
}

#[cfg(unix)]
unsafe extern "C" {
    fn getsockopt(
        sockfd: std::os::raw::c_int,
        level: std::os::raw::c_int,
        optname: std::os::raw::c_int,
        optval: *mut std::os::raw::c_void,
        optlen: *mut std::os::raw::c_uint,
    ) -> std::os::raw::c_int;
    fn getuid() -> u32;
}

#[cfg(unix)]
#[allow(irrefutable_let_patterns)] // Stream has one variant on Unix
fn verify_peer_uid(stream: &Stream) -> Result<(), &'static str> {
    let Stream::Unix(stream) = stream else {
        return Ok(());
    };
    let mut cred = UCred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut len = std::mem::size_of::<UCred>() as std::os::raw::c_uint;
    let ret = unsafe {
        getsockopt(
            stream.as_raw_fd(),
            1,  // SOL_SOCKET
            17, // SO_PEERCRED
            &mut cred as *mut UCred as *mut std::os::raw::c_void,
            &mut len,
        )
    };
    if ret != 0 {
        return Err("peer credentials unavailable");
    }
    if cred.uid != unsafe { getuid() } {
        return Err("uid mismatch");
    }
    Ok(())
}

#[cfg(windows)]
fn verify_peer_uid(_stream: &Stream) -> Result<(), &'static str> {
    Ok(())
}

#[cfg(unix)]
fn get_systemd_listener() -> Option<UnixListener> {
    if let Ok(listen_pid) = std::env::var("LISTEN_PID")
        && listen_pid.parse::<u32>().ok() != Some(std::process::id())
    {
        return None;
    }
    let fds: i32 = std::env::var("LISTEN_FDS").ok()?.parse().ok()?;
    if fds >= 1 {
        Some(unsafe { UnixListener::from_raw_fd(3) })
    } else {
        None
    }
}

#[cfg(unix)]
fn bind_platform() -> Result<Bound, String> {
    if let Some(listener) = get_systemd_listener() {
        let path = std::env::var("ANARC_CTL_SOCKET")
            .or_else(|_| std::env::var("ANARC_SOCKET_PATH"))
            .map(PathBuf::from)
            .unwrap_or_else(|_| resolve_socket(None, None).bind);
        return Ok(Bound {
            listener: Listener::Unix(listener),
            endpoint: Endpoint::Unix(path.clone()),
            path,
            owner: None,
            token: None,
        });
    }

    let unavailable = |_| "socket unavailable. use: anarc-ctl doctor";
    let path = resolve_socket(None, None).bind;
    if let Some(parent) = path.parent().filter(|path| !path.as_os_str().is_empty()) {
        create_dir_all(parent).map_err(unavailable)?;
    }
    let owner = lock_owner(&path, true).map_err(unavailable)?;
    let _ = remove_dead_socket(&path, &owner);
    let listener = UnixListener::bind(&path).map_err(unavailable)?;
    if let Err(error) = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
        .and_then(|()| record_owner(&owner, &path))
    {
        let _ = remove_file(&path);
        return Err(unavailable(error).into());
    }
    Ok(Bound {
        listener: Listener::Unix(listener),
        endpoint: Endpoint::Unix(path.clone()),
        path,
        owner: Some(owner),
        token: None,
    })
}

#[cfg(windows)]
fn bind_platform() -> Result<Bound, String> {
    let unavailable = |_| "socket unavailable. use: anarc-ctl doctor";
    let path = resolve_socket(None, None).bind;
    if let Some(parent) = path.parent().filter(|path| !path.as_os_str().is_empty()) {
        create_dir_all(parent).map_err(unavailable)?;
    }
    let owner = lock_owner(&path, true).map_err(unavailable)?;
    let _ = remove_dead_socket(&path, &owner);
    // The TCP endpoint disappears with the owning process, so any file left
    // behind is stale and safe to replace.
    let _ = remove_file(&path);
    let listener = TcpListener::bind(transport::loopback_addr(0)).map_err(unavailable)?;
    let addr = listener.local_addr().map_err(unavailable)?;
    let token = transport::new_token().map_err(|e| e.to_string())?;
    if let Err(error) =
        record_owner(&owner, &path).and_then(|()| write_endpoint(&path, addr.port(), &token))
    {
        let _ = remove_file(&path);
        return Err(unavailable(error).into());
    }
    Ok(Bound {
        listener: Listener::Tcp(listener),
        endpoint: Endpoint::Tcp {
            addr,
            token: token.clone(),
        },
        path,
        owner: Some(owner),
        token: Some(token),
    })
}

pub fn is_running() -> bool {
    RUNNING.load(Ordering::SeqCst)
}

pub fn start_server(
    handler_tx: async_channel::Sender<(AgentRequest, async_channel::Sender<AgentResponse>)>,
) -> Result<PathBuf, String> {
    let mut active = ACTIVE_SOCKET
        .lock()
        .map_err(|_| "socket unavailable. use: anarc-ctl doctor")?;
    if let Some((path, _, _)) = active.as_ref() {
        return Ok(path.clone());
    }

    let Bound {
        listener,
        endpoint,
        path,
        owner,
        token,
    } = bind_platform()?;

    RUNNING.store(true, Ordering::SeqCst);
    if let Some(owner) = owner {
        *active = Some((path.clone(), owner, token.clone()));
    }
    drop(active);

    let server = std::thread::Builder::new()
        .name("anarc-agent-server".into())
        .spawn(move || {
            let _ = listener.set_nonblocking(true);
            while RUNNING.load(Ordering::SeqCst) && !handler_tx.is_closed() {
                match listener.accept() {
                    Ok(mut stream) => {
                        if let Err(reason) = verify_peer_uid(&stream) {
                            eprintln!("anarc-agent: connection rejected: {reason}");
                            let _ = stream.set_write_timeout(Some(Duration::from_millis(100)));
                            let reply = AgentResponse::err(format!(
                                "connection rejected: {reason}. use: run Anarc and the harness as the same user"
                            ));
                            if let Ok(json) = serde_json::to_string(&reply) {
                                let _ = writeln!(stream, "{json}");
                            }
                            continue;
                        }
                        let h_tx = handler_tx.clone();
                        let auth = token.clone();
                        std::thread::Builder::new()
                            .name("anarc-agent-conn".into())
                            .spawn(move || {
                                handle_connection(stream, h_tx, auth);
                            })
                            .ok();
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => {
                        continue;
                    }
                    Err(e) => {
                        eprintln!("anarc-agent: accept error: {e}");
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            }
        });
    if server.is_err() {
        stop_server();
        return Err("server unavailable. use: status".into());
    }

    let _ = endpoint;
    Ok(path)
}

pub fn stop_server() {
    RUNNING.store(false, Ordering::SeqCst);
    if let Ok(mut guard) = ACTIVE_SOCKET.lock()
        && let Some((path, _owner, _token)) = guard.take()
    {
        #[cfg(unix)]
        let _ = remove_file(path);
        #[cfg(windows)]
        crate::paths::agent_socket::cleanup(&path);
    }
}

fn handle_connection(
    mut stream: Stream,
    handler_tx: async_channel::Sender<(AgentRequest, async_channel::Sender<AgentResponse>)>,
    token: Option<String>,
) {
    let reader = match stream.try_clone() {
        Ok(s) => BufReader::new(s),
        Err(_) => return,
    };
    let mut authenticated = token.is_none();
    if authenticated {
        super::telemetry::telemetry().counters.note_session();
    }

    for line in reader.lines() {
        if !RUNNING.load(Ordering::SeqCst) || handler_tx.is_closed() {
            break;
        }
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !authenticated {
            if trimmed != token.as_deref().unwrap_or("") {
                let reply = AgentResponse::err(
                    "connection rejected: agent token mismatch. use: run Anarc and the harness as the same user",
                );
                if let Ok(json) = serde_json::to_string(&reply) {
                    let _ = writeln!(stream, "{json}");
                }
                break;
            }
            authenticated = true;
            super::telemetry::telemetry().counters.note_session();
            continue;
        }

        let parsed = parse_client_command(trimmed);
        let op = parsed.as_ref().map_or("unknown", AgentRequest::op);
        // `do` calls are counted per DSL op in plugin.rs; all other requests
        // have a single, fixed action kind.
        if parsed.is_err() {
            note_error(ErrorCode::Other);
        } else if !matches!(&parsed, Ok(AgentRequest::Do { .. })) {
            note_call(op);
        }
        let response = match parsed {
            Ok(request) => wait_for_tab(request, Duration::from_secs(5), |request| {
                let (resp_tx, resp_rx) = async_channel::bounded(1);
                if handler_tx.try_send((request, resp_tx)).is_err() {
                    note_error(ErrorCode::Other);
                    return AgentResponse::err("agent busy. use: status");
                }
                resp_rx.recv_blocking().unwrap_or_else(|_| {
                    note_error(ErrorCode::Other);
                    AgentResponse::err("agent disconnected. use: status")
                })
            }),
            Err(message) => AgentResponse::err(message),
        };

        let reply_bytes = response
            .result
            .as_ref()
            .or(response.error.as_ref())
            .map_or(0, String::len);
        log_call(op, response.ok, reply_bytes);
        let json = match serde_json::to_string(&response) {
            Ok(s) => s,
            Err(_) => r#"{"ok":false,"error":"invalid reply. use: status"}"#.into(),
        };
        if writeln!(stream, "{json}").is_err() {
            break;
        }
    }
    // Session end: best-effort daily rollup. Consent and kill switches are
    // checked at the single send site; this never affects the connection.
    super::telemetry::flush_daily(env!("CARGO_PKG_VERSION"));
}

fn log_call(op: &str, ok: bool, reply_bytes: usize) {
    let dir = crate::paths::data_dir().join("agent");
    if create_dir_all(&dir).is_err() {
        return;
    }
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    if let Ok(mut log) = options.open(dir.join("log.jsonl")) {
        let line = serde_json::json!({ "op": op, "ok": ok, "reply_bytes": reply_bytes,
                                      "est_tokens": reply_bytes as f64 / 3.5 });
        let _ = log.write_all(format!("{line}\n").as_bytes());
    }
}

fn wait_for_tab(
    mut request: AgentRequest,
    timeout: Duration,
    mut dispatch: impl FnMut(AgentRequest) -> AgentResponse,
) -> AgentResponse {
    let deadline = Instant::now() + timeout;
    let mut response = dispatch(request.clone());
    while let Some(tab) = response.pending_tab.take() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        if let Some(target) = request.target_tab_mut() {
            *target = Some(tab);
        }
        std::thread::sleep(remaining.min(Duration::from_millis(50)));
        response = dispatch(request.clone());
    }
    if response.pending_tab.is_some() {
        note_error(ErrorCode::Timeout);
    }
    response
}

pub fn parse_client_command(input: &str) -> Result<AgentRequest, &'static str> {
    if let Ok(req) = serde_json::from_str::<AgentRequest>(input) {
        return Ok(req);
    }

    let parts: Vec<&str> = input.split_whitespace().collect();
    let cmd = parts.first().copied().unwrap_or("");

    Ok(match cmd {
        "see" => {
            let scope = parts.get(1).map(|s| s.to_string());
            AgentRequest::See {
                tab_id: None,
                scope,
                max_name_len: None,
            }
        }
        "read" => {
            let target = parts.get(1).map(|s| s.to_string());
            let mode = parts.get(2).map(|s| s.to_string());
            AgentRequest::Read {
                tab_id: None,
                target,
                mode,
                max: None,
            }
        }
        "find" => {
            let query = parts.get(1..).map(|s| s.join(" ")).unwrap_or_default();
            AgentRequest::Find {
                tab_id: None,
                query,
            }
        }
        "wait" => AgentRequest::Do {
            tab_id: None,
            ops: input.to_string(),
            delay_ms: None,
        },
        "eval" | "evaluate" => {
            let script = input.strip_prefix(cmd).unwrap_or("").trim().to_string();
            AgentRequest::Eval {
                tab_id: None,
                script,
            }
        }
        "set-value" | "set_value" => {
            let target = parts.get(1).map(|s| s.to_string());
            let val = parts.get(2..).map(|s| s.join(" ")).unwrap_or_default();
            AgentRequest::SetValue {
                tab_id: None,
                target,
                value: val,
                mode: None,
                no_wait: None,
                wait_ms: None,
            }
        }
        "wait-for" | "wait_for" => {
            let condition = parts
                .get(1)
                .map(|s| s.to_string())
                .unwrap_or_else(|| "stable".into());
            let target = parts.get(2).map(|s| s.to_string());
            let timeout_ms = parts.get(3).and_then(|s| s.parse::<u64>().ok());
            AgentRequest::WaitFor {
                tab_id: None,
                condition,
                target,
                timeout_ms,
            }
        }
        "tabs" => AgentRequest::Tabs,
        "downloads" => AgentRequest::Downloads {
            limit: parts.get(1).and_then(|s| s.parse::<usize>().ok()),
            wait_ms: None,
            query: None,
        },
        "doctor" => AgentRequest::Doctor,
        "cleanup" => AgentRequest::Cleanup {
            task_id: parts.get(1).map(|s| s.to_string()),
            keep_failed: None,
        },
        "pause" => AgentRequest::Pause,
        "resume" => AgentRequest::Resume,
        "status" => AgentRequest::Status,
        _ => return Err("unknown command. use: tabs"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_for_delayed_browser_and_returns_timeout() {
        let request = AgentRequest::See {
            tab_id: None,
            scope: None,
            max_name_len: None,
        };
        let pending = || {
            let mut response = AgentResponse::err("tab not ready, retry in 1s");
            response.pending_tab = Some("test-tab".into());
            response
        };
        let mut calls = 0;
        let response = wait_for_tab(request.clone(), Duration::from_secs(3), |request| {
            calls += 1;
            if calls == 1 {
                return pending();
            }
            assert!(
                matches!(request, AgentRequest::See { tab_id: Some(id), .. } if id == "test-tab")
            );
            AgentResponse::success("ready")
        });
        assert!(response.ok);
        assert_eq!(calls, 2);

        let response = wait_for_tab(request.clone(), Duration::from_millis(10), |_| pending());
        assert_eq!(
            response.error.as_deref(),
            Some("tab not ready, retry in 1s")
        );

        let mut calls = 0;
        let missing = super::super::plugin::no_such_tab("1* chatgpt.com, 2 about:blank");
        let response = wait_for_tab(request, Duration::from_secs(3), |_| {
            calls += 1;
            AgentResponse::err(&missing)
        });
        assert_eq!(response.error.as_deref(), Some(missing.as_str()));
        assert_eq!(calls, 1);
    }

    #[test]
    fn test_parse_client_command_json_and_plain() {
        assert_eq!(
            parse_client_command("bogus").err(),
            Some("unknown command. use: tabs")
        );
        let json = r#"{"cmd":"see","scope":"all"}"#;
        let req = parse_client_command(json);
        assert!(matches!(req, Ok(AgentRequest::See { scope: Some(scope), .. }) if scope == "all"));

        let plain = "find submit button";
        let req2 = parse_client_command(plain);
        assert!(matches!(req2, Ok(AgentRequest::Find { query, .. }) if query == "submit button"));
    }
}
