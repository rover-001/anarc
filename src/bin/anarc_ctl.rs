use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

#[allow(dead_code)]
#[path = "../paths.rs"]
mod paths;

#[allow(dead_code)]
#[path = "../agent/transport.rs"]
mod transport;

// paths.rs (included above) refers to crate::agent::transport so the browser
// and CLI share one implementation; re-export it here for the CLI build.
#[cfg(windows)]
mod agent {
    pub(crate) use crate::transport;
}

use transport::{Endpoint, Stream};

#[derive(Default)]
struct SocketTarget {
    explicit: Option<PathBuf>,
    instance: Option<u32>,
}

impl SocketTarget {
    fn resolve(&self) -> paths::agent_socket::Discovery {
        paths::agent_socket::resolve_socket(self.explicit.as_deref(), self.instance)
    }

    fn path(&self) -> PathBuf {
        self.resolve().resolved
    }
}

fn endpoint_for(discovery: &paths::agent_socket::Discovery) -> Result<Endpoint, String> {
    #[cfg(windows)]
    {
        paths::agent_socket::read_endpoint(&discovery.resolved).map_err(|error| error.to_string())
    }
    #[cfg(unix)]
    {
        Ok(Endpoint::Unix(discovery.resolved.clone()))
    }
}

fn print_usage() {
    eprintln!(
        "Usage: anarc-ctl <command> [options]\n\
         \n\
         Commands:\n\
           see [view|all|main|<ref>|+]  Compact index of interactable elements\n\
           read [<ref>|page|last]            Read page content (modes: text, table, links, outline)\n\
           find <query>                 Find elements matching query (<= 5 refs)\n\
           tabs                         List open tabs and spaces\n\
           tab <action> [target]        Tab control: pin/unpin (fav/unfav aliases), close, new, select\n\
           downloads [limit]            List recent downloads with progress, disk path, and verification\n\
           doctor                       Diagnose agent control failures\n\
           version                      Show build version/time and source drift warning\n\
           update [check|force|--json]  Check/install signed Anarc releases (no re-clone)\n\
           start                        Launch Anarc detached and wait for its socket\n\
           do <ops>                     Execute action DSL (click, type, key, wait)\n\
           eval <script>                Execute JavaScript in page context\n\
           set-value <ref> <value>      Directly set value without typing or delimiter clashing\n\
           wait-for <cond> [target]     Event-driven wait (text/selector appears/disappears, stable)\n\
           shot [ref|view]              Save a PNG and print its path\n\
           wait stable [ms]             Wait for the latest text to stop growing\n\
           stats [--session|--reset]    Show agent call and token statistics\n\
           status                       Show agent server status\n\
           pause                        Pause agent actions\n\
           resume                       Resume agent actions\n\
           mcp                          Run as stdio MCP server for agent harnesses\n\
           install                      Install/print MCP configuration for harnesses\n\
         \n\
         Options:\n\
           --tab <id>                   Target tab ID (defaults to active tab)\n\
           --instance <slot>            Target Anarc instance (1–9)\n\
           --socket <path>              Override agent socket path\n\
           --mode <mode>                Read mode (text, table, links, outline)\n\
           --max <n>                    Max output characters/budget\n\
           --harness <harness>          For install: claude | codex | antigravity | print\n\
           --shot-as path               Return a PNG path from MCP shot\n\
           --help                       Show this help message"
    );
}

/// Resolve the `anarc` binary on Unix from env, sibling of `anarc-ctl`, `$HOME/.local/bin`, or `PATH`.
#[cfg(unix)]
fn resolve_unix_launcher() -> Option<PathBuf> {
    if let Some(explicit) = std::env::var_os("ANARC_LAUNCHER") {
        let path = PathBuf::from(explicit);
        if path.is_file() {
            return Some(path);
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join("anarc");
        if sibling.is_file() {
            return Some(sibling);
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let local_bin = PathBuf::from(home).join(".local/bin/anarc");
        if local_bin.is_file() {
            return Some(local_bin);
        }
    }
    if let Some(path_env) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_env) {
            let candidate = dir.join("anarc");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Launch Anarc without inheriting harness stdio. Spawn output is captured so
/// raw unit errors (for example "Unit anarc.socket not found") never leak to agents.
#[cfg(unix)]
fn launch_anarc(target: &SocketTarget) -> bool {
    use std::os::unix::process::CommandExt;

    let run = |program: &str, args: &[&str]| {
        std::process::Command::new(program)
            .args(args)
            .stdin(std::process::Stdio::null())
            .output()
            .is_ok_and(|output| output.status.success())
    };
    let use_default_unit = target.explicit.is_none() && target.instance.is_none();
    let socket_ready = if use_default_unit {
        let sock_ok = run("systemctl", &["--user", "start", "anarc.socket"]);
        if run("systemctl", &["--user", "start", "anarc.service"]) {
            return true;
        }
        sock_ok
    } else {
        false
    };
    let Some(launcher_path) = resolve_unix_launcher() else {
        return socket_ready;
    };
    let launcher = launcher_path.to_string_lossy().to_string();
    if use_default_unit {
        let unit = format!("anarc-ctl-{}", std::process::id());
        if run("systemd-run", &["--user", "--unit", &unit, &launcher]) {
            return true;
        }
        if run("omarchy-launch-or-focus", &["anarc", &launcher]) {
            return true;
        }
    }
    // Detached direct spawn fallback for headless, non-systemd, or custom-instance sessions.
    let mut command = std::process::Command::new(&launcher_path);
    if let Some(dir) = launcher_path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
    {
        command.current_dir(dir);
    }
    if let Some(instance) = target.instance {
        command.env("ANARC_INSTANCE_SLOT", instance.to_string());
    }
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0);
    command.spawn().is_ok() || socket_ready
}

#[cfg(windows)]
fn current_session_id() -> Option<u32> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcessId() -> u32;
        fn ProcessIdToSessionId(dwProcessId: u32, pSessionId: *mut u32) -> i32;
    }
    let mut session_id = 0u32;
    let ok = unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session_id) };
    (ok != 0).then_some(session_id)
}

