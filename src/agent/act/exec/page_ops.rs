//! Page-level input DSL operations: typing, key chords, drag, and paste.

use std::sync::{Arc, Mutex};

use super::super::dom::{
    check_action_policy, check_click_policy, check_occlusion, click_at, evaluate_action,
    focus_field, parse_chord_modifiers, press_key, ref_name, resolve_target_coords, submit,
    type_at,
};
use super::super::types::DragTarget;
use crate::agent::plugin::AgentState;
use crate::agent::policy::PolicyConfig;

pub(super) fn type_into_ref(
    app: &mut crate::app::Anarc,
    tab_id: &str,
    ref_id: &str,
    text: &str,
    replace: bool,
    state_lock: &Arc<Mutex<AgentState>>,
) -> Result<(), String> {
    let (x, y) = resolve_target_coords(app, ref_id, tab_id, state_lock)?;
    check_occlusion(app, tab_id, x, y, ref_id, state_lock)?;
    let name = ref_name(tab_id, ref_id, state_lock);
    let (x, y) = focus_field(app, tab_id, x, y, &name).unwrap_or((x, y));
    type_at(app, tab_id, x, y, text, replace, &name)
}

pub(super) fn execute_key_press(
    app: &mut crate::app::Anarc,
    tab_id: &str,
    chord: &str,
    policy_config: &PolicyConfig,
) -> Result<(), String> {
    let mut mods = gpui_kit::Modifiers::default();
    let key = parse_chord_modifiers(chord, &mut mods);
    if crate::engine::windows_key_code_for_key(key) == 0 {
        return Err("unknown key. use: do \"key Enter\"".into());
    }
    let is_enter = matches!(key.to_ascii_lowercase().as_str(), "enter" | "return");
    if is_enter && mods == gpui_kit::Modifiers::default() {
        let in_editor = evaluate_action(
            app,
            tab_id,
            r#"(() => { const a = document.activeElement; return !!(a && (a.isContentEditable || a.getAttribute && a.getAttribute('role') === 'textbox')); })()"#,
        )
        .unwrap_or_default()
            == "true";
        if in_editor {
            crate::agent::playbook::record_action(&format!("key {chord}"));
            // Rich-text editors often swallow a native Enter silently.
            // `submit` verifies page change and falls back to the Send
            // control; keep the historical `ok` result either way.
            let _ = submit(app, tab_id, policy_config);
            return Ok(());
        }
    }
    if is_enter || key.eq_ignore_ascii_case("space") {
        check_action_policy(app, tab_id, "document.activeElement", policy_config)?;
    }
    press_key(app, tab_id, key, &mods);
    crate::agent::playbook::record_action(&format!("key {chord}"));
    Ok(())
}

pub(super) fn execute_key_edge(
    app: &mut crate::app::Anarc,
    tab_id: &str,
    chord: &str,
    pressed: bool,
) -> Result<(), String> {
    let mut mods = gpui_kit::Modifiers::default();
    let key = parse_chord_modifiers(chord, &mut mods);
    if crate::engine::windows_key_code_for_key(key) == 0 {
        let verb = if pressed { "keydown" } else { "keyup" };
        return Err(format!("unknown key. use: do \"{verb} Shift\""));
    }
    app.engine.set_focus(tab_id, true);
    app.engine.input_key(tab_id, key, &mods, pressed);
    let verb = if pressed { "keydown" } else { "keyup" };
    crate::agent::playbook::record_action(&format!("{verb} {chord}"));
    Ok(())
}

