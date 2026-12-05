use anarc_telemetry::schema::ErrorCode;

use super::telemetry::{note_dsl_call, note_error};
use crate::agent::observe::{
    build_read_call_script, build_read_ref_call_script, build_see_call_script, execute_find,
    format_see_output, format_see_output_paged,
};
use crate::agent::policy::{PRIVATE_TAB_DENIED, agent_tab_visible};
use crate::agent::protocol::{AgentRequest, AgentResponse};
use crate::agent::refs::RawIndex;

fn doctor_header(painted: bool, initialized: bool, browsers: usize) -> String {
    let yes_no = |value| if value { "yes" } else { "no" };
    format!(
        "server version: {}\ninstance/profile: {:?}\nwindow painted: {}\nCEF initialized: {}\nbrowser-map keys: {browsers}",
        env!("CARGO_PKG_VERSION"),
        crate::paths::cef_root_dir(),
        yes_no(painted),
        yes_no(initialized),
    )
}

pub(crate) fn handle_agent_request(
    app: &mut crate::app::Anarc,
    mut req: AgentRequest,
    resp_tx: async_channel::Sender<AgentResponse>,
) {
    let agent_state = app.engine.agent_state();
    let is_paused = agent_state.lock().map(|s| s.is_paused).unwrap_or(false);

    if is_paused
        && !matches!(
            req,
            AgentRequest::Resume | AgentRequest::Status | AgentRequest::Doctor | AgentRequest::Tabs
        )
    {
        let _ = resp_tx.try_send(AgentResponse::err("agent paused. use: resume"));
        return;
    }

    let parsed_ops = if let AgentRequest::Do { ops, .. } = &req {
        match super::super::act::parse_dsl(ops) {
            Ok(ops) => ops,
            Err(e) => {
                note_error(ErrorCode::Other);
                let _ = resp_tx.try_send(AgentResponse::err(e));
                return;
            }
        }
    } else {
        Vec::new()
    };
    for op in &parsed_ops {
        note_dsl_call(op);
    }
    let tab_only = !parsed_ops.is_empty()
        && parsed_ops.iter().all(|op| {
            matches!(
                op,
                super::super::act::ActionOp::Tab { .. }
                    | super::super::act::ActionOp::Space { .. }
                    | super::super::act::ActionOp::Split { .. }
            )
        });
    if !tab_only && let Some(tab_id) = req.target_tab_mut() {
        let raw_target = tab_id
            .clone()
            .unwrap_or_else(|| app.active_tab_id().to_string());
        let target = if let Ok(idx) = raw_target.parse::<usize>() {
            idx.checked_sub(1)
                .and_then(|i| app.active_space().tabs.get(i))
                .map(|t| t.id.clone())
                .unwrap_or(raw_target)
        } else if !app
            .spaces()
            .iter()
            .any(|s| s.tabs.iter().any(|t| t.id == raw_target))
        {
            let lower = raw_target.to_lowercase();
            let matches_tab = |t: &&crate::model::Tab| {
                t.url.contains(&raw_target) || t.title.to_lowercase().contains(&lower)
            };
            app.active_space()
                .tabs
                .iter()
                .find(matches_tab)
                .or_else(|| {
                    app.spaces()
                        .iter()
                        .flat_map(|s| s.tabs.iter())
                        .find(matches_tab)
                })
                .map(|t| t.id.clone())
                .unwrap_or(raw_target)
        } else {
            raw_target
        };
        if !app.engine.has_browser(&target) {
            app.engine.log_agent_browser_miss(&target);
        }
        let Some((space_id, url)) = app.spaces().iter().find_map(|space| {
            space
                .tabs
                .iter()
                .find(|tab| tab.id == target)
                .map(|tab| (space.id.clone(), tab.url.clone()))
        }) else {
            note_error(ErrorCode::NotFound);
            let _ = resp_tx.try_send(AgentResponse::err(no_such_tab(&compact_tabs(app))));
            return;
        };
        if app.is_tab_incognito(&target) {
            let _ = resp_tx.try_send(AgentResponse::err(PRIVATE_TAB_DENIED));
            return;
        }
        if !app.engine.has_browser(&target) {
            if !app.engine.is_initialized() {
                note_error(ErrorCode::Other);
                let _ =
                    resp_tx.try_send(AgentResponse::err("CEF unavailable. use: anarc-ctl doctor"));
                return;
            }
            if !app.engine.agent_browser_pending(&target) {
                let incognito = app.is_tab_incognito(&target);
                let url = if url.is_empty() || url == "lumen://welcome" {
                    "about:blank"
                } else {
                    &url
                };
                let profile_space_id = app.effective_profile_space_id(&space_id).to_owned();
                let (width, height) = app.last_content_size;
                let zoom = app.zoom_level_for_url(url);
                if let Err(error) = app.engine.ensure_browser(
                    &profile_space_id,
                    &target,
                    url,
                    width.max(1),
                    height.max(1),
                    0xFFFFFFFF,
                    zoom,
                    incognito,
                ) {
                    eprintln!("anarc-agent: wake {target:?} failed: {error}");
                    note_error(ErrorCode::Other);
                    let _ = resp_tx
                        .try_send(AgentResponse::err("tab wake failed. use: anarc-ctl doctor"));
                    return;
                }
            }
            // A still-loading tab is retried by the server; the timeout is
            // recorded there once the retry deadline is actually reached.
            let mut response = AgentResponse::err("tab still loading. use: anarc-ctl doctor");
            response.pending_tab = Some(target);
            let _ = resp_tx.try_send(response);
            return;
        }

        *tab_id = Some(target);
    }

    if let Some(target) = req.target_tab()
        && matches!(
            req,
            AgentRequest::Read { .. }
                | AgentRequest::See { .. }
                | AgentRequest::Find { .. }
                | AgentRequest::Scroll { .. }
                | AgentRequest::Eval { .. }
                | AgentRequest::SetValue { .. }
                | AgentRequest::WaitFor { .. }
        )
        && !agent_state
            .lock()
            .map(|s| s.registries.contains_key(target))
            .unwrap_or(false)
    {
        let ready_check = "(() => document.readyState)()";
        if let Ok(Ok(state_str)) = app.engine.evaluate(target, ready_check).recv_blocking()
            && state_str == "loading"
        {
            for _ in 0..15 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                if let Ok(Ok(s)) = app.engine.evaluate(target, ready_check).recv_blocking()
                    && s != "loading"
                {
                    break;
                }
            }
        }
    }

    match req {
        AgentRequest::Doctor => {
            let app = &*app;
            let tabs = app
                .spaces()
                .iter()
                .flat_map(|space| {
                    space
                        .tabs
                        .iter()
                        .filter(|tab| agent_tab_visible(tab))
                        .map(move |tab| format!("{:?} {}", tab.id, browser_state(app, &tab.id)))
                })
                .collect::<Vec<_>>()
                .join(", ");
            let header = doctor_header(
                true,
                app.engine.is_initialized(),
                app.engine.browser_key_count(),
            );
            let _ = resp_tx.try_send(AgentResponse::success(format!("{header}\ntabs: {tabs}")));
        }
        AgentRequest::Pause => {
            if let Ok(mut state) = agent_state.lock() {
                state.is_paused = true;
            }
            let _ = resp_tx.try_send(AgentResponse::success("Agent paused"));
        }
        AgentRequest::Resume => {
            if let Ok(mut state) = agent_state.lock() {
                state.is_paused = false;
            }
            let _ = resp_tx.try_send(AgentResponse::success("Agent resumed"));
        }
        AgentRequest::Status => {
            let space_name = agent_state
                .lock()
                .ok()
                .and_then(|s| s.attached_space.clone())
                .unwrap_or_else(|| app.active_space().name.clone());
            let paused_str = if is_paused { " (PAUSED)" } else { "" };
            let _ = resp_tx.try_send(AgentResponse::success(format!(
                "anarc-agent active{paused_str} · Workspace: {space_name}"
            )));
        }
        AgentRequest::Tabs => {
            let active_space = app.active_space();
            let active_space_id = active_space.id.clone();
            let active_private = app.is_tab_incognito(app.active_tab_id());
            let mut lines = if active_private {
                vec!["Active: private tab (agent access blocked)".to_string()]
            } else {
                vec![format!(
                    "Active: {} (Workspace: {} ({}) [ACTIVE] · use \"tab new\" to open a tab here)",
                    app.active_tab_id(),
                    active_space.name,
                    active_space_id
                )]
            };
            for tab in active_space
                .tabs
                .iter()
                .filter(|tab| agent_tab_visible(tab))
            {
                let active_mark = if active_space.active.as_deref() == Some(&tab.id) {
                    "*"
                } else {
                    " "
                };
                let mut flags = Vec::new();
                if tab.is_pinned() {
                    flags.push("pinned");
                }
                let flag_str = if flags.is_empty() {
                    String::new()
                } else {
                    format!(" [{}]", flags.join(","))
                };
                lines.push(format!(
                    "  [{active_mark}] {}{} \"{}\" -> {} ({})",
                    tab.id,
                    flag_str,
                    tab.title,
                    tab.url,
                    browser_state(app, &tab.id)
                ));
            }
            let others: Vec<String> = app
                .spaces()
                .iter()
                .filter(|s| s.id != active_space_id && !s.is_agent_space())
                .map(|s| {
                    format!(
                        "{} ({}, {} tabs)",
                        s.name,
                        s.id,
                        s.tabs.iter().filter(|tab| agent_tab_visible(tab)).count()
                    )
                })
                .collect();
            if !others.is_empty() {
                lines.push(format!(
                    "Other workspaces (switch with do \"space <id|name>\"): {}",
                    others.join(", ")
                ));
            }
            if let Some(agent) = app.agent_space()
                && !agent.tabs.is_empty()
            {
                let visible_count = agent
                    .tabs
                    .iter()
                    .filter(|tab| agent_tab_visible(tab))
                    .count();
                lines.push(format!(
                    "Agent space ({}, {} background tabs):",
                    agent.id, visible_count
                ));
                for tab in agent.tabs.iter().filter(|tab| agent_tab_visible(tab)) {
                    let mut flags = vec!["agent".to_string()];
                    if let Some(tid) = &tab.task_id {
                        flags.push(format!("task={tid}"));
                    }
                    if tab.agent_failed {
                        flags.push("failed".to_string());
                    }
                    lines.push(format!(
                        "  [ ] {} [{}] \"{}\" -> {} ({})",
                        tab.id,
                        flags.join(","),
                        tab.title,
                        tab.url,
                        browser_state(app, &tab.id)
                    ));
                }
            }
            let _ = resp_tx.try_send(AgentResponse::success(lines.join("\n")));
        }
        AgentRequest::See {
            tab_id,
            scope,
            max_name_len,
        } => {
            let target_tab = tab_id.unwrap_or_default();

            let script = super::super::observe::build_see_call_script_with_len(
                scope.as_deref().unwrap_or("view"),
                max_name_len,
            );
            let is_plus = scope.as_deref() == Some("+");
            let eval_rx = app.engine.evaluate(&target_tab, &script);
            let state_arc = agent_state.clone();
            let tab_id_str = target_tab.clone();
            let tabs = compact_tabs(app);

            std::thread::Builder::new()
                .name("anarc-see-worker".into())
                .spawn(move || {
                    let started = std::time::Instant::now();
                    let raw_res = futures_lite::future::block_on(async { eval_rx.recv().await });
                    let raw_json = match raw_res {
                        Ok(Ok(s)) => s,
                        Ok(Err(_)) => {
                            note_error(ErrorCode::Other);
                            let _ =
                                resp_tx.try_send(AgentResponse::err("page unavailable. use: tabs"));
                            return;
                        }
                        Err(_) => {
                            note_error(ErrorCode::Timeout);
                            let _ = resp_tx
                                .try_send(AgentResponse::err("page disconnected. use: tabs"));
                            return;
                        }
                    };

                    let raw_index: RawIndex = match serde_json::from_str(&raw_json) {
                        Ok(idx) => idx,
                        Err(_) => {
                            note_error(ErrorCode::Other);
                            let _ = resp_tx
                                .try_send(AgentResponse::err("index unavailable. use: tabs"));
                            return;
                        }
                    };

                    let mut guard = match state_arc.lock() {
                        Ok(g) => g,
                        Err(_) => {
                            note_error(ErrorCode::Other);
                            let _ = resp_tx
                                .try_send(AgentResponse::err("state unavailable. use: status"));
                            return;
                        }
                    };

                    let registry = guard.registries.entry(tab_id_str).or_default();
                    let (header, elements, _, _) = registry.update_from_raw(raw_index);
                    let mut formatted = if is_plus {
                        let (text, next, exhausted) = format_see_output_paged(
                            &header,
                            &elements,
                            Some(&tabs),
                            registry.see_plus_offset,
                        );
                        // Page through the full index; wrap after the final page.
                        registry.see_plus_offset = if exhausted { 0 } else { next };
                        text
                    } else {
                        registry.see_plus_offset = 0;
                        format_see_output(&header, &elements, Some(&tabs))
                    };

                    if let Some(reason) = super::super::policy::check_human_handoff(
                        &header.title,
                        &header.display_url,
                        &formatted,
                    ) {
                        formatted = format!("!human {reason}\n{formatted}");
                    }
                    // Only lengths, an elapsed duration and a count cross into
                    // telemetry; neither the ref snapshot nor the DOM text is
                    // inspected or copied there.
                    super::super::telemetry::telemetry().counters.note_snapshot(
                        formatted.len() as u64,
                        raw_json.len() as u64,
                        started.elapsed().as_millis() as u64,
                        elements.len() as u64,
                    );
                    let _ = resp_tx.try_send(AgentResponse::success(formatted));
                })
                .ok();
        }
        AgentRequest::Read {
            tab_id,
            target,
            mode,
            max,
        } => {
            let target_tab = tab_id.unwrap_or_default();

            let m = if target.as_deref() == Some("last") {
                "last"
            } else {
                mode.as_deref().unwrap_or("text")
            };
            let max_chars = max.unwrap_or(4000);

            // A non-"last" target is a ref (or `css=` selector). Resolve it
            // against a freshly indexed DOM so reads follow the actual element
            // instead of falling through to article/feed extraction.
            let mut ref_spec: Option<(String, i32, i32)> = None;
            if let Some(raw) = target.as_deref().filter(|t| *t != "last") {
                if let Some(selector) = raw.strip_prefix("css=") {
                    ref_spec = Some((selector.to_string(), 0, 0));
                } else {
                    let see_script = build_see_call_script("all");
                    if let Ok(Ok(raw_json)) = app
                        .engine
                        .evaluate(&target_tab, &see_script)
                        .recv_blocking()
                        && let Ok(raw_index) = serde_json::from_str::<RawIndex>(&raw_json)
                        && let Ok(mut guard) = agent_state.lock()
                    {
                        guard
                            .registries
                            .entry(target_tab.clone())
                            .or_default()
                            .update_from_raw(raw_index);
                    }
                    if let Ok(guard) = agent_state.lock()
                        && let Some(registry) = guard.registries.get(&target_tab)
                        && let Some(el) = registry.resolve_ref_with_fallback(raw)
                    {
                        ref_spec = Some((el.dom_path().to_string(), el.center.0, el.center.1));
                    }
                }
            }

            let script = if let Some((path, x, y)) = ref_spec {
                build_read_ref_call_script(&path, m, max_chars, x, y)
            } else {
                build_read_call_script(m, max_chars)
            };
            let eval_rx = app.engine.evaluate(&target_tab, &script);

            std::thread::Builder::new()
                .name("anarc-read-worker".into())
                .spawn(move || {
                    let raw_res = futures_lite::future::block_on(async { eval_rx.recv().await });
                    let text = match raw_res {
                        Ok(Ok(s)) => s,
                        Ok(Err(_)) => {
                            note_error(ErrorCode::Other);
                            let _ = resp_tx.try_send(AgentResponse::err("read failed. use: see"));
                            return;
                        }
                        Err(_) => {
                            note_error(ErrorCode::Timeout);
                            let _ = resp_tx
                                .try_send(AgentResponse::err("page disconnected. use: tabs"));
                            return;
                        }
                    };
                    let _ = resp_tx.try_send(AgentResponse::success(text));
                })
                .ok();
        }
        AgentRequest::Find { tab_id, query } => {
            let target_tab = tab_id.unwrap_or_default();

            // Always re-index against the LIVE DOM on a background worker so we
            // never block the GPUI thread while searching.
            let script = build_see_call_script("view");
            let eval_rx = app.engine.evaluate(&target_tab, &script);
            let state_arc = agent_state.clone();
            std::thread::Builder::new()
                .name("anarc-find-worker".into())
                .spawn(move || {
                    if let Ok(Ok(raw_json)) =
                        futures_lite::future::block_on(async { eval_rx.recv().await })
                        && let Ok(raw_index) = serde_json::from_str::<RawIndex>(&raw_json)
                        && let Ok(mut guard) = state_arc.lock()
                    {
                        guard
                            .registries
                            .entry(target_tab.clone())
                            .or_default()
                            .update_from_raw(raw_index);
                    }

                    let guard = match state_arc.lock() {
                        Ok(g) => g,
                        Err(_) => {
                            note_error(ErrorCode::Other);
                            let _ = resp_tx
                                .try_send(AgentResponse::err("state unavailable. use: status"));
                            return;
                        }
                    };

                    if let Some(registry) = guard.registries.get(&target_tab) {
                        let results = execute_find(registry, &query);
                        let _ = resp_tx.try_send(AgentResponse::success(results));
                    } else {
                        note_error(ErrorCode::NotFound);
                        let _ = resp_tx.try_send(AgentResponse::err("index missing. use: see"));
                    }
                })
                .ok();
        }
        AgentRequest::Do {
            tab_id, delay_ms, ..
        } => {
            let target_tab = tab_id.unwrap_or_else(|| app.active_tab_id().to_string());
            super::super::act::execute_dsl(app, &target_tab, &parsed_ops, delay_ms, resp_tx);
        }
        AgentRequest::Scroll {
            tab_id,
            direction,
            amount,
            target,
        } => {
            let target_tab = tab_id.unwrap_or_else(|| app.active_tab_id().to_string());
            let dir = match direction
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(d) => d.to_ascii_lowercase(),
                None if target.as_deref().is_some_and(|s| !s.trim().is_empty()) => {
                    "into_view".to_string()
                }
                None => "down".to_string(),
            };
            let op = super::super::act::ActionOp::Scroll {
                direction: super::super::act::ScrollDirection::Custom {
                    target,
                    direction: dir,
                    amount,
                },
            };
            super::super::act::execute_dsl(app, &target_tab, &[op], None, resp_tx);
        }
        AgentRequest::Shot {
            tab_id,
            target: _,
            scale,
        } => {
            let target_tab = tab_id.unwrap_or_default();
            let mut params = serde_json::json!({"format": "png"});
            if let Some(s) = scale.filter(|&s| (0.1..1.0).contains(&s))
                && let Ok(Ok(dim_json)) = app
                    .engine
                    .evaluate(&target_tab, "[window.innerWidth, window.innerHeight]")
                    .recv_blocking()
                && let Ok([w, h]) = serde_json::from_str::<[f64; 2]>(&dim_json)
                && let Some(obj) = params.as_object_mut()
            {
                obj.insert(
                    "clip".to_owned(),
                    serde_json::json!({
                        "x": 0,
                        "y": 0,
                        "width": w.max(1.0),
                        "height": h.max(1.0),
                        "scale": s
                    }),
                );
            }

            let devtools_rx = app.engine.devtools(
                &target_tab,
                "Page.captureScreenshot",
                Some(&params.to_string()),
            );
            std::thread::Builder::new()
                .name("anarc-shot-worker".into())
                .spawn(move || {
                    let res = futures_lite::future::block_on(async { devtools_rx.recv().await });
                    match res {
                        Ok(Ok(raw_json)) => {
                            if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&raw_json)
                                && let Some(data) = parsed.get("data").and_then(|v| v.as_str())
                            {
                                let shot_str = format!("data:image/png;base64,{data}");
                                let _ = resp_tx.try_send(AgentResponse::success(shot_str));
                                return;
                            }
                            note_error(ErrorCode::Other);
                            let _ = resp_tx
                                .try_send(AgentResponse::err("screenshot invalid. use: see"));
                        }
                        Ok(Err(_)) => {
                            note_error(ErrorCode::Other);
                            let _ =
                                resp_tx.try_send(AgentResponse::err("screenshot failed. use: see"));
                        }
                        Err(_) => {
                            note_error(ErrorCode::Timeout);
                            let _ = resp_tx
                                .try_send(AgentResponse::err("page disconnected. use: tabs"));
                        }
                    }
                })
                .ok();
        }
        AgentRequest::Eval { tab_id, script } => {
            let target_tab = tab_id.unwrap_or_else(|| app.active_tab_id().to_string());
            let eval_rx = app.engine.evaluate(&target_tab, &script);
            std::thread::Builder::new()
                .name("anarc-eval-worker".into())
                .spawn(move || {
                    let raw_res = futures_lite::future::block_on(async { eval_rx.recv().await });
                    match raw_res {
                        Ok(Ok(s)) => {
                            let _ = resp_tx.try_send(AgentResponse::success(s));
                        }
                        Ok(Err(e)) => {
                            note_error(ErrorCode::Other);
                            let _ =
                                resp_tx.try_send(AgentResponse::err(format!("eval failed: {e}")));
                        }
                        Err(_) => {
                            note_error(ErrorCode::Timeout);
                            let _ = resp_tx
                                .try_send(AgentResponse::err("page disconnected. use: tabs"));
                        }
                    }
                })
                .ok();
        }
        AgentRequest::SetValue {
            tab_id,
            target,
            value,
            mode,
            no_wait,
            wait_ms,
        } => {
            let target_tab = tab_id.unwrap_or_else(|| app.active_tab_id().to_string());
            match super::super::act::set_element_value(
                app,
                &target_tab,
                target.as_deref(),
                &value,
                mode.as_deref(),
                no_wait.unwrap_or(false),
                wait_ms,
            ) {
                Ok(msg) => {
                    let _ = resp_tx.try_send(AgentResponse::success(msg));
                }
                Err(err) => {
                    note_error(ErrorCode::Other);
                    let _ = resp_tx.try_send(AgentResponse::err(err));
                }
            }
        }
        AgentRequest::WaitFor {
            tab_id,
            condition,
            target,
            timeout_ms,
        } => {
            if condition == "download_complete" {
                let ms = timeout_ms.unwrap_or(30000);
                let query = target.filter(|s| !s.trim().is_empty());
                let poller = app.engine.downloads_poller();
                let initial_ids: std::collections::HashSet<u32> = poller()
                    .iter()
                    .filter(|r| r.complete || r.canceled)
                    .map(|r| r.id)
                    .collect();
                std::thread::Builder::new()
                    .name("anarc-download-wait".into())
                    .spawn(move || {
                        let start = std::time::Instant::now();
                        let deadline = start + std::time::Duration::from_millis(ms);
                        loop {
                            let records = poller();
                            let matched = records.iter().rev().find(|r| {
                                download_matches_query(r, query.as_deref())
                                    && (r.complete || r.canceled)
                                    && (!initial_ids.contains(&r.id) || query.is_some())
                            });
                            if let Some(rec) = matched {
                                if rec.canceled {
                                    note_error(ErrorCode::Other);
                                    let _ = resp_tx.try_send(AgentResponse::err(format!(
                                        "download canceled: {} ({})",
                                        rec.path.display(),
                                        rec.url
                                    )));
                                    return;
                                }
                                let elapsed = start.elapsed().as_millis();
                                let disk = std::fs::metadata(&rec.path)
                                    .map(|m| format!("verified {}B", m.len()))
                                    .unwrap_or_else(|_| "missing".into());
                                let _ = resp_tx.try_send(AgentResponse::success(format!(
                                    "ok wait_for download_complete ({elapsed}ms) · {} ({disk})",
                                    rec.path.display()
                                )));
                                return;
                            }
                            if std::time::Instant::now() >= deadline {
                                note_error(ErrorCode::Timeout);
                                let _ = resp_tx.try_send(AgentResponse::err(
                                    "timed out waiting for download_complete. use: downloads",
                                ));
                                return;
                            }
                            std::thread::sleep(std::time::Duration::from_millis(100));
                        }
                    })
                    .ok();
                return;
            }
            let target_tab = tab_id.unwrap_or_else(|| app.active_tab_id().to_string());
            let ms = timeout_ms.unwrap_or(30000);
            let target_str = target.unwrap_or_default();
            let eval_handle = app.engine.tab_eval_handle(&target_tab);
            let initial_script = super::super::observe::wrap_with_indexer(&format!(
                "window.__anarc_wait_for({}, {}, {});",
                serde_json::json!(condition),
                serde_json::json!(target_str),
                ms
            ));
            let eval_rx = app.engine.evaluate(&target_tab, &initial_script);
            std::thread::Builder::new()
                .name("anarc-wait-worker".into())
                .spawn(move || {
                    let started = std::time::Instant::now();
                    let deadline = started + std::time::Duration::from_millis(ms);
                    let mut rx = eval_rx;
                    let raw_res = loop {
                        let res = futures_lite::future::block_on(async { rx.recv().await });
                        let is_nav_abort = matches!(
                            &res,
                            Ok(Err(e))
                                if e.contains("navigated")
                                    || e.contains("Execution context")
                                    || e.contains("Cannot find context")
                        );
                        if is_nav_abort
                            && let Some(ref handle) = eval_handle
                            && std::time::Instant::now() < deadline
                        {
                            std::thread::sleep(std::time::Duration::from_millis(150));
                            let remaining_ms = deadline
                                .saturating_duration_since(std::time::Instant::now())
                                .as_millis()
                                .max(100) as u64;
                            let retry_script = super::super::observe::wrap_with_indexer(&format!(
                                "window.__anarc_wait_for({}, {}, {});",
                                serde_json::json!(condition),
                                serde_json::json!(target_str),
                                remaining_ms
                            ));
                            rx = handle.evaluate(&retry_script);
                            continue;
                        }
                        break res;
                    };
                    match raw_res {
                        Ok(Ok(s)) => {
                            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&s) {
                                if val.get("ok").and_then(|v| v.as_bool()) == Some(true) {
                                    let elapsed = val
                                        .get("elapsed_ms")
                                        .and_then(|v| v.as_u64())
                                        .unwrap_or(0);
                                    let url = val.get("url").and_then(|v| v.as_str()).unwrap_or("");
                                    let title = val.get("title").and_then(|v| v.as_str()).unwrap_or("");
                                    let msg = if url.is_empty() {
                                        format!("ok wait_for {condition} ({elapsed}ms)")
                                    } else {
                                        format!("ok wait_for {condition} ({elapsed}ms) · {url} \"{title}\"")
                                    };
                                    let _ = resp_tx.try_send(AgentResponse::success(msg));
                                    return;
                                } else if let Some(err) =
                                    val.get("error").and_then(|v| v.as_str())
                                {
                                    note_error(ErrorCode::Timeout);
                                    let _ = resp_tx.try_send(AgentResponse::err(err.to_string()));
                                    return;
                                }
                            }
                            let _ = resp_tx.try_send(AgentResponse::success(s));
                        }
                        Ok(Err(e)) => {
                            note_error(ErrorCode::Timeout);
                            let _ =
                                resp_tx.try_send(AgentResponse::err(format!("wait_for failed: {e}")));
                        }
                        Err(_) => {
                            note_error(ErrorCode::Timeout);
                            let _ = resp_tx
                                .try_send(AgentResponse::err("page disconnected. use: tabs"));
                        }
                    }
                })
                .ok();
        }
        AgentRequest::Downloads {
            limit,
            wait_ms,
            query,
        } => {
            let max_items = limit.unwrap_or(10).clamp(1, 50);
            let wait = wait_ms.unwrap_or(0).min(300_000);
            if wait == 0 {
                let records = app.engine.downloads();
                let _ = resp_tx.try_send(AgentResponse::success(format_downloads_list(
                    &records,
                    max_items,
                    query.as_deref(),
                )));
                return;
            }
            let poller = app.engine.downloads_poller();
            std::thread::Builder::new()
                .name("anarc-downloads-wait".into())
                .spawn(move || {
                    let deadline =
                        std::time::Instant::now() + std::time::Duration::from_millis(wait);
                    loop {
                        let records = poller();
                        let has_active = records.iter().any(|r| {
                            download_matches_query(r, query.as_deref())
                                && !r.complete
                                && !r.canceled
                        });
                        let has_complete = records.iter().any(|r| {
                            download_matches_query(r, query.as_deref())
                                && (r.complete || r.canceled)
                        });
                        if (!has_active && has_complete) || std::time::Instant::now() >= deadline {
                            let _ = resp_tx.try_send(AgentResponse::success(
                                format_downloads_list(&records, max_items, query.as_deref()),
                            ));
                            return;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(100));
                    }
                })
                .ok();
        }
        AgentRequest::Attach { space_id } => {
            let chosen_space = space_id.clone().unwrap_or_else(|| "Agent".into());
            let is_personal = chosen_space != "Agent";
            if let Ok(mut state) = agent_state.lock() {
                state.attached_space = Some(chosen_space.clone());
            }
            let notice = if is_personal {
                format!(
                    "Attached to personal workspace '{chosen_space}'. Confirmation required for sensitive operations."
                )
            } else {
                format!("Attached to dedicated workspace '{chosen_space}'.")
            };
            let _ = resp_tx.try_send(AgentResponse::success(notice));
        }
        AgentRequest::Cleanup {
            task_id,
            keep_failed,
        } => {
            let (closed, kept) = app.cleanup_agent_space(task_id.as_deref(), keep_failed);
            let _ = resp_tx.try_send(AgentResponse::success(format!(
                "cleaned up {closed} agent tab(s), kept {kept}"
            )));
        }
        AgentRequest::MarkFailed { tab_id, failed } => {
            let flag = failed.unwrap_or(true);
            if app.mark_agent_tab_failed(&tab_id, flag) {
                let _ = resp_tx.try_send(AgentResponse::success(format!(
                    "marked {tab_id} agent_failed={flag}"
                )));
            } else {
                note_error(ErrorCode::NotFound);
                let _ = resp_tx.try_send(AgentResponse::err(no_such_tab(&compact_tabs(app))));
            }
        }
    }
}

