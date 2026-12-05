//! Browser-level DSL operations: navigation, tab, space, split, and wait.

use anarc_telemetry::schema::ErrorCode;

use super::super::dom::{evaluate_action, resolve_tab_target};
use super::super::note_error;
use super::super::types::{SplitAction, TabAction, WaitCondition};
use crate::agent::policy::{NavigationCheck, PolicyConfig, check_navigation_policy};

fn open_tab_with_url(app: &mut crate::app::Anarc, url: &str) -> String {
    app.add_tab();
    let id = app.active_tab_id().to_owned();
    let space_id = app.active_space().id.clone();
    let incognito = app
        .active_space()
        .tabs
        .iter()
        .find(|t| t.id == id)
        .is_some_and(|t| t.incognito);
    if !app.engine.has_browser(&id) && !app.engine.agent_browser_pending(&id) {
        let _ = app
            .engine
            .ensure_browser(&space_id, &id, url, 768, 512, 0, 0.0, incognito);
    }
    app.engine.navigate(&id, url);
    if let Some(tab) = app.active_space_mut().tabs.iter_mut().find(|t| t.id == id) {
        tab.url = url.to_owned();
    }
    app.save_state();
    id
}

pub(super) fn execute_go(
    app: &mut crate::app::Anarc,
    tab_id: &str,
    url: &str,
    policy_config: &PolicyConfig,
) -> Result<(), String> {
    let cur_url = app
        .spaces()
        .iter()
        .flat_map(|s| &s.tabs)
        .find(|t| t.id == tab_id)
        .map(|t| t.url.as_str())
        .unwrap_or("");
    match check_navigation_policy(cur_url, url, policy_config.navigation_mode) {
        NavigationCheck::Allowed => {}
        NavigationCheck::CrossSiteWarning(detail) => {
            eprintln!("[anarc-agent] Cross-site navigation warning: {detail}");
        }
        NavigationCheck::RequiresConfirmation => {
            return Err("needs_confirm: approve navigation in Anarc, then retry".into());
        }
    }
    app.engine.navigate(tab_id, url);
    crate::agent::playbook::record_action(&format!("go {url}"));
    Ok(())
}

