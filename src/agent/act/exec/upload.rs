//! File upload execution via CDP `DOM.setFileInputFiles` and dialog interception.

use std::sync::{Arc, Mutex};

use super::super::dom::{check_occlusion, click_at, evaluate_action, resolve_target_coords};
use crate::agent::plugin::AgentState;
use crate::agent::policy::PolicyConfig;

static PENDING_UPLOADS: Mutex<Option<Vec<String>>> = Mutex::new(None);

pub fn set_pending_upload_files(files: Vec<String>) {
    if let Ok(mut guard) = PENDING_UPLOADS.lock() {
        *guard = Some(files);
    }
}

pub fn take_pending_upload_files() -> Option<Vec<String>> {
    PENDING_UPLOADS.lock().ok()?.take()
}

fn has_pending_upload_files() -> bool {
    PENDING_UPLOADS
        .lock()
        .ok()
        .is_some_and(|guard| guard.is_some())
}

fn validate_upload_paths(file_paths: &[String]) -> Result<Vec<String>, String> {
    let mut valid_paths = Vec::new();
    for file_path in file_paths {
        let p = std::path::Path::new(file_path);
        if !p.exists() {
            return Err(format!("file missing: {file_path}. use: see"));
        }
        let canonical = p
            .canonicalize()
            .map_err(|_| "file path unavailable. use: see")?;
        let path_str = canonical.to_string_lossy().to_string();
        let path_lower = path_str.to_lowercase();
        if path_lower.contains("/.ssh")
            || path_lower.contains("\\.ssh")
            || path_lower.contains("/.gnupg")
            || path_lower.contains("\\.gnupg")
            || path_lower.starts_with("/etc")
            || path_lower.starts_with("c:\\windows\\system32")
        {
            return Err("upload blocked. use: see".into());
        }
        valid_paths.push(path_str);
    }
    if valid_paths.is_empty() {
        return Err("no valid files to upload. use: see".into());
    }
    Ok(valid_paths)
}

fn set_files_via_cdp_object(
    app: &mut crate::app::Anarc,
    tab_id: &str,
    coords: Option<(i32, i32)>,
    valid_paths: &[String],
) -> bool {
    let eval_expr = if let Some((cx, cy)) = coords {
        format!(
            r#"(() => {{
                const el = document.elementFromPoint({cx}, {cy});
                if (!el) return null;
                if (el.matches('input[type=file]')) return el;
                return el.querySelector('input[type=file]') || el.closest('label')?.querySelector('input[type=file]') || null;
            }})()"#
        )
    } else if valid_paths.len() > 1 {
        "(document.querySelector('input[type=file][multiple]') || document.querySelector('input[type=file]'))".to_string()
    } else {
        "document.querySelector('input[type=file]')".to_string()
    };
    let eval_params = serde_json::json!({
        "expression": eval_expr,
        "returnByValue": false
    });
    if let Ok(Ok(obj_res)) = app
        .engine
        .devtools(tab_id, "Runtime.evaluate", Some(&eval_params.to_string()))
        .recv_blocking()
        && let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&obj_res)
        && let Some(object_id) = parsed.pointer("/result/objectId").and_then(|v| v.as_str())
    {
        let set_files_params = serde_json::json!({
            "files": valid_paths,
            "objectId": object_id
        });
        return app
            .engine
            .devtools(
                tab_id,
                "DOM.setFileInputFiles",
                Some(&set_files_params.to_string()),
            )
            .recv_blocking()
            .is_ok_and(|res| res.is_ok());
    }
    false
}

fn set_files_in_flattened_dom(
    app: &mut crate::app::Anarc,
    tab_id: &str,
    valid_paths: &[String],
) -> bool {
    // Fallback for cross-origin iframes (e.g. Google Picker): pierce all
    // frames via CDP DOM.getFlattenedDocument and set files by backendNodeId.
    let flat_params = serde_json::json!({ "depth": -1, "pierce": true });
    let Ok(Ok(flat_res)) = app
        .engine
        .devtools(
            tab_id,
            "DOM.getFlattenedDocument",
            Some(&flat_params.to_string()),
        )
        .recv_blocking()
    else {
        return false;
    };
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&flat_res) else {
        return false;
    };
    let Some(nodes) = parsed.get("nodes").and_then(|v| v.as_array()) else {
        return false;
    };
    let prefer_multiple = valid_paths.len() > 1;
    let mut fallback_id: Option<i64> = None;
    let mut chosen_id: Option<i64> = None;
    for node in nodes {
        let is_input = node
            .get("nodeName")
            .and_then(|v| v.as_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("INPUT"));
        if !is_input {
            continue;
        }
        let Some(attrs) = node.get("attributes").and_then(|v| v.as_array()) else {
            continue;
        };
        let has_file_type = attrs.as_chunks::<2>().0.iter().any(|[key, val]| {
            key.as_str() == Some("type")
                && val.as_str().is_some_and(|v| v.eq_ignore_ascii_case("file"))
        });
        if !has_file_type {
            continue;
        }
        let Some(backend_node_id) = node.get("backendNodeId").and_then(|v| v.as_i64()) else {
            continue;
        };
        if fallback_id.is_none() {
            fallback_id = Some(backend_node_id);
        }
        let has_multiple = attrs
            .as_chunks::<2>()
            .0
            .iter()
            .any(|[key, _]| key.as_str().is_some_and(|k| k.eq_ignore_ascii_case("multiple")));
        if !prefer_multiple || has_multiple {
            chosen_id = Some(backend_node_id);
            break;
        }
    }
    if let Some(backend_node_id) = chosen_id.or(fallback_id) {
        let set_files_params = serde_json::json!({
            "files": valid_paths,
            "backendNodeId": backend_node_id
        });
        return app
            .engine
            .devtools(
                tab_id,
                "DOM.setFileInputFiles",
                Some(&set_files_params.to_string()),
            )
            .recv_blocking()
            .is_ok_and(|res| res.is_ok());
    }
    false
}