pub(super) fn execute_drag(
    app: &mut crate::app::Anarc,
    tab_id: &str,
    from: &DragTarget,
    to: &DragTarget,
    state_lock: &Arc<Mutex<AgentState>>,
    policy_config: &PolicyConfig,
) -> Result<(), String> {
    let (x1, y1) = match from {
        DragTarget::Ref(r) => resolve_target_coords(app, r, tab_id, state_lock)?,
        DragTarget::Coords(x, y) => (*x, *y),
    };
    let (x2, y2) = match to {
        DragTarget::Ref(r) => resolve_target_coords(app, r, tab_id, state_lock)?,
        DragTarget::Coords(x, y) => (*x, *y),
    };
    check_click_policy(app, tab_id, x1, y1, policy_config)?;
    check_click_policy(app, tab_id, x2, y2, policy_config)?;
    let mods = gpui_kit::Modifiers::default();
    app.engine
        .send_mouse_click(tab_id, x1, y1, cef::MouseButtonType::LEFT, false, 1, &mods);
    // Intermediate drag steps with brief pacing for SPA pointermove/rAF handlers
    let steps = 5;
    for i in 1..=steps {
        let cur_x = x1.saturating_add(x2.saturating_sub(x1).saturating_mul(i) / steps);
        let cur_y = y1.saturating_add(y2.saturating_sub(y1).saturating_mul(i) / steps);
        app.engine.send_mouse_move(
            tab_id,
            cur_x,
            cur_y,
            false,
            &mods,
            Some(gpui_kit::MouseButton::Left),
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    app.engine
        .send_mouse_click(tab_id, x2, y2, cef::MouseButtonType::LEFT, true, 1, &mods);
    Ok(())
}

pub(super) fn execute_paste(
    app: &mut crate::app::Anarc,
    tab_id: &str,
    ref_id: Option<&str>,
    text: Option<&str>,
    state_lock: &Arc<Mutex<AgentState>>,
    policy_config: &PolicyConfig,
) -> Result<(), String> {
    if let Some(r) = ref_id {
        let (cx, cy) = resolve_target_coords(app, r, tab_id, state_lock)?;
        check_occlusion(app, tab_id, cx, cy, r, state_lock)?;
        click_at(app, tab_id, cx, cy, policy_config)?;
    }
    let paste_content = if let Some(t) = text {
        let unescaped = t.replace("\\t", "\t").replace("\\n", "\n");
        crate::engine::clipboard::write_system_clipboard(&unescaped);
        unescaped
    } else {
        crate::engine::clipboard::read_system_clipboard().unwrap_or_default()
    };
    app.engine.set_focus(tab_id, true);
    let script = format!(
        r#"(function() {{
            const text = {text_json};
            const active = document.activeElement;
            const isTableOrCanvasInput = text.includes('\t') || text.includes('\n')
                || (active && active.classList && (active.classList.contains('trix-offscreen') || active.classList.contains('cell-input')));
            let handled = false;
            if (isTableOrCanvasInput || !(active && (active.tagName === 'INPUT' || active.tagName === 'TEXTAREA'))) {{
                try {{
                    const event = new ClipboardEvent('paste', {{
                        clipboardData: new DataTransfer(),
                        bubbles: true,
                        cancelable: true
                    }});
                    event.clipboardData.setData('text/plain', text);
                    if (active) handled = !active.dispatchEvent(event);
                    else handled = !document.dispatchEvent(event);
                }} catch (_) {{}}
            }}
            if (!handled && active && (active.tagName === 'INPUT' || active.tagName === 'TEXTAREA')) {{
                const start = active.selectionStart ?? active.value.length;
                const end = active.selectionEnd ?? active.value.length;
                active.setRangeText(text, start, end, 'end');
                active.dispatchEvent(new Event('input', {{ bubbles: true }}));
                active.dispatchEvent(new Event('change', {{ bubbles: true }}));
                return 'ok';
            }}
            if (!handled) {{
                try {{
                    document.execCommand('insertText', false, text);
                    handled = true;
                }} catch (_) {{}}
            }}
            return handled ? 'ok' : 'fallback';
        }})()"#,
        text_json = serde_json::json!(paste_content)
    );
    let res = evaluate_action(app, tab_id, &script).unwrap_or_else(|_| "fallback".into());
    if res != "ok" {
        let control = gpui_kit::Modifiers {
            control: true,
            ..Default::default()
        };
        press_key(app, tab_id, "v", &control);
    }
    let op_str = match ref_id {
        Some(r) => format!("paste {r}"),
        None => "paste".into(),
    };
    crate::agent::playbook::record_action(&op_str);
    Ok(())
}

