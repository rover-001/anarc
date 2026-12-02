//! System clipboard bridge for Linux (Wayland & X11).

use std::process::Child;
use std::sync::{Mutex, OnceLock, mpsc};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardImage {
    pub mime: String,
    pub bytes: Vec<u8>,
}

enum ClipboardWriteJob {
    Text { text: String, primary: bool },
    Image { mime: String, bytes: Vec<u8> },
}

// ---------------------------------------------------------------------------
// Display env — captured once at startup before WAYLAND_DISPLAY is stripped
// ---------------------------------------------------------------------------

struct DisplayEnv {
    wayland_display: Option<std::ffi::OsString>,
    xdg_runtime_dir: Option<std::ffi::OsString>,
    display: Option<std::ffi::OsString>,
}

fn display_env() -> &'static DisplayEnv {
    static ENV: OnceLock<DisplayEnv> = OnceLock::new();
    ENV.get_or_init(|| DisplayEnv {
        wayland_display: std::env::var_os("WAYLAND_DISPLAY"),
        xdg_runtime_dir: std::env::var_os("XDG_RUNTIME_DIR"),
        display: std::env::var_os("DISPLAY"),
    })
}

/// Must be called before `WAYLAND_DISPLAY` is removed from the environment
/// (i.e. before the XWayland workaround in main.rs strips it for CEF).
pub fn init_display_env() -> Option<std::ffi::OsString> {
    display_env().wayland_display.clone()
}

// ---------------------------------------------------------------------------
// FIFO worker
// ---------------------------------------------------------------------------

fn clipboard_write_sender() -> &'static mpsc::Sender<ClipboardWriteJob> {
    static SENDER: OnceLock<mpsc::Sender<ClipboardWriteJob>> = OnceLock::new();
    SENDER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<ClipboardWriteJob>();
        let _ = std::thread::Builder::new()
            .name("anarc-clipboard-worker".into())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    match job {
                        ClipboardWriteJob::Text { text, primary } => {
                            run_write_text(&text, primary);
                        }
                        ClipboardWriteJob::Image { mime, bytes } => {
                            run_write_image(&mime, &bytes);
                        }
                    }
                }
            });
        tx
    })
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

pub fn write_system_clipboard(text: &str) {
    if text.is_empty() {
        return;
    }
    let tx = clipboard_write_sender();
    let _ = tx.send(ClipboardWriteJob::Text {
        text: text.to_owned(),
        primary: false,
    });
    let _ = tx.send(ClipboardWriteJob::Text {
        text: text.to_owned(),
        primary: true,
    });
}

pub fn write_primary_clipboard(text: &str) {
    if text.is_empty() {
        return;
    }
    let _ = clipboard_write_sender().send(ClipboardWriteJob::Text {
        text: text.to_owned(),
        primary: true,
    });
}

/// Writes raw image bytes (e.g. `image/png`) to the system clipboard via
/// Wayland (`wl-copy`) or X11 (`xclip`).
pub fn write_system_clipboard_image(mime: &str, bytes: &[u8]) {
    if bytes.is_empty() {
        return;
    }
    let _ = clipboard_write_sender().send(ClipboardWriteJob::Image {
        mime: mime.to_owned(),
        bytes: bytes.to_vec(),
    });
}

// ---------------------------------------------------------------------------
// wl-copy / xclip helpers
// ---------------------------------------------------------------------------

/// Separate slots for clipboard and primary — they're independent Wayland
/// selections, so killing one doesn't affect the other.
fn wayland_clipboard_child() -> &'static Mutex<Option<Child>> {
    static CHILD: OnceLock<Mutex<Option<Child>>> = OnceLock::new();
    CHILD.get_or_init(|| Mutex::new(None))
}

fn wayland_primary_child() -> &'static Mutex<Option<Child>> {
    static CHILD: OnceLock<Mutex<Option<Child>>> = OnceLock::new();
    CHILD.get_or_init(|| Mutex::new(None))
}

/// Spawns `wl-copy` with explicit `WAYLAND_DISPLAY` / `XDG_RUNTIME_DIR` env
/// vars (necessary because main.rs strips them from the process environment
/// for CEF's XWayland workaround).  Writes `payload`, drops stdin so wl-copy
/// sees EOF and enters clipboard-serving mode, then detaches — does NOT call
/// `.wait()` because wl-copy must stay alive to serve `wl_data_source.send`.
fn spawn_wayland_copy(args: &[&str], payload: &[u8], slot: &Mutex<Option<Child>>) -> bool {
    let env = display_env();
    let Some(ref wayland_display) = env.wayland_display else {
        return false;
    };
    let mut cmd = std::process::Command::new("wl-copy");
    cmd.args(args)
        .env("WAYLAND_DISPLAY", wayland_display)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if let Some(ref xdg) = env.xdg_runtime_dir {
        cmd.env("XDG_RUNTIME_DIR", xdg);
    }
    let Ok(mut child) = cmd.spawn() else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write;
        let _ = stdin.write_all(payload);
        // stdin drop closes the write end — wl-copy sees EOF
    }
    if let Ok(mut guard) = slot.lock() {
        if let Some(mut old) = guard.take() {
            let _ = old.kill();
            let _ = old.wait(); // reap to avoid zombie
        }
        *guard = Some(child);
    }
    true
}

