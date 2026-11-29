//! System clipboard bridge for Linux (Wayland & X11).

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardImage {
    pub mime: String,
    pub bytes: Vec<u8>,
}

pub fn write_system_clipboard(text: &str) {
    write_clipboard_internal(text, false);
    write_clipboard_internal(text, true);
}

pub fn write_primary_clipboard(text: &str) {
    write_clipboard_internal(text, true);
}

fn write_clipboard_internal(text: &str, primary: bool) {
    let owned = text.to_owned();
    let _ = std::thread::Builder::new()
        .name("anarc-clipboard-write".into())
        .spawn(move || {
            if std::env::var_os("WAYLAND_DISPLAY").is_some() {
                let mut cmd = std::process::Command::new("wl-copy");
                if primary {
                    cmd.arg("--primary");
                }
                if let Ok(mut child) = cmd.stdin(std::process::Stdio::piped()).spawn() {
                    if let Some(mut stdin) = child.stdin.take() {
                        use std::io::Write;
                        let _ = stdin.write_all(owned.as_bytes());
                    }
                    let _ = child.wait();
                    return;
                }
            }

            if std::env::var_os("DISPLAY").is_some() {
                let selection = if primary { "primary" } else { "clipboard" };
                if let Ok(mut child) = std::process::Command::new("xclip")
                    .args(["-selection", selection])
                    .stdin(std::process::Stdio::piped())
                    .spawn()
                {
                    if let Some(mut stdin) = child.stdin.take() {
                        use std::io::Write;
                        let _ = stdin.write_all(owned.as_bytes());
                    }
                    let _ = child.wait();
                }
            }
        });
}

pub fn read_system_clipboard() -> Option<String> {
    if std::env::var_os("WAYLAND_DISPLAY").is_some()
        && let Ok(output) = std::process::Command::new("wl-paste")
            .arg("--no-newline")
            .output()
        && output.status.success()
        && !output.stdout.is_empty()
        && let Ok(text) = String::from_utf8(output.stdout)
    {
        return Some(text);
    }

    if std::env::var_os("DISPLAY").is_some()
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
    if std::env::var_os("WAYLAND_DISPLAY").is_some()
        && let Ok(types) = std::process::Command::new("wl-paste")
            .arg("--list-types")
            .output()
        && types.status.success()
        && let Some(mime) = pick_image_mime(&String::from_utf8_lossy(&types.stdout))
        && let Ok(data) = std::process::Command::new("wl-paste")
            .args(["--type", &mime])
            .output()
        && data.status.success()
        && !data.stdout.is_empty()
    {
        return Some(ClipboardImage {
            mime,
            bytes: data.stdout,
        });
    }

    if std::env::var_os("DISPLAY").is_some()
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
}