enum ScrollTargetSpec {
    None,
    Css(String),
    Aria(String),
    Ref { path: String, cx: i32, cy: i32 },
}

fn resolve_scroll_target(
    tab_id: &str,
    target: Option<&str>,
    state_lock: &std::sync::Arc<std::sync::Mutex<super::super::super::plugin::AgentState>>,
) -> Result<ScrollTargetSpec, String> {
    let Some(raw) = target.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(ScrollTargetSpec::None);
    };
    let normalized = super::super::parse::normalize_ref_token(raw);
    if let Some(css) = normalized
        .strip_prefix("css=")
        .or_else(|| normalized.strip_prefix("css:"))
    {
        return Ok(ScrollTargetSpec::Css(
            super::super::parse::unquote(css).to_string(),
        ));
    }
    if let Some(aria) = normalized
        .strip_prefix("aria=")
        .or_else(|| normalized.strip_prefix("aria:"))
    {
        return Ok(ScrollTargetSpec::Aria(
            super::super::parse::unquote(aria).to_string(),
        ));
    }
    let guard = state_lock
        .lock()
        .map_err(|_| "state unavailable. use: status".to_string())?;
    let registry = guard
        .registries
        .get(tab_id)
        .ok_or_else(|| "index missing. use: see".to_string())?;
    let el = registry
        .resolve_ref_with_fallback(normalized)
        .ok_or_else(|| {
            super::super::note_error(anarc_telemetry::schema::ErrorCode::StaleRef);
            "stale ref. use: see".to_string()
        })?;
    Ok(ScrollTargetSpec::Ref {
        path: el.dom_path().to_string(),
        cx: el.center.0,
        cy: el.center.1,
    })
}