/// Spawns `xclip`, writes `payload`, and waits for it to exit.
/// xclip manages X11 selection ownership itself and exits normally — `.wait()` is correct here.
fn spawn_xclip(args: &[&str], payload: &[u8]) -> bool {
    let Ok(mut child) = std::process::Command::new("xclip")
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write;
        let _ = stdin.write_all(payload);
    }
    let _ = child.wait();
    true
}

fn run_write_image(mime: &str, bytes: &[u8]) {
    let env = display_env();
    if env.wayland_display.is_some()
        && spawn_wayland_copy(&["--type", mime], bytes, wayland_clipboard_child())
    {
        return;
    }
    if env.display.is_some() {
        let _ = spawn_xclip(&["-selection", "clipboard", "-t", mime, "-i"], bytes);
    }
}

fn run_write_text(text: &str, primary: bool) {
    let env = display_env();
    if env.wayland_display.is_some() {
        let slot = if primary {
            wayland_primary_child()
        } else {
            wayland_clipboard_child()
        };
        let args: &[&str] = if primary { &["--primary"] } else { &[] };
        if spawn_wayland_copy(args, text.as_bytes(), slot) {
            return;
        }
    }
    if env.display.is_some() {
        let selection = if primary { "primary" } else { "clipboard" };
        let _ = spawn_xclip(&["-selection", selection], text.as_bytes());
    }
}

// ---------------------------------------------------------------------------
// Read helpers
// ---------------------------------------------------------------------------

pub fn read_system_clipboard() -> Option<String> {
    let env = display_env();
    if let Some(ref wayland_display) = env.wayland_display {
        let mut cmd = std::process::Command::new("wl-paste");
        cmd.arg("--no-newline")
            .env("WAYLAND_DISPLAY", wayland_display);
        if let Some(ref xdg) = env.xdg_runtime_dir {
            cmd.env("XDG_RUNTIME_DIR", xdg);
        }
        if let Ok(output) = cmd.output()
            && output.status.success()
            && !output.stdout.is_empty()
            && let Ok(text) = String::from_utf8(output.stdout)
        {
            return Some(text);
        }
    }

    if env.display.is_some()
        && let Ok(output) = std::process::Command::new("xclip")
            .args(["-selection", "clipboard", "-o"])
            .output()
        && output.status.success()
        && !output.stdout.is_empty()
        && let Ok(text) = String::from_utf8(output.stdout)
    {
        return Some(text);
    }

    None
}

fn pick_image_mime(types_list: &str) -> Option<String> {
    let preferred = [
        "image/png",
        "image/jpeg",
        "image/jpg",
        "image/webp",
        "image/gif",
        "image/bmp",
    ];
    let lines: Vec<&str> = types_list
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    for mime in preferred {
        if lines.iter().any(|line| line.eq_ignore_ascii_case(mime)) {
            return Some(mime.to_owned());
        }
    }
    lines
        .into_iter()
        .find(|line| {
            let lower = line.to_ascii_lowercase();
            lower.starts_with("image/") && !lower.contains("svg")
        })
        .map(str::to_owned)
}

/// Reads an image from the system clipboard (Wayland `wl-paste` or X11 `xclip`).
pub fn read_system_clipboard_image() -> Option<ClipboardImage> {
    let env = display_env();
    if let Some(ref wayland_display) = env.wayland_display {
        let mut types_cmd = std::process::Command::new("wl-paste");
        types_cmd
            .arg("--list-types")
            .env("WAYLAND_DISPLAY", wayland_display);
        if let Some(ref xdg) = env.xdg_runtime_dir {
            types_cmd.env("XDG_RUNTIME_DIR", xdg);
        }
        if let Ok(types) = types_cmd.output()
            && types.status.success()
            && let Some(mime) = pick_image_mime(&String::from_utf8_lossy(&types.stdout))
        {
            let mut data_cmd = std::process::Command::new("wl-paste");
            data_cmd
                .args(["--type", &mime])
                .env("WAYLAND_DISPLAY", wayland_display);
            if let Some(ref xdg) = env.xdg_runtime_dir {
                data_cmd.env("XDG_RUNTIME_DIR", xdg);
            }
            if let Ok(data) = data_cmd.output()
                && data.status.success()
                && !data.stdout.is_empty()
            {
                return Some(ClipboardImage {
                    mime,
                    bytes: data.stdout,
                });
            }
        }
    }

    if env.display.is_some()
        && let Ok(types) = std::process::Command::new("xclip")
            .args(["-selection", "clipboard", "-t", "TARGETS", "-o"])
            .output()
        && types.status.success()
        && let Some(mime) = pick_image_mime(&String::from_utf8_lossy(&types.stdout))
        && let Ok(data) = std::process::Command::new("xclip")
            .args(["-selection", "clipboard", "-t", &mime, "-o"])
            .output()
        && data.status.success()
        && !data.stdout.is_empty()
    {
        return Some(ClipboardImage {
            mime,
            bytes: data.stdout,
        });
    }

    None
}