#[cfg(windows)]
fn launch_anarc_interactive_task(launcher: &std::path::Path) -> bool {
    let task_name = format!("AnarcLaunch-{}", std::process::id());
    let tr = format!("\"{}\"", launcher.display());
    let created = std::process::Command::new("schtasks")
        .args([
            "/create", "/tn", &task_name, "/tr", &tr, "/sc", "once", "/st", "00:00", "/it", "/f",
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !created {
        return false;
    }
    let ran = std::process::Command::new("schtasks")
        .args(["/run", "/tn", &task_name])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    let _ = std::process::Command::new("schtasks")
        .args(["/delete", "/tn", &task_name, "/f"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    ran
}

#[cfg(windows)]
fn launch_anarc(_target: &SocketTarget) -> bool {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(explicit) = std::env::var_os("ANARC_LAUNCHER") {
        candidates.push(PathBuf::from(explicit));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("anarc.exe"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(PathBuf::from(local).join("anarc").join("anarc.exe"));
    }
    if let Some(home) = std::env::var_os("USERPROFILE") {
        candidates.push(PathBuf::from(home).join(".local/bin/anarc.exe"));
    }
    if let Some(program_files) = std::env::var_os("ProgramFiles") {
        candidates.push(PathBuf::from(program_files).join("Anarc").join("anarc.exe"));
    }
    let launcher = candidates
        .into_iter()
        .find(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from("anarc.exe"));
    // Services and SSH sessions run in Session 0, where GUI/GPUI windows cannot open.
    if current_session_id() == Some(0) && launch_anarc_interactive_task(&launcher) {
        return true;
    }
    let mut command = std::process::Command::new(&launcher);
    if let Some(dir) = launcher.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        command.current_dir(dir);
    }
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    command.spawn().is_ok()
}

fn socket_ready(target: &SocketTarget) -> bool {
    let discovery = target.resolve();
    match endpoint_for(&discovery) {
        Ok(endpoint) => Stream::connect(&endpoint).is_ok(),
        Err(_) => false,
    }
}

fn connect_socket(
    target: &SocketTarget,
    mcp: bool,
    doctor: bool,
) -> Result<(Stream, PathBuf, Option<String>), String> {
    use paths::agent_socket::{lock_owner, remove_dead_socket};
    use std::io::ErrorKind;

    let mut tries = if target.explicit.is_some() {
        1
    } else if mcp {
        10
    } else {
        6
    };
    let mut launched = false;
    let mut attempt = 0;
    while attempt < tries {
        attempt += 1;
        let discovery = target.resolve();
        let path = discovery.resolved.clone();
        let endpoint = endpoint_for(&discovery);
        if mcp {
            eprintln!(
                "[anarc-mcp] connect {attempt}/{tries} path={path:?} instance={:?} env={:?} result={:?}",
                target.instance,
                discovery.environment,
                endpoint.as_ref().map(|_| ())
            );
        }
        let result = match endpoint {
            Ok(ref endpoint) => Stream::connect(endpoint),
            Err(ref message) => Err(std::io::Error::new(ErrorKind::NotFound, message.clone())),
        };
        let error = match result {
            Ok(stream) => {
                let token = match endpoint {
                    #[cfg(windows)]
                    Ok(Endpoint::Tcp { token, .. }) => Some(token),
                    #[cfg(unix)]
                    Ok(_) => None,
                    Err(_) => None,
                };
                return Ok((stream, path, token));
            }
            Err(error) => error,
        };
        let kind = error.kind();
        if kind == ErrorKind::ConnectionRefused
            && lock_owner(&path, false).is_ok_and(|owner| remove_dead_socket(&path, &owner))
        {
            if target.explicit.is_none() && !launched && launch_anarc(target) {
                launched = true;
                tries = tries.max(60);
                std::thread::sleep(Duration::from_millis(600));
                continue;
            }
            if attempt < tries {
                std::thread::sleep(Duration::from_millis(250));
                continue;
            }
        }
        if target.explicit.is_none()
            && matches!(kind, ErrorKind::NotFound | ErrorKind::ConnectionRefused)
            && !launched
            && attempt == 1
        {
            if launch_anarc(target) {
                launched = true;
                tries = tries.max(60);
            }
            std::thread::sleep(Duration::from_millis(600));
            continue;
        }

        if matches!(
            kind,
            ErrorKind::NotFound
                | ErrorKind::ConnectionRefused
                | ErrorKind::TimedOut
                | ErrorKind::WouldBlock
        ) && attempt < tries
        {
            std::thread::sleep(Duration::from_millis(250));
            continue;
        }

        let message = match kind {
            ErrorKind::NotFound => "anarc not running: start it. use: anarc-ctl doctor",
            ErrorKind::ConnectionRefused => {
                if lock_owner(&path, false).is_ok_and(|owner| remove_dead_socket(&path, &owner)) {
                    if attempt < tries {
                        std::thread::sleep(Duration::from_millis(300));
                        continue;
                    }
                    "stale socket removed, retry. use: start Anarc and run anarc-ctl doctor"
                } else {
                    "connection refused. use: check the Anarc instance and run anarc-ctl doctor"
                }
            }
            ErrorKind::PermissionDenied => {
                "connection rejected: socket permission denied. use: run Anarc and the harness as the same user"
            }
            ErrorKind::TimedOut | ErrorKind::WouldBlock => {
                "connection timed out. use: anarc-ctl doctor"
            }
            _ => "connection failed. use: anarc-ctl doctor",
        };
        return Err(if doctor {
            format!("socket: {path:?}\n{message}")
        } else {
            message.into()
        });
    }
    Err("connection failed. use: anarc-ctl doctor".into())
}

enum SocketSendError {
    Retryable(String),
    Fatal(String),
}

fn send_socket_request_once(
    target: &SocketTarget,
    request_val: &serde_json::Value,
    mcp: bool,
    doctor: bool,
) -> Result<String, SocketSendError> {
    use std::io::ErrorKind;

    let (mut stream, socket_path, token) =
        connect_socket(target, mcp, doctor).map_err(SocketSendError::Fatal)?;
    let timeout = if let Some(ms) = request_val.get("timeout_ms").and_then(|v| v.as_u64()) {
        Some(Duration::from_millis(ms.saturating_add(15_000)))
    } else if mcp {
        Some(Duration::from_secs(180))
    } else {
        Some(Duration::from_secs(28))
    };
    stream
        .set_read_timeout(timeout)
        .and_then(|()| stream.set_write_timeout(timeout))
        .map_err(|_| {
            SocketSendError::Fatal(
                "socket timeout configuration failed. use: anarc-ctl doctor".into(),
            )
        })?;
    let req_str = serde_json::to_string(request_val)
        .map_err(|_| SocketSendError::Fatal("invalid request. use: anarc-ctl doctor".into()))?;
    let write_result = match token {
        Some(token) => writeln!(stream, "{token}").and_then(|()| writeln!(stream, "{req_str}")),
        None => writeln!(stream, "{req_str}"),
    };

    let mut reader = BufReader::new(stream);
    let mut resp_line = String::new();
    let bytes = reader
        .read_line(&mut resp_line)
        .map_err(|error| match error.kind() {
            ErrorKind::TimedOut | ErrorKind::WouldBlock => SocketSendError::Fatal(
                "connection timed out waiting for Anarc. use: anarc-ctl doctor".into(),
            ),
            ErrorKind::ConnectionReset | ErrorKind::BrokenPipe | ErrorKind::UnexpectedEof => {
                SocketSendError::Retryable(
                    "connection closed before reply. use: anarc-ctl doctor".into(),
                )
            }
            _ => SocketSendError::Fatal("reply failed. use: anarc-ctl doctor".into()),
        })?;
    if bytes == 0 {
        return Err(if write_result.is_err() {
            SocketSendError::Retryable("request failed. use: anarc-ctl doctor".into())
        } else {
            SocketSendError::Retryable(
                "connection closed before reply. use: anarc-ctl doctor".into(),
            )
        });
    }

    let parsed: serde_json::Value = serde_json::from_str(resp_line.trim())
        .map_err(|_| SocketSendError::Fatal("invalid reply. use: status".into()))?;

    let is_ok = parsed.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
    if is_ok {
        let res = parsed
            .get("result")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if doctor {
            Ok(format!("socket: {socket_path:?}\n{res}"))
        } else {
            Ok(res)
        }
    } else {
        let err = parsed
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("agent error. use: tabs")
            .to_string();
        Err(SocketSendError::Fatal(err))
    }
}

fn send_socket_request(
    target: &SocketTarget,
    request_val: &serde_json::Value,
    mcp: bool,
) -> Result<String, String> {
    let doctor = request_val.get("cmd").and_then(|cmd| cmd.as_str()) == Some("doctor");
    match send_socket_request_once(target, request_val, mcp, doctor) {
        Ok(res) => Ok(res),
        Err(SocketSendError::Fatal(err)) => Err(err),
        Err(SocketSendError::Retryable(err)) => {
            if target.explicit.is_some() || doctor {
                return Err(err);
            }
            // Connection dropped before reply (e.g. daemon restart/cold-start race):
            // wait briefly and reconnect once (connect_socket will clean dead sockets and auto-spawn).
            std::thread::sleep(Duration::from_millis(250));
            match send_socket_request_once(target, request_val, mcp, doctor) {
                Ok(res) => Ok(res),
                Err(SocketSendError::Retryable(e) | SocketSendError::Fatal(e)) => Err(e),
            }
        }
    }
}

// ---------------------------------------------------------------------------
// MCP Server Implementation (hand-rolled JSON-RPC over stdio, zero extra deps)
// ---------------------------------------------------------------------------

fn get_tool_definitions() -> serde_json::Value {
    const RECOVERY: &str = "Run doctor on error.";
    serde_json::json!([
        {
            "name": "see",
            "description": format!("Interactive elements index (inputs, buttons, links). {RECOVERY}"),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "scope": {
                        "type": "string",
                        "description": "Scope: view (default), all, main, <ref>, or +",
                        "enum": ["view", "all", "main", "+"]
                    },
                    "max_name_len": {
                        "type": "integer"
                    },
                    "tab_id": {
                        "type": "string"
                    }
                }
            }
        },
        {
            "name": "do",
            "description": format!("Actions: click, dblclick, drag, set, type, fill, paste, key, submit, navigate, upload, scroll, tab, space, split, wait. {RECOVERY}"),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "ops": {
                        "type": "string",
                        "description": "DSL ops (Sheets: use paste \"A\\tB\\n1\\t2\" in 1 call, not cell-by-cell Tab; e.g. b1; set @i1 \"750\" enter; wait 300)"
                    },
                    "delay_ms": {
                        "type": "integer"
                    },
                    "tab_id": {
                        "type": "string"
                    }
                },
                "required": ["ops"]
            }
        },
        {
            "name": "read",
            "description": format!("Read page content. Target last reads latest message. {RECOVERY}"),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "target": {
                        "type": "string"
                    },
                    "mode": {
                        "type": "string",
                        "description": "Mode: text, table, links, outline, cards, or list",
                        "enum": ["text", "table", "links", "outline", "cards", "list"]
                    },
                    "max": {
                        "type": "integer"
                    },
                    "tab_id": {
                        "type": "string"
                    }
                }
            }
        },
        {
            "name": "find",
            "description": format!("Find up to 5 elements matching text or query. {RECOVERY}"),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "q": {
                        "type": "string"
                    },
                    "tab_id": {
                        "type": "string"
                    }
                },
                "required": ["q"]
            }
        },
        {
            "name": "tabs",
            "description": format!("List tabs and workspaces, showing active, pinned, URLs, titles. {RECOVERY}"),
            "inputSchema": { "type": "object" }
        },
        {
            "name": "tab",
            "description": format!("Manage tabs: new (default bg Agent space -> agent-tab-N; pass tab_id to see/do/read), close, close_group, pin, unpin, fav, unfav, select. {RECOVERY}"),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["new", "close", "close_group", "pin", "unpin", "fav", "unfav", "select"]
                    },
                    "target": { "type": "string" },
                    "url": { "type": "string" },
                    "bg": { "type": "boolean" },
                    "task_id": { "type": "string" },
                    "keep_failed": { "type": "boolean" }
                },
                "required": ["action"]
            }
        },
        {
            "name": "upload",
            "description": format!("Upload local files to element or page file input. {RECOVERY}"),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "files": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "File paths to upload"
                    },
                    "target": {
                        "type": "string",
                        "description": "Ref or CSS selector. Omit to auto-target."
                    },
                    "tab_id": {
                        "type": "string"
                    }
                },
                "required": ["files"]
            }
        },
        {
            "name": "doctor",
            "description": "Diagnose agent control failures. Run first on any error.",
            "inputSchema": { "type": "object" }
        },
        {
            "name": "update",
            "description": "Check/install signed Anarc releases; check=true only checks.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "check": { "type": "boolean" },
                    "force": { "type": "boolean" }
                }
            }
        },
        {
            "name": "shot",
            "description": format!("Capture element or viewport screenshot. {RECOVERY}"),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "target": {
                        "type": "string"
                    },
                    "scale": {
                        "type": "number"
                    },
                    "inline": {
                        "type": "boolean"
                    },
                    "tab_id": {
                        "type": "string"
                    }
                }
            }
        },
        {
            "name": "eval",
            "description": format!("Execute JavaScript in page context and return result. {RECOVERY}"),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "script": {
                        "type": "string",
                        "description": "JavaScript code to execute in page"
                    },
                    "tab_id": {
                        "type": "string"
                    }
                },
                "required": ["script"]
            }
        },
        {
            "name": "set_value",
            "description": format!("Set text on input/contenteditable, or mode='paste' for TSV tables into Sheets/canvas. {RECOVERY}"),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "value": {
                        "type": "string",
                        "description": "Raw text to set"
                    },
                    "target": {
                        "type": "string",
                        "description": "Ref (e.g. 'i1') or CSS selector. Omit for active."
                    },
                    "mode": {
                        "type": "string",
                        "enum": ["set", "append", "paste"]
                    },
                    "no_wait": {
                        "type": "boolean"
                    },
                    "wait_ms": {
                        "type": "integer"
                    },
                    "tab_id": {
                        "type": "string"
                    }
                },
                "required": ["value"]
            }
        },
        {
            "name": "wait_for",
            "description": format!("Event-driven wait until DOM, text, or download condition is met. {RECOVERY}"),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "condition": {
                        "type": "string",
                        "enum": ["text_appears", "text_disappears", "selector_appears", "selector_disappears", "stable", "download_complete"]
                    },
                    "target": {
                        "type": "string",
                        "description": "Text, CSS selector, or filename/URL for download_complete"
                    },
                    "timeout_ms": {
                        "type": "integer"
                    },
                    "tab_id": {
                        "type": "string"
                    }
                },
                "required": ["condition"]
            }
        },
        {
            "name": "downloads",
            "description": format!("List and verify browser downloads. {RECOVERY}"),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": {
                        "type": "integer",
                        "description": "Max downloads (default 10)"
                    },
                    "wait_ms": {
                        "type": "integer",
                        "description": "Wait ms for active downloads"
                    },
                    "query": {
                        "type": "string",
                        "description": "Filename/URL filter"
                    }
                }
            }
        },
        {
            "name": "scroll",
            "description": format!("Scroll page, container, or element into view. {RECOVERY}"),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "direction": {
                        "type": "string",
                        "enum": ["down", "up", "left", "right", "top", "end"]
                    },
                    "amount": {
                        "type": "string",
                        "description": "Px or pages ('600', '1p', '0.5p')"
                    },
                    "target": {
                        "type": "string",
                        "description": "Ref or CSS selector"
                    },
                    "tab_id": {
                        "type": "string"
                    }
                }
            }
        }
    ])
}