fn download_matches_query(record: &crate::engine::DownloadRecord, query: Option<&str>) -> bool {
    let Some(q) = query.map(str::trim).filter(|q| !q.is_empty()) else {
        return true;
    };
    let q_lower = q.to_lowercase();
    record
        .path
        .to_string_lossy()
        .to_lowercase()
        .contains(&q_lower)
        || record.url.to_lowercase().contains(&q_lower)
}

fn format_downloads_list(
    records: &[crate::engine::DownloadRecord],
    limit: usize,
    query: Option<&str>,
) -> String {
    let lines: Vec<String> = records
        .iter()
        .rev()
        .filter(|r| download_matches_query(r, query))
        .take(limit)
        .map(|r| {
            let status = if r.canceled {
                "canceled".to_string()
            } else if r.complete {
                match std::fs::metadata(&r.path) {
                    Ok(meta) => format!("complete verified:{}B", meta.len()),
                    Err(_) => "complete missing".to_string(),
                }
            } else if r.total_bytes > 0 {
                format!("in_progress {}/{}B", r.received_bytes, r.total_bytes)
            } else {
                format!("in_progress {}B", r.received_bytes)
            };
            format!("#{} {} {} ({})", r.id, status, r.path.display(), r.url)
        })
        .collect();
    if lines.is_empty() {
        "no downloads".into()
    } else {
        lines.join("\n")
    }
}