// ---------------------------------------------------------------------------
// Base64 / URL decode utilities
// ---------------------------------------------------------------------------

pub fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = chunk.get(1).copied().unwrap_or(0) as usize;
        let b2 = chunk.get(2).copied().unwrap_or(0) as usize;
        out.push(TABLE[b0 >> 2] as char);
        out.push(TABLE[((b0 & 0x03) << 4) | (b1 >> 4)] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((b1 & 0x0f) << 2) | (b2 >> 6)] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[b2 & 0x3f] as char
        } else {
            '='
        });
    }
    out
}

pub fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let cleaned: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !cleaned.len().is_multiple_of(4) {
        return None;
    }
    if cleaned.is_empty() {
        return Some(Vec::new());
    }
    let mut out = Vec::with_capacity((cleaned.len() / 4) * 3);
    for (idx, chunk) in cleaned.as_chunks::<4>().0.iter().enumerate() {
        let is_last = idx + 1 == cleaned.len() / 4;
        let decode_char = |b: u8| -> Option<u8> {
            match b {
                b'A'..=b'Z' => Some(b - b'A'),
                b'a'..=b'z' => Some(b - b'a' + 26),
                b'0'..=b'9' => Some(b - b'0' + 52),
                b'+' => Some(62),
                b'/' => Some(63),
                _ => None,
            }
        };
        let a = decode_char(chunk[0])?;
        let b = decode_char(chunk[1])?;
        let pad_c = chunk[2] == b'=';
        let pad_d = chunk[3] == b'=';
        if (pad_c || pad_d) && !is_last {
            return None;
        }
        if pad_c && !pad_d {
            return None;
        }
        let c = if pad_c { 0 } else { decode_char(chunk[2])? };
        let d = if pad_d { 0 } else { decode_char(chunk[3])? };

        out.push((a << 2) | (b >> 4));
        if !pad_c {
            out.push((b << 4) | (c >> 2));
        }
        if !pad_d {
            out.push((c << 6) | d);
        }
    }
    Some(out)
}

pub fn url_decode(s: &str) -> String {
    let mut bytes = Vec::new();
    let mut chars = s.as_bytes().iter();
    while let Some(&b) = chars.next() {
        if b == b'%'
            && let (Some(&h1), Some(&h2)) = (chars.next(), chars.next())
        {
            let hex_slice = [h1, h2];
            if let Ok(hex_str) = std::str::from_utf8(&hex_slice)
                && let Ok(val) = u8::from_str_radix(hex_str, 16)
            {
                bytes.push(val);
                continue;
            }
        }
        bytes.push(b);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_url_decode() {
        assert_eq!(url_decode("Hello%20World%21"), "Hello World!");
        assert_eq!(url_decode("Line1%0ALine2"), "Line1\nLine2");
        assert_eq!(url_decode("a%2Bb%3Dc"), "a+b=c");
    }

    #[test]
    fn test_pick_image_mime_prefers_png_over_other_formats() {
        let targets = "TARGETS\ntext/html\nimage/bmp\nimage/jpeg\nimage/png\n";
        assert_eq!(pick_image_mime(targets).as_deref(), Some("image/png"));
        assert_eq!(pick_image_mime("text/plain\nUTF8_STRING"), None);
    }

    #[test]
    fn test_encode_base64_matches_standard_alphabet() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn test_decode_base64_roundtrip_and_invalid() {
        for sample in [
            b"".as_slice(),
            b"f",
            b"fo",
            b"foo",
            b"foobar",
            &[0, 255, 128, 1],
        ] {
            let enc = encode_base64(sample);
            assert_eq!(decode_base64(&enc).as_deref(), Some(sample));
        }
        assert_eq!(decode_base64("abc"), None);
        assert_eq!(decode_base64("Zg=a"), None);
        assert_eq!(decode_base64("Zg==Zg=="), None);
    }
}