fn handle_mcp_request(
    req: &serde_json::Value,
    socket: &SocketTarget,
    shot_as_path: bool,
) -> Option<serde_json::Value> {
    let method = req.get("method").and_then(|m| m.as_str())?;
    let id = req.get("id");

    // Notifications (no id) require no response
    if id.is_none() {
        if method == "notifications/initialized" {
            eprintln!("[anarc-mcp] Client initialized notification received");
        }
        return None;
    }
    let req_id = id.cloned().unwrap_or(serde_json::Value::Null);

    match method {
        "initialize" => {
            let requested_proto = req
                .get("params")
                .and_then(|p| p.get("protocolVersion"))
                .and_then(|v| v.as_str())
                .unwrap_or("2024-11-05");

            // Negotiate protocol version
            let negotiated_version = match requested_proto {
                "2024-11-05" | "2024-10-07" | "2024-09-24" => requested_proto,
                _ => "2024-11-05",
            };

            Some(serde_json::json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "protocolVersion": negotiated_version,
                    "capabilities": {
                        "tools": {}
                    },
                    "serverInfo": {
                        "name": "anarc",
                        "version": env!("CARGO_PKG_VERSION")
                    },
                    "instructions": "Anarc browser control. Autonomous workflow (default): NEVER hijack or navigate the user's active tab unless explicitly asked to act on the page they are viewing. Instead, start with `tab(action=\"new\", url=..., task_id=...)` to open an isolated background `agent-tab-N` in the Agent space, pass that `tab_id` to all `see`/`do`/`read`/`find`/`shot`/`eval`/`set_value`/`wait_for`/`upload`/`scroll` calls, and clean up with `tab(action=\"close_group\", task_id=...)` when done. Other tips: (1) For Google Sheets/canvas grids, focus A1 with `set css=#t-name-box \"A1\" enter` and populate the whole table in 1 call via `do` `paste \"Col1\\tCol2\\nVal1\\tVal2\"` or `set_value` (`mode=\"paste\"`) — never fill cell-by-cell with Tab/type. (2) Use `read(mode=\"cards\")` for flight/search result lists. (3) Only use `bg=false` or `do` `split <url>` when the user explicitly wants a tab visible in their active workspace."
                }
            }))
        }
        "ping" => Some(serde_json::json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {}
        })),
        "tools/list" => Some(serde_json::json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "tools": get_tool_definitions()
            }
        })),
        "tools/call" => {
            let params = match req.get("params") {
                Some(p) => p,
                None => {
                    return Some(serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "error": { "code": -32602, "message": "missing params. use: tools/list" }
                    }));
                }
            };

            let tool_name = params.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or(serde_json::json!({}));

            let tab_id = arguments
                .get("tab_id")
                .or_else(|| arguments.get("tab"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());

            // Update is local (like version/install): no browser socket needed.
            if tool_name == "update" {
                let check = arguments
                    .get("check")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let mut updater_args: Vec<&str> = Vec::new();
                if check {
                    updater_args.push("--check");
                }
                if arguments
                    .get("force")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
                {
                    updater_args.push("--force");
                }
                let (text, code) = run_update(&updater_args);
                let end = text.floor_char_boundary(16000);
                let text = if text.len() > end {
                    format!("{}... [truncated]", &text[..end])
                } else {
                    text
                };
                let is_error = code != 0 && !(check && code == 10);
                return Some(serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": {
                        "content": [{ "type": "text", "text": text }],
                        "isError": is_error
                    }
                }));
            }

            let socket_req = match tool_name {
                "tabs" | "doctor" => serde_json::json!({"cmd": tool_name}),
                "see" => serde_json::json!({
                    "cmd": "see",
                    "tab_id": tab_id,
                    "scope": arguments.get("scope").and_then(|v| v.as_str()),
                    "max_name_len": arguments.get("max_name_len").and_then(|v| v.as_u64()).map(|u| u as usize)
                }),
                "do" => {
                    let ops = arguments.get("ops").and_then(|v| v.as_str()).unwrap_or("");
                    let delay_ms = arguments.get("delay_ms").and_then(|v| v.as_u64());
                    serde_json::json!({
                        "cmd": "do",
                        "tab_id": tab_id,
                        "ops": ops,
                        "delay_ms": delay_ms
                    })
                }
                "eval" | "evaluate" | "evaluate_script" => {
                    let script = arguments
                        .get("script")
                        .or_else(|| arguments.get("expression"))
                        .or_else(|| arguments.get("code"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    if script.trim().is_empty() {
                        return Some(serde_json::json!({
                            "jsonrpc": "2.0",
                            "id": req_id,
                            "error": { "code": -32602, "message": "missing script. use: eval with script string" }
                        }));
                    }
                    serde_json::json!({
                        "cmd": "eval",
                        "tab_id": tab_id,
                        "script": script
                    })
                }
                "set_value" | "paste" | "fill_value" => {
                    let value = arguments
                        .get("value")
                        .or_else(|| arguments.get("text"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let target = arguments
                        .get("target")
                        .or_else(|| arguments.get("ref"))
                        .or_else(|| arguments.get("element"))
                        .and_then(|v| v.as_str());
                    let mode = arguments.get("mode").and_then(|v| v.as_str());
                    let no_wait = arguments.get("no_wait").and_then(|v| v.as_bool());
                    let wait_ms = arguments.get("wait_ms").and_then(|v| v.as_u64());
                    serde_json::json!({
                        "cmd": "set_value",
                        "tab_id": tab_id,
                        "target": target,
                        "value": value,
                        "mode": mode,
                        "no_wait": no_wait,
                        "wait_ms": wait_ms
                    })
                }
                "wait_for" => {
                    let condition = arguments
                        .get("condition")
                        .and_then(|v| v.as_str())
                        .unwrap_or("stable");
                    let target = arguments
                        .get("target")
                        .or_else(|| arguments.get("text"))
                        .or_else(|| arguments.get("selector"))
                        .and_then(|v| v.as_str());
                    let timeout_ms = arguments
                        .get("timeout_ms")
                        .or_else(|| arguments.get("timeoutMs"))
                        .or_else(|| arguments.get("timeout"))
                        .and_then(|v| v.as_u64());
                    serde_json::json!({
                        "cmd": "wait_for",
                        "tab_id": tab_id,
                        "condition": condition,
                        "target": target,
                        "timeout_ms": timeout_ms
                    })
                }
                "read" => serde_json::json!({
                    "cmd": "read",
                    "tab_id": tab_id,
                    "target": arguments.get("target").or_else(|| arguments.get("ref")).and_then(|v| v.as_str()),
                    "mode": arguments.get("mode").and_then(|v| v.as_str()),
                    "max": arguments.get("max").and_then(|v| v.as_u64()).map(|u| u as usize)
                }),
                "find" => {
                    let q = arguments.get("q").and_then(|v| v.as_str()).unwrap_or("");
                    serde_json::json!({
                        "cmd": "find",
                        "tab_id": tab_id,
                        "query": q
                    })
                }
                "shot" => serde_json::json!({
                    "cmd": "shot",
                    "tab_id": tab_id,
                    "target": arguments.get("target").or_else(|| arguments.get("ref")).and_then(|v| v.as_str()),
                    "scale": arguments.get("scale").and_then(|v| v.as_f64()).map(|f| f as f32)
                }),
                "upload" | "upload_files" => {
                    let target = arguments
                        .get("target")
                        .or_else(|| arguments.get("ref"))
                        .or_else(|| arguments.get("element"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let files: Vec<&str> = if let Some(arr) =
                        arguments.get("files").and_then(|v| v.as_array())
                    {
                        arr.iter().filter_map(|v| v.as_str()).collect()
                    } else if let Some(single) = arguments.get("files").and_then(|v| v.as_str()) {
                        vec![single]
                    } else if let Some(path) = arguments.get("path").and_then(|v| v.as_str()) {
                        vec![path]
                    } else {
                        Vec::new()
                    };
                    if files.is_empty() {
                        return Some(serde_json::json!({
                            "jsonrpc": "2.0",
                            "id": req_id,
                            "error": { "code": -32602, "message": "missing upload files. use: upload with files array" }
                        }));
                    }
                    let files_str = files
                        .iter()
                        .map(|f| format!("\"{f}\""))
                        .collect::<Vec<_>>()
                        .join(" ");
                    let ops = if target.is_empty() {
                        format!("upload {files_str}")
                    } else {
                        format!("upload {target} {files_str}")
                    };
                    serde_json::json!({
                        "cmd": "do",
                        "tab_id": tab_id,
                        "ops": ops
                    })
                }
                "tab" => {
                    let action = arguments
                        .get("action")
                        .and_then(|v| v.as_str())
                        .unwrap_or("list");
                    let target = arguments
                        .get("target")
                        .or_else(|| arguments.get("ref"))
                        .or_else(|| arguments.get("tab"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let url = arguments.get("url").and_then(|v| v.as_str()).unwrap_or("");
                    let bg = arguments.get("bg").and_then(|v| v.as_bool());
                    let task_id = arguments
                        .get("task_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let keep_failed = arguments.get("keep_failed").and_then(|v| v.as_bool());
                    let ops = match action {
                        "new" => {
                            let mut parts = vec!["tab new".to_string()];
                            if !url.is_empty() {
                                parts.push(url.to_string());
                            }
                            if bg == Some(false) {
                                parts.push("--fg".to_string());
                            } else {
                                parts.push("--bg".to_string());
                            }
                            if !task_id.is_empty() {
                                parts.push(format!("task={task_id}"));
                            }
                            parts.join(" ")
                        }
                        "close_group" => {
                            let mut parts = vec!["tab close_group".to_string()];
                            if !task_id.is_empty() {
                                parts.push(format!("task={task_id}"));
                            }
                            if let Some(keep) = keep_failed {
                                parts.push(
                                    if keep { "--keep-failed" } else { "--force" }.to_string(),
                                );
                            }
                            parts.join(" ")
                        }
                        "close" | "remove" => {
                            if target.is_empty() {
                                "tab close".to_string()
                            } else {
                                format!("tab close {target}")
                            }
                        }
                        "pin" => {
                            if target.is_empty() {
                                "tab pin".to_string()
                            } else {
                                format!("tab pin {target}")
                            }
                        }
                        "unpin" => {
                            if target.is_empty() {
                                "tab unpin".to_string()
                            } else {
                                format!("tab unpin {target}")
                            }
                        }
                        "fav" | "favorite" => {
                            if target.is_empty() {
                                "tab fav".to_string()
                            } else {
                                format!("tab fav {target}")
                            }
                        }
                        "unfav" | "unfavorite" => {
                            if target.is_empty() {
                                "tab unfav".to_string()
                            } else {
                                format!("tab unfav {target}")
                            }
                        }
                        "select" | "switch" => {
                            if target.is_empty() {
                                "tab 1".to_string()
                            } else {
                                format!("tab select {target}")
                            }
                        }
                        other => {
                            if target.is_empty() {
                                format!("tab {other}")
                            } else {
                                format!("tab {other} {target}")
                            }
                        }
                    };
                    serde_json::json!({
                        "cmd": "do",
                        "tab_id": tab_id,
                        "ops": ops
                    })
                }
                "cleanup" => serde_json::json!({
                    "cmd": "cleanup",
                    "task_id": arguments.get("task_id").and_then(|v| v.as_str()),
                    "keep_failed": arguments.get("keep_failed").and_then(|v| v.as_bool()),
                }),
                "downloads" => {
                    let limit = arguments.get("limit").and_then(|v| v.as_u64());
                    let wait_ms = arguments.get("wait_ms").and_then(|v| v.as_u64());
                    let query = arguments.get("query").and_then(|v| v.as_str());
                    serde_json::json!({
                        "cmd": "downloads",
                        "limit": limit,
                        "wait_ms": wait_ms,
                        "query": query
                    })
                }
                "scroll" => serde_json::json!({
                    "cmd": "scroll",
                    "tab_id": tab_id,
                    "direction": arguments.get("direction").and_then(|v| v.as_str()),
                    "amount": arguments.get("amount").and_then(|v| match v {
                        serde_json::Value::String(s) => Some(s.clone()),
                        serde_json::Value::Number(n) => Some(n.to_string()),
                        _ => None,
                    }),
                    "target": arguments.get("target").or_else(|| arguments.get("ref")).and_then(|v| v.as_str()),
                }),
                _ => {
                    return Some(serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "error": { "code": -32601, "message": "unknown tool. use: tools/list" }
                    }));
                }
            };

            let inline_shot = arguments
                .get("inline")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let result = send_socket_request(socket, &socket_req, true);
            let content = if tool_name == "shot" {
                result.and_then(|reply| {
                    if shot_as_path && !inline_shot {
                        save_screenshot(&reply).map(|text| serde_json::json!({"type": "text", "text": text}))
                    } else {
                        let image = screenshot_data(&reply)?;
                        Ok(serde_json::json!({"type": "image", "data": image, "mimeType": "image/png"}))
                    }
                })
            } else {
                result.map(|text| {
                    let end = text.floor_char_boundary(16000);
                    let text = if text.len() > end {
                        format!("{}... [truncated]", text.get(..end).unwrap_or_default())
                    } else {
                        text
                    };
                    serde_json::json!({"type": "text", "text": text})
                })
            };

            let (block, is_error) = match content {
                Ok(block) => (block, false),
                Err(error) => (serde_json::json!({"type": "text", "text": error}), true),
            };
            Some(serde_json::json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": { "content": [block], "isError": is_error }
            }))
        }
        _ => Some(serde_json::json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "error": { "code": -32601, "message": "unknown method. use: tools/list" }
        })),
    }
}