pub fn execute_scroll(
    app: &crate::app::Anarc,
    tab_id: &str,
    direction: Option<&str>,
    amount: Option<&str>,
    target: Option<&str>,
    state_lock: &std::sync::Arc<std::sync::Mutex<super::super::super::plugin::AgentState>>,
) -> Result<String, String> {
    let spec = resolve_scroll_target(tab_id, target, state_lock)?;
    let (mode, css_sel, aria_lbl, ref_path, ref_x, ref_y) = match spec {
        ScrollTargetSpec::None => ("none", String::new(), String::new(), String::new(), 0, 0),
        ScrollTargetSpec::Css(s) => ("css", s, String::new(), String::new(), 0, 0),
        ScrollTargetSpec::Aria(a) => ("aria", String::new(), a, String::new(), 0, 0),
        ScrollTargetSpec::Ref { path, cx, cy } => {
            ("ref", String::new(), String::new(), path, cx, cy)
        }
    };
    let dir = direction
        .map(|d| d.trim().to_ascii_lowercase())
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| {
            if mode == "none" {
                "down".to_string()
            } else {
                "into_view".to_string()
            }
        });
    let amt = amount.map(str::trim).unwrap_or("");
    let script = format!(
        r#"(() => {{
            const mode = {mode};
            const cssSel = {css_sel};
            const ariaLbl = {aria_lbl};
            const refPath = {ref_path};
            const refX = {ref_x};
            const refY = {ref_y};
            const dir = {dir};
            const amtRaw = {amt};

            const isVis = (el) => {{
                if (!el) return false;
                const r = el.getBoundingClientRect();
                return r.width > 0 && r.height > 0;
            }};

            const findTarget = () => {{
                if (mode === 'css') {{
                    try {{ return Array.from(document.querySelectorAll(cssSel)).find(isVis) || document.querySelector(cssSel); }} catch (_) {{ return null; }}
                }}
                if (mode === 'aria') {{
                    const lower = ariaLbl.toLowerCase();
                    return Array.from(document.querySelectorAll('*')).find(el => isVis(el) && ((el.getAttribute('aria-label') || el.getAttribute('placeholder') || el.innerText || '').trim().toLowerCase().includes(lower)));
                }}
                if (mode === 'ref') {{
                    if (refPath) {{
                        try {{
                            const nodes = Array.from(document.querySelectorAll(refPath));
                            if (nodes.length === 1) return nodes[0];
                            let best = null, bestD = Infinity;
                            for (const n of nodes) {{
                                const r = n.getBoundingClientRect();
                                const d = Math.hypot((r.left + r.width / 2) - refX, (r.top + r.height / 2) - refY);
                                if (d < bestD) {{ bestD = d; best = n; }}
                            }}
                            if (best) return best;
                        }} catch (_) {{}}
                    }}
                    return document.elementFromPoint(refX, refY);
                }}
                return null;
            }};

            const rootEl = document.scrollingElement || document.documentElement || document.body;
            const metrics = (el) => {{
                const isRoot = !el || el === document.documentElement || el === document.body || el === document.scrollingElement;
                const sEl = isRoot ? rootEl : el;
                const vh = isRoot ? window.innerHeight : sEl.clientHeight;
                const vw = isRoot ? window.innerWidth : sEl.clientWidth;
                const y = Math.round(isRoot ? (window.scrollY ?? sEl.scrollTop) : sEl.scrollTop);
                const x = Math.round(isRoot ? (window.scrollX ?? sEl.scrollLeft) : sEl.scrollLeft);
                const maxY = Math.max(0, Math.round(sEl.scrollHeight - vh));
                const maxX = Math.max(0, Math.round(sEl.scrollWidth - vw));
                const pctY = maxY > 0 ? Math.min(100, Math.round((y / maxY) * 100)) : 100;
                const remY = Math.max(0, maxY - y);
                return {{ isRoot, x, y, maxX, maxY, pctY, remY, vh, vw }};
            }};

            const fmt = (prefix, m) => `${{prefix}} · y=${{m.y}}/${{m.maxY}} (${{m.pctY}}%) ↓${{m.remY}}`;

            if (dir === 'into_view') {{
                const el = findTarget();
                if (!el) return JSON.stringify({{ ok: false, error: 'scroll target not found. use: see' }});
                el.scrollIntoView({{ behavior: 'instant', block: 'center', inline: 'nearest' }});
                return JSON.stringify({{ ok: true, msg: fmt('scrolled into view', metrics(rootEl)) }});
            }}

            const isScrollable = (el, horiz) => {{
                if (!el || el.nodeType !== 1) return false;
                const st = getComputedStyle(el);
                const ov = horiz ? st.overflowX : st.overflowY;
                if (!/(auto|scroll|overlay)/.test(ov)) return false;
                return horiz ? (el.scrollWidth > el.clientWidth + 2) : (el.scrollHeight > el.clientHeight + 2);
            }};

            const horiz = dir === 'left' || dir === 'right';
            let container = null;
            if (mode !== 'none') {{
                let cur = findTarget();
                if (!cur) return JSON.stringify({{ ok: false, error: 'scroll container not found. use: see' }});
                while (cur && cur !== document.documentElement) {{
                    if (isScrollable(cur, horiz)) {{ container = cur; break; }}
                    cur = cur.parentElement;
                }}
                if (!container) container = rootEl;
            }} else {{
                container = rootEl;
            }}

            if (dir === 'top') {{
                if (container === rootEl) window.scrollTo({{ top: 0, behavior: 'instant' }});
                container.scrollTop = 0;
                return JSON.stringify({{ ok: true, msg: fmt('scroll top', metrics(container)) }});
            }}
            if (dir === 'end' || dir === 'bottom') {{
                const targetY = container.scrollHeight;
                if (container === rootEl) window.scrollTo({{ top: targetY, behavior: 'instant' }});
                container.scrollTop = targetY;
                return JSON.stringify({{ ok: true, msg: fmt('scroll end', metrics(container)) }});
            }}

            const parseDelta = (m) => {{
                const base = horiz ? m.vw : m.vh;
                const a = (amtRaw || '').toLowerCase();
                let px = 0;
                if (!a || a === 'page' || a === '1p') px = Math.round(base * 0.85);
                else if (a === 'half' || a === '0.5p') px = Math.round(base * 0.45);
                else if (a.endsWith('p')) {{
                    const f = parseFloat(a.slice(0, -1));
                    px = Number.isFinite(f) ? Math.round(f * base * 0.85) : Math.round(base * 0.85);
                }} else {{
                    const n = parseInt(a.replace(/px$/, ''), 10);
                    px = Number.isFinite(n) && n > 0 ? n : Math.round(base * 0.85);
                }}
                px = Math.max(1, px);
                return (dir === 'up' || dir === 'left') ? -px : px;
            }};

            const tryScroll = (el) => {{
                const before = metrics(el);
                const delta = parseDelta(before);
                const opts = horiz ? {{ left: delta, behavior: 'instant' }} : {{ top: delta, behavior: 'instant' }};
                if (el === rootEl) window.scrollBy(opts);
                else el.scrollBy(opts);
                const after = metrics(el);
                const moved = horiz ? (after.x - before.x) : (after.y - before.y);
                return {{ moved, delta, after }};
            }};

            let res = null;
            if (mode === 'none') {{
                const modal = document.querySelector('dialog[open], [role="dialog"], [aria-modal="true"], .modal');
                if (modal && isVis(modal)) {{
                    const modalScrollables = [];
                    if (isScrollable(modal, horiz)) modalScrollables.push(modal);
                    for (const c of modal.querySelectorAll('*')) {{
                        if (isVis(c) && isScrollable(c, horiz)) modalScrollables.push(c);
                    }}
                    modalScrollables.sort((a, b) => (b.clientWidth * b.clientHeight) - (a.clientWidth * a.clientHeight));
                    for (const c of modalScrollables) {{
                        const attempt = tryScroll(c);
                        if (attempt.moved !== 0) {{ res = attempt; break; }}
                    }}
                }}
            }}
            if (!res) res = tryScroll(container);
            if (res.moved === 0 && mode === 'none') {{
                // Fallback: page may scroll inside a full-height app container.
                const candidates = [];
                const pushIfScrollable = (el, boost) => {{
                    if (isVis(el) && isScrollable(el, horiz)) {{
                        const r = el.getBoundingClientRect();
                        candidates.push({{ el, score: (r.width * r.height) + boost }});
                    }}
                }};
                const centerEl = document.elementFromPoint(Math.floor(window.innerWidth / 2), Math.floor(window.innerHeight / 2));
                let cur = centerEl;
                while (cur && cur !== document.documentElement) {{
                    pushIfScrollable(cur, 1e7);
                    cur = cur.parentElement;
                }}
                if (candidates.length === 0) {{
                    for (const el of document.querySelectorAll('main, [role="main"], section, div')) pushIfScrollable(el, 0);
                }}
                candidates.sort((a, b) => b.score - a.score);
                for (const c of candidates) {{
                    const attempt = tryScroll(c.el);
                    if (attempt.moved !== 0) {{ res = attempt; break; }}
                }}
            }}

            const label = res.moved === 0
                ? `scroll ${{dir}} (at edge)`
                : `scroll ${{dir}} ${{Math.abs(res.moved)}}px`;
            return JSON.stringify({{ ok: true, msg: fmt(label, res.after) }});
        }})()"#,
        mode = serde_json::json!(mode),
        css_sel = serde_json::json!(css_sel),
        aria_lbl = serde_json::json!(aria_lbl),
        ref_path = serde_json::json!(ref_path),
        ref_x = ref_x,
        ref_y = ref_y,
        dir = serde_json::json!(dir),
        amt = serde_json::json!(amt),
    );
    let raw = super::super::dom::evaluate_action(app, tab_id, &script)?;
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
        if val.get("ok").and_then(|v| v.as_bool()) == Some(true) {
            return Ok(val
                .get("msg")
                .and_then(|v| v.as_str())
                .unwrap_or("scrolled")
                .to_string());
        }
        if let Some(err) = val.get("error").and_then(|v| v.as_str()) {
            return Err(err.to_string());
        }
    }
    Ok("scrolled".to_string())
}