pub(super) fn execute_tab_action(
    app: &mut crate::app::Anarc,
    action: &TabAction,
) -> Result<Option<String>, String> {
    match action {
        TabAction::New { url, bg, task_id } => {
            if *bg {
                let id = app.add_background_agent_tab(url.as_deref(), task_id.as_deref());
                return Ok(Some(id));
            }
            let id = if let Some(url) = url {
                open_tab_with_url(app, url)
            } else {
                app.add_tab();
                app.active_tab_id().to_owned()
            };
            return Ok(Some(id));
        }
        TabAction::Close { target } => {
            if let Some(target) = target {
                let id = resolve_tab_target(app, Some(target))?;
                app.close_tab_by_id(&id);
            } else {
                app.close_active_tab();
            }
        }
        TabAction::CloseGroup {
            task_id,
            keep_failed,
        } => {
            app.cleanup_agent_space(task_id.as_deref(), *keep_failed);
        }
        TabAction::Pin { target } => {
            let id = resolve_tab_target(app, target.as_deref())?;
            app.pin_tab(&id, true);
        }
        TabAction::Unpin { target } => {
            let id = resolve_tab_target(app, target.as_deref())?;
            app.pin_tab(&id, false);
        }
        TabAction::Favorite { target } => {
            let id = resolve_tab_target(app, target.as_deref())?;
            app.favorite_tab(&id, true);
        }
        TabAction::Unfavorite { target } => {
            let id = resolve_tab_target(app, target.as_deref())?;
            app.favorite_tab(&id, false);
        }
        TabAction::Select(target) => {
            let id = resolve_tab_target(app, Some(target))?;
            let space_id = app
                .spaces()
                .iter()
                .find(|s| s.tabs.iter().any(|t| t.id == id))
                .map(|s| s.id.clone())
                .unwrap_or_else(|| app.active_space().id.clone());
            let is_agent = app
                .spaces()
                .iter()
                .any(|s| s.id == space_id && s.is_agent_space());
            if !is_agent && space_id == app.active_space().id {
                app.activate_tab_in_active_space(&id);
            }
            let (url, incognito) = app
                .spaces()
                .iter()
                .flat_map(|s| s.tabs.iter())
                .find(|t| t.id == id)
                .map(|t| (t.url.clone(), t.incognito))
                .unwrap_or_default();
            if !app.engine.has_browser(&id) && !app.engine.agent_browser_pending(&id) {
                let wake_url = if url.is_empty() || url == "lumen://welcome" {
                    "about:blank"
                } else {
                    &url
                };
                let profile_space_id = app.effective_profile_space_id(&space_id).to_owned();
                let (width, height) = app.last_content_size;
                let zoom = app.zoom_level_for_url(wake_url);
                let _ = app.engine.ensure_browser(
                    &profile_space_id,
                    &id,
                    wake_url,
                    width.max(1),
                    height.max(1),
                    0xFFFFFFFF,
                    zoom,
                    incognito,
                );
            }
            // Wait for the execution context AND a hydrated DOM. A successful
            // eval alone can still report "loading", which caused `see` to
            // index about:blank on freshly woken tabs.
            for _ in 0..10 {
                if app.engine.has_browser(&id)
                    && let Ok(Ok(state)) = app
                        .engine
                        .evaluate(&id, "document.readyState")
                        .recv_blocking()
                    && state.trim_matches('"') != "loading"
                {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            return Ok(Some(id));
        }
    }
    Ok(None)
}

pub(super) fn execute_space_action(
    app: &mut crate::app::Anarc,
    target: &str,
) -> Result<(), String> {
    let t = target.trim();
    let space_id = if let Ok(idx) = t.parse::<usize>() {
        idx.checked_sub(1)
            .and_then(|i| app.spaces().iter().filter(|s| !s.is_agent_space()).nth(i))
            .map(|s| s.id.clone())
    } else {
        let lower = t.to_lowercase();
        app.spaces()
            .iter()
            .filter(|s| !s.is_agent_space())
            .find(|s| s.id == t || s.name.to_lowercase() == lower)
            .or_else(|| {
                app.spaces()
                    .iter()
                    .filter(|s| !s.is_agent_space())
                    .find(|s| s.name.to_lowercase().contains(&lower))
            })
            .map(|s| s.id.clone())
    }
    .ok_or_else(|| {
        note_error(ErrorCode::NotFound);
        format!("unknown space '{t}'. use: tabs")
    })?;
    if app
        .spaces()
        .iter()
        .find(|space| space.id == space_id)
        .is_some_and(|space| {
            space
                .active
                .as_deref()
                .is_some_and(|id| app.is_tab_incognito(id))
        })
    {
        return Err(crate::agent::policy::PRIVATE_TAB_DENIED.into());
    }
    app.activate_space(&space_id);
    Ok(())
}

pub(super) fn execute_split_action(
    app: &mut crate::app::Anarc,
    action: &SplitAction,
) -> Result<(), String> {
    match action {
        SplitAction::WithNext => {
            if app.active_space().tabs.iter().any(|tab| tab.incognito) {
                return Err(crate::agent::policy::PRIVATE_TAB_DENIED.into());
            }
            app.split_active_with_next();
        }
        SplitAction::Exit => {
            app.exit_split();
        }
        SplitAction::WithUrl(url) => {
            let first = app.active_tab_id().to_owned();
            let second = open_tab_with_url(app, url);
            if !first.is_empty() && first != second {
                let _ = app.split_tabs(&first, &second);
            }
        }
        SplitAction::Pair(a, b) => {
            let first = resolve_tab_target(app, Some(a))?;
            let second = if b.starts_with("http://") || b.starts_with("https://") {
                open_tab_with_url(app, b)
            } else {
                resolve_tab_target(app, Some(b))?
            };
            if !app.split_tabs(&first, &second) {
                return Err("split failed. use: tabs".into());
            }
        }
    }
    Ok(())
}

pub(super) fn execute_wait_action(
    app: &mut crate::app::Anarc,
    tab_id: &str,
    condition: &WaitCondition,
) -> Result<(), String> {
    match condition {
        WaitCondition::Stable(_) | WaitCondition::Stream { .. } => {}
        WaitCondition::Millis(ms) => {
            std::thread::sleep(std::time::Duration::from_millis((*ms).min(30000)))
        }
        WaitCondition::Idle => {
            let script = "(() => new Promise(r => { \
                if (document.readyState === 'complete' && (document.body?.innerText.length > 0 || document.querySelectorAll('*').length > 5)) return r('ok'); \
                let t = setTimeout(() => r('ok'), 2500); \
                window.addEventListener('load', () => { clearTimeout(t); setTimeout(() => r('ok'), 50); }, { once: true }); \
            }))()";
            let _ = evaluate_action(app, tab_id, script);
        }
        WaitCondition::Text(text) => {
            run_wait_for_js(app, tab_id, "text_appears", text, 8000)?;
        }
        WaitCondition::Condition {
            condition,
            target,
            timeout_ms,
        } => {
            run_wait_for_js(app, tab_id, condition, target, timeout_ms.unwrap_or(15000))?;
        }
    }
    Ok(())
}

fn run_wait_for_js(
    app: &mut crate::app::Anarc,
    tab_id: &str,
    condition: &str,
    target: &str,
    timeout_ms: u64,
) -> Result<(), String> {
    let wait_script = crate::agent::observe::wrap_with_indexer(&format!(
        "window.__anarc_wait_for({}, {}, {});",
        serde_json::json!(condition),
        serde_json::json!(target),
        timeout_ms.min(60000)
    ));
    let raw = evaluate_action(app, tab_id, &wait_script)?;
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
        && val.get("ok").and_then(|v| v.as_bool()) == Some(false)
    {
        let err = val
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("wait_for timed out");
        note_error(ErrorCode::Timeout);
        return Err(err.to_string());
    }
    Ok(())
}