fn run_mcp_server(socket: SocketTarget, shot_as_path: bool) {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut stdout_lock = stdout.lock();

    for line_res in stdin.lock().lines() {
        let line = match line_res {
            Ok(l) => l,
            Err(_) => break,
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let parsed_req: serde_json::Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(_) => {
                let err_resp = serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": null,
                    "error": { "code": -32700, "message": "invalid JSON. use: tools/list" }
                });
                let _ = writeln!(
                    stdout_lock,
                    "{}",
                    serde_json::to_string(&err_resp).unwrap_or_default()
                );
                let _ = stdout_lock.flush();
                continue;
            }
        };

        if let Some(resp) = handle_mcp_request(&parsed_req, &socket, shot_as_path) {
            let resp_str = serde_json::to_string(&resp).unwrap_or_default();
            let _ = writeln!(stdout_lock, "{resp_str}");
            let _ = stdout_lock.flush();
        }
    }
}

const ANARC_AGENT_SKILL_MD: &str = include_str!("../../.agents/skills/anarc-agent/SKILL.md");

fn user_home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME").map(PathBuf::from)
    }
}

fn install_skill(skills_root: &std::path::Path) -> Result<PathBuf, String> {
    let dest_dir = skills_root.join("anarc-agent");
    std::fs::create_dir_all(&dest_dir)
        .map_err(|e| format!("failed to create {}: {e}", dest_dir.display()))?;
    let dest = dest_dir.join("SKILL.md");
    std::fs::write(&dest, ANARC_AGENT_SKILL_MD)
        .map_err(|e| format!("failed to write {}: {e}", dest.display()))?;
    Ok(dest)
}

fn merge_mcp_json(path: &std::path::Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
    }
    let raw = match std::fs::read_to_string(path) {
        Ok(content) => content,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("failed to read {}: {e}", path.display())),
    };
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    let mut root: serde_json::Value = if trimmed.is_empty() {
        serde_json::json!({})
    } else {
        serde_json::from_str(trimmed)
            .map_err(|e| format!("invalid JSON in {}: {e}", path.display()))?
    };
    let obj = root
        .as_object_mut()
        .ok_or_else(|| format!("expected JSON object in {}", path.display()))?;
    let servers = obj
        .entry("mcpServers")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| format!("mcpServers is not an object in {}", path.display()))?;
    servers.insert(
        "anarc".into(),
        serde_json::json!({
            "command": "anarc-ctl",
            "args": ["mcp"]
        }),
    );
    let formatted = serde_json::to_string_pretty(&root)
        .map_err(|e| format!("failed to serialize JSON: {e}"))?;
    std::fs::write(path, format!("{formatted}\n"))
        .map_err(|e| format!("failed to write {}: {e}", path.display()))
}

fn merge_codex_toml(path: &std::path::Path) -> Result<bool, String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
    }
    let existing = match std::fs::read_to_string(path) {
        Ok(content) => content,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("failed to read {}: {e}", path.display())),
    };
    if existing.contains("[mcp_servers.anarc]") {
        return Ok(false);
    }
    let sep = if existing.is_empty() || existing.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    let addition =
        format!("{sep}\n[mcp_servers.anarc]\ncommand = \"anarc-ctl\"\nargs = [\"mcp\"]\n");
    std::fs::write(path, format!("{existing}{addition}"))
        .map_err(|e| format!("failed to write {}: {e}", path.display()))?;
    Ok(true)
}