fn wait_for_upload_ui_settle(app: &crate::app::Anarc, tab_id: &str) {
    // Wait briefly for SPA frameworks (e.g. WhatsApp Web preview modal) to mount
    // after file selection so subsequent `see` / `find` / `click` calls see the new UI.
    let settle_script = r#"new Promise(resolve => {
        let timer = null;
        const finish = () => {
            observer.disconnect();
            resolve('ok');
        };
        const reset = () => {
            clearTimeout(timer);
            timer = setTimeout(finish, 180);
        };
        const observer = new MutationObserver(reset);
        if (document.body) {
            observer.observe(document.body, { childList: true, subtree: true, attributes: true });
        }
        reset();
        setTimeout(finish, 1400);
    })"#;
    let _ = evaluate_action(app, tab_id, settle_script);
}

pub(super) fn execute_upload(
    app: &mut crate::app::Anarc,
    tab_id: &str,
    ref_id: &str,
    file_paths: &[String],
    state_lock: &Arc<Mutex<AgentState>>,
    policy_config: &PolicyConfig,
) -> Result<(), String> {
    let valid_paths = validate_upload_paths(file_paths)?;
    set_pending_upload_files(valid_paths.clone());

    let coords = if ref_id.is_empty() {
        None
    } else {
        Some(resolve_target_coords(app, ref_id, tab_id, state_lock)?)
    };

    let cdp_eval_script = if let Some((cx, cy)) = coords {
        format!(
            r#"(() => {{
                const el = document.elementFromPoint({cx}, {cy});
                if (!el) return false;
                const input = el.matches('input[type=file]') ? el :
                    (el.querySelector('input[type=file]') || el.closest('label')?.querySelector('input[type=file]'));
                return Boolean(input);
            }})()"#
        )
    } else {
        r#"(() => Boolean(document.querySelector('input[type=file]')))()"#.to_string()
    };

    let has_direct_file_input = evaluate_action(app, tab_id, &cdp_eval_script)
        .map(|s| s == "true")
        .unwrap_or(false);

    if has_direct_file_input {
        let attached = set_files_via_cdp_object(app, tab_id, coords, &valid_paths);
        if !attached && coords.is_none() {
            let _ = set_files_in_flattened_dom(app, tab_id, &valid_paths);
        }
        let change_script = r#"(() => {
            const active = document.activeElement;
            if (active && active.type === 'file') {
                active.dispatchEvent(new Event('input', { bubbles: true }));
                active.dispatchEvent(new Event('change', { bubbles: true }));
            }
            const inputs = Array.from(document.querySelectorAll('input[type=file]'));
            for (const inp of inputs) {
                if (inp.files && inp.files.length > 0) {
                    inp.dispatchEvent(new Event('input', { bubbles: true }));
                    inp.dispatchEvent(new Event('change', { bubbles: true }));
                }
            }
        })()"#;
        let _ = evaluate_action(app, tab_id, change_script);
        wait_for_upload_ui_settle(app, tab_id);
        let _ = take_pending_upload_files();
        crate::agent::playbook::record_action(&format!("upload {ref_id}"));
        return Ok(());
    }

    if let Some((cx, cy)) = coords {
        // Non-<input> trigger (e.g. menu button "Document"): verify it is not occluded
        // so we don't click through onto an underlying element, then click to trigger
        // CEF's `on_file_dialog` interception with `PENDING_UPLOADS`.
        if let Err(err) = check_occlusion(app, tab_id, cx, cy, ref_id, state_lock) {
            let _ = take_pending_upload_files();
            return Err(err);
        }
        if let Err(err) = click_at(app, tab_id, cx, cy, policy_config) {
            let _ = take_pending_upload_files();
            return Err(err);
        }
        // Wait up to 1.5s for CEF `on_file_dialog` to consume `PENDING_UPLOADS`.
        for _ in 0..50 {
            if !has_pending_upload_files() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        // If `on_file_dialog` wasn't triggered (e.g. the click dynamically mounted a
        // hidden `<input type=file>`), try setting it directly in the DOM.
        if has_pending_upload_files() {
            let injected = set_files_via_cdp_object(app, tab_id, None, &valid_paths)
                || set_files_in_flattened_dom(app, tab_id, &valid_paths);
            if injected {
                let change_script = r#"(() => {
                    const inputs = Array.from(document.querySelectorAll('input[type=file]'));
                    for (const inp of inputs) {
                        if (inp.files && inp.files.length > 0) {
                            inp.dispatchEvent(new Event('input', { bubbles: true }));
                            inp.dispatchEvent(new Event('change', { bubbles: true }));
                        }
                    }
                })()"#;
                let _ = evaluate_action(app, tab_id, change_script);
            }
        }
        wait_for_upload_ui_settle(app, tab_id);
        let _ = take_pending_upload_files();
        crate::agent::playbook::record_action(&format!("upload {ref_id}"));
        return Ok(());
    }

    // No target ref and no direct `<input type=file>` in main frame: pierce iframes.
    let _ = set_files_in_flattened_dom(app, tab_id, &valid_paths);
    wait_for_upload_ui_settle(app, tab_id);
    let _ = take_pending_upload_files();
    crate::agent::playbook::record_action(&format!("upload {ref_id}"));
    Ok(())
}