fn browser_state(app: &crate::app::Anarc, id: &str) -> &'static str {
    if app.engine.has_browser(id) {
        "live"
    } else if app.engine.agent_browser_pending(id) {
        "loading"
    } else {
        "asleep"
    }
}

pub(crate) fn no_such_tab(tabs: &str) -> String {
    if tabs.is_empty() {
        return "no such tab. tabs: none. use: do \"tab new\"".into();
    }
    format!("no such tab. tabs: {tabs}. use: do \"tab 1\"")
}

pub(crate) fn compact_tabs(app: &crate::app::Anarc) -> String {
    let space = app.active_space();
    let active = space.active.as_deref();
    let active_index = space
        .tabs
        .iter()
        .position(|tab| Some(tab.id.as_str()) == active);
    space
        .tabs
        .iter()
        .enumerate()
        .filter(|(_, tab)| agent_tab_visible(tab))
        .filter(|(index, _)| {
            *index < 7
                || Some(*index) == active_index
                || (*index == 7 && active_index.is_none_or(|active| active < 8))
        })
        .map(|(index, tab)| {
            let star = if Some(tab.id.as_str()) == active {
                "*"
            } else {
                ""
            };
            let host = crate::shield::url_host(&tab.url).unwrap_or_else(|| {
                if tab.url.is_empty() || tab.url == "about:blank" {
                    "about:blank".into()
                } else {
                    "local".into()
                }
            });
            format!("{}{star} {host}", index + 1)
        })
        .collect::<Vec<_>>()
        .join(", ")
}