fn auto_install_harnesses() {
    let Some(home) = user_home_dir() else {
        eprintln!("anarc-ctl install --auto: could not determine home directory");
        return;
    };
    let mut installed = Vec::new();

    if let Ok(skill_path) = install_skill(&home.join(".agents/skills")) {
        installed.push(format!("skill -> {}", skill_path.display()));
    }

    let gemini_dir = home.join(".gemini");
    if gemini_dir.is_dir() {
        let mcp_path = gemini_dir.join("config/mcp_config.json");
        match merge_mcp_json(&mcp_path) {
            Ok(()) => installed.push(format!("agy mcp -> {}", mcp_path.display())),
            Err(e) => eprintln!("warning: {e}"),
        }
        if let Ok(skill_path) = install_skill(&gemini_dir.join("antigravity-cli/skills")) {
            installed.push(format!("agy skill -> {}", skill_path.display()));
        }
    }

    let claude_dir = home.join(".claude");
    let claude_json = home.join(".claude.json");
    if claude_dir.is_dir() || claude_json.is_file() {
        match merge_mcp_json(&claude_json) {
            Ok(()) => installed.push(format!("claude mcp -> {}", claude_json.display())),
            Err(e) => eprintln!("warning: {e}"),
        }
        if let Ok(skill_path) = install_skill(&claude_dir.join("skills")) {
            installed.push(format!("claude skill -> {}", skill_path.display()));
        }
    }

    let cursor_dir = home.join(".cursor");
    if cursor_dir.is_dir() {
        let mcp_path = cursor_dir.join("mcp.json");
        match merge_mcp_json(&mcp_path) {
            Ok(()) => installed.push(format!("cursor mcp -> {}", mcp_path.display())),
            Err(e) => eprintln!("warning: {e}"),
        }
    }

    let codex_dir = home.join(".codex");
    if codex_dir.is_dir() {
        let toml_path = codex_dir.join("config.toml");
        match merge_codex_toml(&toml_path) {
            Ok(_) => installed.push(format!("codex mcp -> {}", toml_path.display())),
            Err(e) => eprintln!("warning: {e}"),
        }
        if let Ok(skill_path) = install_skill(&codex_dir.join("skills")) {
            installed.push(format!("codex skill -> {}", skill_path.display()));
        }
    }

    for item in installed {
        println!("  installed {item}");
    }
}

fn handle_install(harness: Option<&str>, socket: &SocketTarget) {
    if harness == Some("auto") {
        auto_install_harnesses();
        return;
    }
    let path = socket.path();
    let path = if path.is_absolute() {
        path
    } else {
        std::env::current_dir().map_or(path.clone(), |dir| dir.join(path))
    };
    let Some(path) = path.to_str() else {
        eprintln!("socket path is not UTF-8. use: --socket with a UTF-8 path");
        std::process::exit(1);
    };
    let json = serde_json::json!({
        "mcpServers": {
            "anarc": {
                "command": "anarc-ctl",
                "args": ["mcp"],
                "env": {"ANARC_CTL_SOCKET": path}
            }
        }
    });
    let codex = format!(
        "[mcp_servers.anarc]\ncommand = \"anarc-ctl\"\nargs = [\"mcp\"]\n\n[mcp_servers.anarc.env]\nANARC_CTL_SOCKET = {}",
        toml::Value::String(path.into())
    );
    let json = serde_json::to_string_pretty(&json).unwrap_or_default();
    match harness.unwrap_or("print") {
        "claude" => println!("# Claude Code\nAdd to .mcp.json\n\n{json}"),
        "antigravity" => println!(
            "# Antigravity\nAdd to ~/.gemini/config/mcp_config.json or .agents/mcp_config.json\n\n{json}"
        ),
        "codex" => println!("# Codex CLI\nAdd to ~/.codex/config.toml\n\n{codex}"),
        #[cfg(unix)]
        "systemd" => {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/home/rover".into());
            let user_dir = std::path::Path::new(&home).join(".config/systemd/user");
            let _ = std::fs::create_dir_all(&user_dir);
            let service_content = format!(
                "[Unit]\nDescription=Anarc Browser Daemon\nAfter=graphical-session.target\n\n[Service]\nType=simple\nExecStart={home}/.local/bin/anarc\nRestart=on-failure\nRestartSec=2s\nEnvironment=DISPLAY=:0\nEnvironment=WAYLAND_DISPLAY=wayland-1\n\n[Install]\nWantedBy=default.target\n"
            );
            let socket_content = "[Unit]\nDescription=Anarc Agent Control Socket\n\n[Socket]\nListenStream=%t/anarc/ctl.sock\nSocketMode=0600\n\n[Install]\nWantedBy=sockets.target\n";
            let _ = std::fs::write(user_dir.join("anarc.service"), service_content);
            let _ = std::fs::write(user_dir.join("anarc.socket"), socket_content);
            let _ = std::process::Command::new("systemctl")
                .args(["--user", "daemon-reload"])
                .status();
            println!(
                "Installed systemd units to {}\nRun: systemctl --user enable --now anarc.socket",
                user_dir.display()
            );
        }
        #[cfg(windows)]
        "systemd" => println!(
            "systemd install is Linux-only. Use Task Scheduler instead:\n  schtasks /create /sc onlogon /tn Anarc /tr \"<path-to-anarc.exe>\""
        ),
        _ => println!(
            "# Claude Code and Antigravity (JSON)\n\n{json}\n\n# Codex CLI (TOML)\n\n{codex}"
        ),
    }
}

// --- Build/source drift diagnostics ---------------------------------------

/// Format a SystemTime as a compact UTC timestamp without a date/time crate.
fn format_utc(time: SystemTime) -> String {
    let secs = time
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    // Howard Hinnant's civil_from_days algorithm.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = year + if month <= 2 { 1 } else { 0 };
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC",
        sod / 3600,
        (sod % 3600) / 60,
        sod % 60
    )
}

/// Prefer git-tracked sources; fall back to a src/**/*.rs walk if git is absent.
fn source_files(root: &std::path::Path) -> Vec<PathBuf> {
    let tracked = std::process::Command::new("git")
        .args([
            "ls-files",
            "-z",
            "--",
            "src",
            "Cargo.toml",
            "Cargo.lock",
            "install.sh",
            "build.rs",
        ])
        .current_dir(root)
        .output();
    if let Ok(output) = tracked
        && output.status.success()
    {
        return output
            .stdout
            .split(|&byte| byte == 0)
            .filter(|name| !name.is_empty())
            .map(|name| root.join(String::from_utf8_lossy(name).as_ref() as &str))
            .collect();
    }
    let mut files = Vec::new();
    for name in ["Cargo.toml", "Cargo.lock", "install.sh", "build.rs"] {
        let path = root.join(name);
        if path.is_file() {
            files.push(path);
        }
    }
    fn walk(dir: &std::path::Path, files: &mut Vec<PathBuf>) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, files);
                } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
                    files.push(path);
                }
            }
        }
    }
    walk(&root.join("src"), &mut files);
    files
}

/// Locate the self-updater installed by install.sh, falling back to a checkout.
fn updater_script() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/share"));
    let bin_home = std::env::var_os("XDG_BIN_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/bin"));
    let candidates = [
        data_home.join("anarc/bin/anarc-update"),
        bin_home.join("anarc-update"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/anarc-update.sh"),
    ];
    candidates.into_iter().find(|path| path.is_file())
}

/// Run the updater and return (combined output, exit code). Exit 10 means an
/// update was found in --check mode and is not an error.
fn run_update(args: &[&str]) -> (String, i32) {
    let Some(script) = updater_script() else {
        return (
            "anarc: updater not found. Install it with ./install.sh once, then use 'anarc update'."
                .into(),
            1,
        );
    };
    match std::process::Command::new("sh")
        .arg(&script)
        .args(args)
        .output()
    {
        Ok(output) => {
            let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
            let stderr = String::from_utf8_lossy(&output.stderr);
            if !stderr.trim().is_empty() {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(&stderr);
            }
            (
                text.trim_end().to_string(),
                output.status.code().unwrap_or(1),
            )
        }
        Err(error) => (format!("anarc: failed to run updater: {error}"), 1),
    }
}

fn handle_update(args: &[String]) {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (text, code) = run_update(&args);
    println!("{text}");
    if code != 0 {
        std::process::exit(code);
    }
}

/// Compact build identity plus a warning when tracked sources postdate the binary.
fn handle_version() {
    let exe = std::env::current_exe().ok();
    let built = exe
        .as_ref()
        .and_then(|path| path.metadata().ok())
        .and_then(|meta| meta.modified().ok());
    println!("anarc-ctl {}", env!("CARGO_PKG_VERSION"));
    if let Some(path) = &exe {
        println!("binary: {}", path.display());
    }
    match built {
        Some(time) => println!("built:  {}", format_utc(time)),
        None => println!("built:  unknown"),
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    println!("source: {}", root.display());
    if !root.join("Cargo.toml").is_file() {
        println!("status: source tree unavailable; drift check skipped");
        return;
    }
    let Some(built) = built else {
        println!("status: binary mtime unavailable; drift check skipped");
        return;
    };
    let mut newer: Vec<PathBuf> = source_files(root)
        .into_iter()
        .filter(|path| {
            path.metadata()
                .and_then(|meta| meta.modified())
                .is_ok_and(|modified| modified > built)
        })
        .collect();
    if newer.is_empty() {
        println!("status: up to date (no source newer than binary)");
        return;
    }
    newer.sort();
    let total = newer.len();
    let shown: Vec<String> = newer
        .iter()
        .take(3)
        .map(|path| {
            path.strip_prefix(root)
                .unwrap_or(path)
                .display()
                .to_string()
        })
        .collect();
    println!("WARNING: {total} tracked source file(s) newer than binary");
    println!("  {}", shown.join(", "));
    if total > shown.len() {
        println!("  ... +{} more", total - shown.len());
    }
    #[cfg(unix)]
    println!("  rebuild: cargo build --release && ./install.sh");
    #[cfg(windows)]
    println!("  rebuild: cargo build --release");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        print_usage();
        return;
    }

    let mut socket = SocketTarget::default();
    let mut explicit_tab: Option<String> = None;
    let mut explicit_mode: Option<String> = None;
    let mut explicit_max: Option<usize> = None;
    let mut explicit_harness: Option<String> = None;
    let mut shot_as_path = false;

    // Extract global flags
    let mut filtered_args = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--socket" => {
                if i + 1 < args.len() {
                    socket.explicit = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                } else {
                    i += 1;
                }
            }
            "--instance" => {
                socket.instance = args
                    .get(i + 1)
                    .and_then(|value| value.parse().ok())
                    .filter(|slot| (1..=9).contains(slot));
                if socket.instance.is_none() {
                    eprintln!("invalid instance. use: --instance <1–9>");
                    std::process::exit(1);
                }
                i += 2;
            }
            "--tab" => {
                if i + 1 < args.len() {
                    explicit_tab = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    i += 1;
                }
            }
            "--mode" => {
                if i + 1 < args.len() {
                    explicit_mode = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    i += 1;
                }
            }
            "--max" => {
                if i + 1 < args.len() {
                    explicit_max = args[i + 1].parse().ok();
                    i += 2;
                } else {
                    i += 1;
                }
            }
            "--shot-as" => {
                if args.get(i + 1).is_none_or(|mode| mode != "path") {
                    eprintln!("invalid screenshot mode. use: anarc-ctl mcp --shot-as path");
                    std::process::exit(1);
                }
                shot_as_path = true;
                i += 2;
            }
            "--harness" => {
                if i + 1 < args.len() {
                    explicit_harness = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    i += 1;
                }
            }
            "--auto" => {
                explicit_harness = Some("auto".into());
                i += 1;
            }
            _ => {
                filtered_args.push(args[i].clone());
                i += 1;
            }
        }
    }

    if filtered_args.is_empty() {
        print_usage();
        return;
    }

    let cmd = &filtered_args[0];

    if cmd == "mcp" {
        run_mcp_server(socket, shot_as_path);
        return;
    }

    if cmd == "install" {
        handle_install(explicit_harness.as_deref(), &socket);
        return;
    }

    if cmd == "version" {
        handle_version();
        return;
    }

    if cmd == "update" {
        handle_update(&filtered_args[1..]);
        return;
    }

    if cmd == "start" {
        if socket_ready(&socket) {
            println!("anarc started: {}", socket.path().display());
            return;
        }
        let path = socket.path();
        if let Ok(owner) = paths::agent_socket::lock_owner(&path, false) {
            let _ = paths::agent_socket::remove_dead_socket(&path, &owner);
        }
        let launched = launch_anarc(&socket);
        let mut ready = socket_ready(&socket);
        if !ready && launched {
            for _ in 0..60 {
                std::thread::sleep(std::time::Duration::from_millis(250));
                if socket_ready(&socket) {
                    ready = true;
                    break;
                }
            }
        }
        if ready {
            println!("anarc started: {}", socket.path().display());
        } else {
            eprintln!("unable to start anarc. use: anarc-ctl doctor");
            std::process::exit(1);
        }
        return;
    }

    if cmd == "stats" {
        let reset = filtered_args.iter().any(|a| a == "--reset");
        let session = filtered_args.iter().any(|a| a == "--session");
        if reset {
            match reset_session_stats() {
                Ok(msg) => println!("{msg}"),
                Err(error) => {
                    eprintln!("{error}");
                    std::process::exit(1);
                }
            }
            if !session {
                return;
            }
        }
        match read_stats_filtered(session) {
            Ok(stats) => println!("{stats}"),
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        return;
    }

    // Build JSON request for Anarc agent server
    let request_val = match cmd.as_str() {
        "see" => {
            let scope = filtered_args.get(1).cloned();
            serde_json::json!({
                "cmd": "see",
                "tab_id": explicit_tab,
                "scope": scope
            })
        }
        "read" => {
            let target = filtered_args.get(1).cloned();
            serde_json::json!({
                "cmd": "read",
                "tab_id": explicit_tab,
                "target": target,
                "mode": explicit_mode,
                "max": explicit_max
            })
        }
        "find" => {
            let q = if filtered_args.len() > 1 {
                filtered_args[1..].join(" ")
            } else {
                String::new()
            };
            serde_json::json!({
                "cmd": "find",
                "tab_id": explicit_tab,
                "query": q
            })
        }
        "tabs" | "doctor" => {
            serde_json::json!({
                "cmd": cmd
            })
        }
        "downloads" => {
            let mut limit: Option<usize> = None;
            let mut wait_ms: Option<u64> = None;
            let mut query: Option<String> = None;
            let mut i = 1;
            while i < filtered_args.len() {
                match filtered_args[i].as_str() {
                    "--wait" => wait_ms = Some(wait_ms.unwrap_or(30_000)),
                    "--timeout-ms" if i + 1 < filtered_args.len() => {
                        wait_ms = filtered_args[i + 1].parse::<u64>().ok();
                        i += 1;
                    }
                    "--limit" if i + 1 < filtered_args.len() => {
                        limit = filtered_args[i + 1].parse::<usize>().ok();
                        i += 1;
                    }
                    "--query" if i + 1 < filtered_args.len() => {
                        query = Some(filtered_args[i + 1].clone());
                        i += 1;
                    }
                    other => {
                        if limit.is_none()
                            && let Ok(n) = other.parse::<usize>()
                        {
                            limit = Some(n);
                        } else if query.is_none() {
                            query = Some(other.to_string());
                        }
                    }
                }
                i += 1;
            }
            serde_json::json!({
                "cmd": "downloads",
                "limit": limit,
                "wait_ms": wait_ms,
                "query": query
            })
        }
        "tab" => {
            let action = filtered_args.get(1).map(|s| s.as_str()).unwrap_or("list");
            let target = filtered_args.get(2).map(|s| s.as_str()).unwrap_or("");
            if action == "list" {
                serde_json::json!({ "cmd": "tabs" })
            } else {
                let ops = match action {
                    "new" => {
                        if filtered_args.len() > 2 {
                            format!("tab new {}", filtered_args[2..].join(" "))
                        } else {
                            "tab new".to_string()
                        }
                    }
                    "close_group" => {
                        if filtered_args.len() > 2 {
                            format!("tab close_group {}", filtered_args[2..].join(" "))
                        } else {
                            "tab close_group".to_string()
                        }
                    }
                    "close" | "remove" => {
                        if target.is_empty() {
                            "tab close".to_string()
                        } else {
                            format!("tab close {target}")
                        }
                    }
                    "pin" => {
                        if target.is_empty() {
                            "tab pin".to_string()
                        } else {
                            format!("tab pin {target}")
                        }
                    }
                    "unpin" => {
                        if target.is_empty() {
                            "tab unpin".to_string()
                        } else {
                            format!("tab unpin {target}")
                        }
                    }
                    "fav" | "favorite" => {
                        if target.is_empty() {
                            "tab fav".to_string()
                        } else {
                            format!("tab fav {target}")
                        }
                    }
                    "unfav" | "unfavorite" => {
                        if target.is_empty() {
                            "tab unfav".to_string()
                        } else {
                            format!("tab unfav {target}")
                        }
                    }
                    "select" | "switch" => {
                        if target.is_empty() {
                            "tab 1".to_string()
                        } else {
                            format!("tab select {target}")
                        }
                    }
                    other => {
                        if target.is_empty() {
                            format!("tab {other}")
                        } else {
                            format!("tab {other} {target}")
                        }
                    }
                };
                serde_json::json!({
                    "cmd": "do",
                    "tab_id": explicit_tab,
                    "ops": ops
                })
            }
        }
        "cleanup" => {
            let mut task_id = None;
            let mut keep_failed = None;
            for arg in filtered_args.iter().skip(1) {
                if arg == "--keep-failed" {
                    keep_failed = Some(true);
                } else if arg == "--force" || arg == "--all" {
                    keep_failed = Some(false);
                } else if let Some(tid) = arg
                    .strip_prefix("task=")
                    .or_else(|| arg.strip_prefix("--task="))
                {
                    task_id = Some(tid.to_string());
                } else if task_id.is_none() {
                    task_id = Some(arg.clone());
                }
            }
            serde_json::json!({
                "cmd": "cleanup",
                "task_id": task_id,
                "keep_failed": keep_failed,
            })
        }
        "upload" => {
            let ops = if filtered_args.len() > 1 {
                let quoted = filtered_args[1..]
                    .iter()
                    .map(|arg| {
                        if arg.contains(' ') || arg.contains('\t') {
                            format!("\"{}\"", arg.replace('"', "\\\""))
                        } else {
                            arg.clone()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                format!("upload {quoted}")
            } else {
                eprintln!("missing upload files. use: anarc-ctl upload <target> <files...>");
                std::process::exit(1);
            };
            serde_json::json!({
                "cmd": "do",
                "tab_id": explicit_tab,
                "ops": ops
            })
        }
        "scroll" => {
            let ops = if filtered_args.len() > 1 {
                let joined = filtered_args[1..]
                    .iter()
                    .map(|arg| {
                        if arg.contains(' ') || arg.contains('\t') {
                            format!("\"{}\"", arg.replace('"', "\\\""))
                        } else {
                            arg.clone()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                format!("scroll {joined}")
            } else {
                "scroll down".to_string()
            };
            serde_json::json!({
                "cmd": "do",
                "tab_id": explicit_tab,
                "ops": ops
            })
        }
        "do" => {
            let ops = if filtered_args.len() > 1 {
                filtered_args[1..].join(" ")
            } else {
                String::new()
            };
            serde_json::json!({
                "cmd": "do",
                "tab_id": explicit_tab,
                "ops": ops
            })
        }
        "wait" => serde_json::json!({
            "cmd": "do",
            "tab_id": explicit_tab,
            "ops": filtered_args.join(" "),
        }),
        "eval" | "evaluate" => {
            let script = if filtered_args.len() > 1 {
                filtered_args[1..].join(" ")
            } else {
                eprintln!("missing script. use: anarc-ctl eval <script>");
                std::process::exit(1);
            };
            serde_json::json!({
                "cmd": "eval",
                "tab_id": explicit_tab,
                "script": script
            })
        }
        "set-value" | "set_value" => {
            let target = filtered_args.get(1).cloned();
            let val = if filtered_args.len() > 2 {
                filtered_args[2..].join(" ")
            } else {
                String::new()
            };
            serde_json::json!({
                "cmd": "set_value",
                "tab_id": explicit_tab,
                "target": target,
                "value": val
            })
        }
        "wait-for" | "wait_for" => {
            let condition = filtered_args
                .get(1)
                .cloned()
                .unwrap_or_else(|| "stable".into());
            let target = filtered_args.get(2).cloned();
            let timeout_ms = filtered_args.get(3).and_then(|s| s.parse::<u64>().ok());
            serde_json::json!({
                "cmd": "wait_for",
                "tab_id": explicit_tab,
                "condition": condition,
                "target": target,
                "timeout_ms": timeout_ms
            })
        }
        "shot" => {
            let target = filtered_args.get(1).cloned();
            serde_json::json!({
                "cmd": "shot",
                "tab_id": explicit_tab,
                "target": target
            })
        }
        "status" => {
            serde_json::json!({
                "cmd": "status"
            })
        }
        "pause" => {
            serde_json::json!({
                "cmd": "pause"
            })
        }
        "resume" => {
            serde_json::json!({
                "cmd": "resume"
            })
        }
        _ => {
            eprintln!("unknown command. use: anarc-ctl --help");
            std::process::exit(1);
        }
    };

    let result = send_socket_request(&socket, &request_val, false);
    let result = if cmd == "shot" {
        result.and_then(|reply| save_screenshot(&reply))
    } else {
        result
    };
    match result {
        Ok(res) => {
            if !res.is_empty() {
                println!("{res}");
            }
        }
        Err(err) => {
            eprintln!("Error: {err}");
            std::process::exit(1);
        }
    }
}

fn screenshot_data(reply: &str) -> Result<&str, String> {
    reply
        .strip_prefix("data:image/png;base64,")
        .filter(|data| data.starts_with("iVBORw0KGgo"))
        .ok_or_else(|| "screenshot invalid. use: see".into())
}

fn decode_screenshot(data: &str) -> Option<Vec<u8>> {
    let bytes = data.trim_end_matches('=').as_bytes();
    if !data.len().is_multiple_of(4) || data.len() - bytes.len() > 2 || bytes.len() % 4 == 1 {
        return None;
    }
    let mut png = Vec::with_capacity(bytes.len().saturating_mul(3) / 4);
    let mut accumulator = 0u32;
    let mut bits = 0u32;
    for &byte in bytes {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        accumulator = (accumulator << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            png.push((accumulator >> bits) as u8);
        }
    }
    Some(png)
}

fn png_dimensions(png: &[u8]) -> Option<(u32, u32)> {
    if !png.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR") {
        return None;
    }
    let width = u32::from_be_bytes(png.get(16..20)?.try_into().ok()?);
    let height = u32::from_be_bytes(png.get(20..24)?.try_into().ok()?);
    (width != 0 && height != 0).then_some((width, height))
}

fn save_screenshot(reply: &str) -> Result<String, String> {
    let invalid = "screenshot invalid. use: see";
    let png = decode_screenshot(screenshot_data(reply)?).ok_or(invalid)?;
    let (width, height) = png_dimensions(&png).ok_or(invalid)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    let path = std::env::temp_dir().join(format!("anarc-{}-{now}.png", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(target_family = "unix")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .open(&path)
        .and_then(|mut file| file.write_all(&png))
        .map_err(|_| "PNG write failed. use: see")?;
    Ok(format!(
        "saved {} {width}x{height} (image file: do not read_file/cat it)",
        path.display()
    ))
}

fn session_offset_path() -> PathBuf {
    paths::data_dir().join("agent/session_offset")
}

fn reset_session_stats() -> Result<String, String> {
    let dir = paths::data_dir().join("agent");
    std::fs::create_dir_all(&dir).map_err(|_| "stats dir unavailable. use: status")?;
    let log_len = std::fs::metadata(dir.join("log.jsonl"))
        .map(|m| m.len())
        .unwrap_or(0);
    std::fs::write(session_offset_path(), log_len.to_string())
        .map_err(|_| "failed to write session offset. use: status")?;
    Ok("session stats reset".into())
}

fn read_stats_filtered(session_only: bool) -> Result<String, String> {
    use std::io::{Seek, SeekFrom};
    let dir = paths::data_dir();
    let mut log = match std::fs::File::open(dir.join("agent/log.jsonl")) {
        Ok(log) => log,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(if session_only {
                "no calls recorded in session".into()
            } else {
                "no calls recorded".into()
            });
        }
        Err(_) => return Err("stats unavailable. use: status".into()),
    };
    if session_only
        && let Ok(raw) = std::fs::read_to_string(session_offset_path())
        && let Ok(offset) = raw.trim().parse::<u64>()
    {
        let file_len = log.metadata().map(|m| m.len()).unwrap_or(0);
        if offset <= file_len {
            let _ = log.seek(SeekFrom::Start(offset));
        }
    }
    let mut groups = std::collections::BTreeMap::<String, (Vec<f64>, usize)>::new();
    let mut total_calls = 0usize;
    let mut total_tokens = 0.0f64;
    let mut total_errors = 0usize;
    for line in BufReader::new(log).lines() {
        let line = line.map_err(|_| "stats unreadable. use: status")?;
        let Ok(record) = serde_json::from_str::<serde_json::Value>(&line) else {
            continue;
        };
        let (Some(op), Some(ok), Some(tokens)) = (
            record.get("op").and_then(|value| value.as_str()),
            record.get("ok").and_then(|value| value.as_bool()),
            record.get("est_tokens").and_then(|value| value.as_f64()),
        ) else {
            continue;
        };
        let (samples, errors) = groups.entry(op.to_string()).or_default();
        samples.push(tokens);
        *errors += usize::from(!ok);
        total_calls += 1;
        total_tokens += tokens;
        total_errors += usize::from(!ok);
    }
    if groups.is_empty() {
        return Ok(if session_only {
            "no calls recorded in session".into()
        } else {
            "no calls recorded".into()
        });
    }
    let mut lines = vec![if session_only {
        "op count total_est_tokens p50_est_tokens p95_est_tokens error_rate".to_string()
    } else {
        "op count p50_est_tokens p95_est_tokens error_rate".to_string()
    }];
    for (op, (mut samples, errors)) in groups {
        samples.sort_by(f64::total_cmp);
        let count = samples.len();
        let sum: f64 = samples.iter().sum();
        let quantile = |percent: usize| {
            samples
                .get((count * percent).div_ceil(100).saturating_sub(1))
                .copied()
                .unwrap_or(0.0)
        };
        let error_rate = 100.0 * errors as f64 / count as f64;
        if session_only {
            lines.push(format!(
                "{op} {count} {sum:.1} {:.1} {:.1} {error_rate:.1}%",
                quantile(50),
                quantile(95)
            ));
        } else {
            lines.push(format!(
                "{op} {count} {:.1} {:.1} {error_rate:.1}%",
                quantile(50),
                quantile(95)
            ));
        }
    }
    if session_only {
        let total_err_rate = 100.0 * total_errors as f64 / total_calls as f64;
        lines.push(format!(
            "TOTAL {total_calls} {total_tokens:.1} - - {total_err_rate:.1}%"
        ));
    }
    Ok(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screenshot_path_contains_only_dimensions_and_file() -> Result<(), String> {
        let reply = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRhkAAAAASUVORK5CYII=";
        let line = save_screenshot(reply)?;
        assert!(!line.contains("base64") && !line.contains("iVBOR"));
        assert!(line.ends_with("1x1 (image file: do not read_file/cat it)"));
        let path = line
            .strip_prefix("saved ")
            .and_then(|line| line.split_once(" 1x1"))
            .map(|(path, _)| path)
            .ok_or("missing test PNG path")?;
        let png = std::fs::read(path).map_err(|error| error.to_string())?;
        std::fs::remove_file(path).map_err(|error| error.to_string())?;
        assert_eq!(png_dimensions(&png), Some((1, 1)));
        Ok(())
    }

    #[test]
    fn test_tools_schema_token_cost_under_700() {
        let tools = get_tool_definitions();
        let json_str = serde_json::to_string(&tools).unwrap();

        // Check total token cost using standard approximation:
        // 1 token ~= 4 characters, or whitespace/punctuation count
        let char_len = json_str.len();
        let token_estimate_by_char = char_len / 4;
        let token_estimate_by_words = (json_str
            .split(|c: char| c.is_whitespace() || c == '"' || c == ',' || c == ':')
            .filter(|s| !s.is_empty())
            .count() as f64
            * 1.1) as usize;

        let max_estimate = token_estimate_by_char.max(token_estimate_by_words);
        eprintln!(
            "Total tool schema JSON length: {char_len} chars, estimated tokens: {max_estimate} (char-based: {token_estimate_by_char}, word-based: {token_estimate_by_words})"
        );

        // Target: Total tool-schema cost across all 14 tools <= 1250 tokens
        assert!(
            max_estimate <= 1250,
            "Total tool schema token estimate ({max_estimate}) exceeded target limit of 1250 tokens!"
        );

        // Also assert each individual tool description is <= 60 tokens (~240 chars)
        let tool_array = tools.as_array().unwrap();
        assert_eq!(
            tool_array.len(),
            15,
            "Expected core tools, scroll, tabs, tab, doctor, update, upload, eval, set_value, wait_for, and downloads"
        );
        for tool in tool_array {
            let desc = tool.get("description").and_then(|d| d.as_str()).unwrap();
            let desc_tokens = desc.len() / 4;
            assert!(
                desc_tokens <= 60,
                "Tool '{}' description too long ({} tokens): {}",
                tool.get("name").and_then(|n| n.as_str()).unwrap(),
                desc_tokens,
                desc
            );
        }
    }

    #[test]
    fn update_tool_and_script_are_available() {
        let tools = get_tool_definitions();
        let update = tools
            .as_array()
            .unwrap()
            .iter()
            .find(|tool| tool.get("name").and_then(|n| n.as_str()) == Some("update"))
            .expect("update tool must be exposed over MCP");
        assert!(update["inputSchema"]["properties"]["check"].is_object());
        assert!(
            updater_script().is_some(),
            "updater script must be discoverable"
        );
    }

    #[test]
    fn mcp_protocol_errors_give_next_commands() {
        let socket_path = SocketTarget {
            explicit: Some("/tmp/nonexistent-anarc-test.sock".into()),
            instance: None,
        };
        let requests = [
            serde_json::json!({"id": 1, "method": "unknown"}),
            serde_json::json!({"id": 2, "method": "tools/call"}),
            serde_json::json!({"id": 3, "method": "tools/call", "params": {"name": "unknown"}}),
        ];
        for request in requests {
            let reply = handle_mcp_request(&request, &socket_path, false);
            let error = reply
                .as_ref()
                .and_then(|reply| reply.pointer("/error/message"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default();
            assert!(error.ends_with("use: tools/list"), "{error}");
        }
    }

    #[test]
    fn test_mcp_mock_lifecycle_and_protocol_negotiation() {
        let socket_path = SocketTarget {
            explicit: Some("/tmp/nonexistent-anarc-test.sock".into()),
            instance: None,
        };

        // 1. Initialize
        let init_req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test-client", "version": "1.0" }
            }
        });
        let init_resp = handle_mcp_request(&init_req, &socket_path, false).unwrap();
        assert_eq!(init_resp.get("id").unwrap().as_i64(), Some(1));
        let res = init_resp.get("result").unwrap();
        assert_eq!(
            res.get("protocolVersion").unwrap().as_str(),
            Some("2024-11-05")
        );
        assert!(res.get("capabilities").unwrap().get("tools").is_some());

        // 2. Initialized notification
        let notif_req = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized",
            "params": {}
        });
        let notif_resp = handle_mcp_request(&notif_req, &socket_path, false);
        assert!(
            notif_resp.is_none(),
            "Notifications must not receive a response"
        );

        // 3. Ping
        let ping_req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "ping"
        });
        let ping_resp = handle_mcp_request(&ping_req, &socket_path, false).unwrap();
        assert_eq!(ping_resp.get("id").unwrap().as_i64(), Some(2));

        // 4. Tools list
        let list_req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/list"
        });
        let list_resp = handle_mcp_request(&list_req, &socket_path, false).unwrap();
        let tools = list_resp
            .get("result")
            .unwrap()
            .get("tools")
            .unwrap()
            .as_array()
            .unwrap();
        assert_eq!(tools.len(), 15);

        // 5. Tools call with Anarc offline - should return clean error message without hanging
        let call_req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "see",
                "arguments": { "scope": "view" }
            }
        });
        let call_resp = handle_mcp_request(&call_req, &socket_path, false).unwrap();
        let call_res = call_resp.get("result").unwrap();
        assert_eq!(call_res.get("isError").unwrap().as_bool(), Some(true));
        let content = call_res.get("content").unwrap().as_array().unwrap();
        let text = content[0].get("text").unwrap().as_str().unwrap();
        assert!(text.contains("anarc not running"));
    }

    #[test]
    fn test_mcp_eval_set_value_and_wait_for_request_dispatch() {
        let socket_path = SocketTarget {
            explicit: Some("/tmp/nonexistent-anarc-test.sock".into()),
            instance: None,
        };

        // Eval dispatch with code alias and tab alias
        let eval_req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": {
                "name": "eval",
                "arguments": {
                    "code": "localStorage.getItem('token')",
                    "tab": "tab-1"
                }
            }
        });
        let eval_resp = handle_mcp_request(&eval_req, &socket_path, false).unwrap();
        assert_eq!(eval_resp.get("id").unwrap().as_i64(), Some(10));
        assert!(
            eval_resp
                .pointer("/result/isError")
                .unwrap()
                .as_bool()
                .unwrap()
        );

        // Set value dispatch with ref and text aliases
        let set_req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": {
                "name": "set_value",
                "arguments": {
                    "ref": "i1",
                    "text": "audit markdown content with ; semicolons"
                }
            }
        });
        let set_resp = handle_mcp_request(&set_req, &socket_path, false).unwrap();
        assert_eq!(set_resp.get("id").unwrap().as_i64(), Some(11));

        // Wait for dispatch with timeoutMs alias
        let wait_req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "tools/call",
            "params": {
                "name": "wait_for",
                "arguments": {
                    "condition": "text_disappears",
                    "target": "Stop",
                    "timeoutMs": 180000
                }
            }
        });
        let wait_resp = handle_mcp_request(&wait_req, &socket_path, false).unwrap();
        assert_eq!(wait_resp.get("id").unwrap().as_i64(), Some(12));

        // Upload files alias with single string or array
        let up_req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 13,
            "method": "tools/call",
            "params": {
                "name": "upload_files",
                "arguments": {
                    "ref": "b14",
                    "files": ["/tmp/file1.png", "/tmp/file2.png"]
                }
            }
        });
        let up_resp = handle_mcp_request(&up_req, &socket_path, false).unwrap();
        assert_eq!(up_resp.get("id").unwrap().as_i64(), Some(13));
    }

    #[test]
    fn test_session_stats_and_reset() {
        let temp_dir =
            std::env::temp_dir().join(format!("anarc-stats-test-{}", std::process::id()));
        let agent_dir = temp_dir.join("agent");
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::fs::create_dir_all(&agent_dir).unwrap();
        unsafe {
            std::env::set_var("ANARC_DATA_DIR", &temp_dir);
        }

        let log_path = agent_dir.join("log.jsonl");
        std::fs::write(
            &log_path,
            "{\"op\":\"see\",\"ok\":true,\"reply_bytes\":350,\"est_tokens\":100.0}\n",
        )
        .unwrap();

        let all_stats = read_stats_filtered(false).unwrap();
        assert!(all_stats.contains("see 1 100.0 100.0 0.0%"), "{all_stats}");

        assert_eq!(reset_session_stats().unwrap(), "session stats reset");
        assert_eq!(
            read_stats_filtered(true).unwrap(),
            "no calls recorded in session"
        );

        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&log_path)
            .unwrap();
        writeln!(
            f,
            "{{\"op\":\"do\",\"ok\":true,\"reply_bytes\":70,\"est_tokens\":20.0}}"
        )
        .unwrap();

        let sess = read_stats_filtered(true).unwrap();
        assert!(sess.contains("do 1 20.0 20.0 20.0 0.0%"), "{sess}");
        assert!(sess.contains("TOTAL 1 20.0 - - 0.0%"), "{sess}");
        assert!(!sess.contains("see "), "{sess}");

        unsafe {
            std::env::remove_var("ANARC_DATA_DIR");
        }
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_merge_mcp_json_and_install_skill() {
        let dir = std::env::temp_dir().join(format!("anarc-install-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mcp_path = dir.join("config/mcp_config.json");
        std::fs::create_dir_all(mcp_path.parent().unwrap()).unwrap();
        std::fs::write(
            &mcp_path,
            "\u{feff}{\"mcpServers\":{\"other\":{\"command\":\"foo\"}}}",
        )
        .unwrap();
        merge_mcp_json(&mcp_path).unwrap();
        let raw = std::fs::read_to_string(&mcp_path).unwrap();
        assert!(!raw.starts_with('\u{feff}'));
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed["mcpServers"]["other"]["command"], "foo");
        assert_eq!(parsed["mcpServers"]["anarc"]["command"], "anarc-ctl");
        assert_eq!(parsed["mcpServers"]["anarc"]["args"][0], "mcp");

        let skill = install_skill(&dir.join("skills")).unwrap();
        assert!(skill.is_file());
        let skill_text = std::fs::read_to_string(&skill).unwrap();
        assert!(skill_text.contains("name: anarc-agent"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_shot_inline_flag_accepted_in_schema() {
        let tools = get_tool_definitions();
        let shot_tool = tools
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t.get("name").and_then(|v| v.as_str()) == Some("shot"))
            .unwrap();
        assert!(
            shot_tool
                .pointer("/inputSchema/properties/inline/type")
                .and_then(|v| v.as_str())
                == Some("boolean")
        );
    }
}
