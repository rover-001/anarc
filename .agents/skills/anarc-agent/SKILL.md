---
name: anarc-agent
description: >-
  Anarc Agent Control: five compact tools (see, do, read, find, shot) for
  browser automation with 5x fewer tokens than full accessibility snapshots.
triggers:
  - "browser control"
  - "anarc agent"
  - "anarc-ctl"
  - "automate browser"
---

# Anarc Agent Control

Anarc exposes high-density, low-token tools over a local socket: `see`, `do`, `read`, `find`, and `shot`, plus local utilities (`tabs`, `tab`, `upload`, `doctor`, `eval`, `set_value`, `wait_for`, `update`).
Control is available via stdio MCP (`anarc-ctl mcp`) or direct CLI (`anarc-ctl <cmd>`).

Never read Anarc source. On any error run `doctor` (CLI: `anarc-ctl doctor`) first. Errors say what to do next.

## Autonomous Agent Space (Default Workflow)

Never hijack, navigate, or modify the user's active workspace tabs unless the user explicitly asks you to act on the page they are currently viewing.

1. **Open an isolated tab**: Call `tab(action="new", url="...", task_id="<id>")` (CLI: `anarc-ctl do 'tab new <url> task=<id>'`). By default (`bg=true`), this opens `agent-tab-N` in the hidden Agent space without switching workspaces or interrupting the user.
2. **Target `tab_id` on every call**: Pass `tab_id="agent-tab-N"` (CLI: `--tab agent-tab-N`) to all subsequent `see`, `do`, `read`, `find`, `shot`, `eval`, `set_value`, `wait_for`, `upload`, and `scroll` calls. Omitting `tab_id` targets the user's active tab.
3. **Clean up when done**: Call `tab(action="close_group", task_id="<id>")` (or `tab(action="close", target="agent-tab-N")`). Only pass `bg=false` (`--fg`) when the user explicitly wants the tab opened in their active workspace.

## Five Core Tools

### 1. `see`
Compact index of what can be acted on.
- **Args**: `scope` = `view` (default) | `all` | `main` | `<ref>` | `+` (next page)
- **Output format**:
  ```text
  g4 github.com/login "Sign in to GitHub" ↓0
  tabs: 1* github.com, 2 about:blank
  i1 "Username or email"
  i2 "Password" secret
  c1 "Remember me" off
  b1 "Sign in" primary
  l1 "Forgot password?"
  !banner b2 "Accept cookies"
  ```
- **Ref types**: `i` input · `b` button · `l` link · `c` checkbox/radio · `s` select · `o` option · `f` file · `x` clickable · `m` media.

### 2. `do`
Execute batch actions using the `do` DSL.
- **Args**: `ops` (semicolon or newline separated)
- **Syntax**:
  - `b1` / `click b1` / `click "Add a new color"` / `click xy X Y` / `click! b1` / `click css=button` : Click element (`click!` skips occlusion check)
  - `dblclick @b1` / `dblclick xy X Y` / `dblclick "Text"` : Double-click element or coordinates
  - `set @i10 "750"; set @i8 "80" enter` : Batch `set_value` inside `do` with optional trailing `enter`
  - `clickjs b1` / `domclick b1` : Direct DOM `.click()` via CDP for React/SPA links that swallow coordinate clicks
  - `i1="text"` / `fill i1 text` / `fill css=input text` : Focus, clear, and type into input
  - `i1+"text"` / `type append i1 text` / `type i1 text append=true` : Append text without wiping rich tokens (Slate.js/Draft.js)
  - `type "text"` / `paste "text"` : Type or paste directly into `document.activeElement` (for `<canvas>` apps like Google Sheets; for tables, focus `A1` with `set css=#t-name-box "A1" enter` and `paste "Col1\\tCol2\\nVal1\\tVal2"` in 1 call — never fill cell-by-cell with `Tab`/`Enter`)
  - `type i1 text` : Type into input/contenteditable emitting standard `insertText` events
  - `i2=@secret:github` : Inject secret from local vault (value never enters context)
  - `b:"Sign in"` : Semantic selector resolved at runtime
  - `key Enter` / `key "Ctrl+v"` / `key Control+v` / `key Shift+Tab` : Dispatch keypress or keyboard chord (`Ctrl+`/`Control+`/`Alt+`/`Shift+`/`Cmd+`)
  - `keydown Shift; key ArrowLeft; keyup Shift` : Hold and release modifiers
  - `navigate https://example.com` / `go https://example.com` | `back` | `fwd` | `reload`
  - `scroll down [600|1p|0.5p]` | `scroll up|left|right [amount]` | `scroll top|end` | `scroll <ref|css=...>` | `scroll <target> down [amount]`
  - `hover b1` | `focus i1` | `drag b1 b2` / `drag x1 y1 x2 y2` | `xy X Y` (canvas fallback)
  - `upload [target] /path/file` : Upload file to target or page `<input type=file>`
  - `dialog ok` | `dialog cancel` | `tab new [url] [--bg|--fg] [task=<id>]` | `tab select <id|N>` | `tab close [id]` | `tab close_group [task=<id>] [--keep-failed|--force]` (`tab new` defaults to `--bg` in the isolated Agent space and returns `tab=agent-tab-N`; `--fg` opens in the active user workspace)
  - `space <id|name|N>` : Switch active workspace
  - `split` | `split <url>` | `split <tab1> <tab2>` | `split off` : Open or exit split view in the active workspace
  - `tab pin [id]` / `tab unpin [id]` : Pin/unpin a tab. Favorites and pins are the same sidebar section: `tab fav`/`tab unfav` (bare `fav`/`unfav`) are aliases.
  - `submit` : Press Enter or click the nearest send button
  - `wait idle` | `wait 500` | `wait "Results"` / `wait_for selector_appears "h1" [ms]` | `wait stable [ms]` (and optional `delay_ms` on `do` for inter-op settle time)
- **Diff replies**:
  If generation didn't change, returns minimal diff:
  ```text
  ok 3 · g4
  +b5 "Confirm" -b1 ~i2 err "Required"
  ```
  If generation changed (navigation/SPA update), automatically appends new `see` output.

- **Reliability notes:**
  - `tab select <id>` wakes asleep tabs and waits for `document.readyState != "loading"`; the DOM is indexed implicitly, so no extra `reload` or `go` is needed.
  - `fill` / `<ref>="text"` scrolls the field into view, focuses it, then types. Failures name the reason (`no-field`, `disabled`, `readonly`, `not-editable`, `off-screen`) instead of a generic error.
  - `click <ref>` rejects sticky/fixed overlay occlusion. `xy X Y` is a raw-coordinate fallback with no element identity — prefer typed refs. Use `clickjs <ref>` when an SPA swallows coordinate clicks.
  - **Direct URL routing for complex SPAs** saves interaction turns. Prefer one `navigate <url>` / `go <url>` (or `tab new <url>` for a fresh tab) over multi-step modal clicking:
    - LinkedIn people: `navigate https://www.linkedin.com/search/results/people/?keywords=Parth%20Sharma`
    - LinkedIn compose: `navigate https://www.linkedin.com/messaging/compose/?recipient=<encoded-name>`
    - Gmail compose: `navigate https://mail.google.com/mail/u/0/?view=cm&fs=1&to=<email>&su=<subject>&body=<body>`
    - GitHub: navigate straight to `/issues`, `/pulls`, or `/repos/<owner>/<repo>`.
    - Query strings containing `;` must be quoted: `navigate "https://example.com/?a=1;b=2"`.
  - Cold start: `anarc-ctl start` launches Anarc detached and waits for its socket. MCP/CLI calls also attempt auto-spawn when the socket is missing.

### 3. `read`
Extract page content in structured, budgeted modes.
- **Args**: `target` (ref, `page`, or `last`), `mode` (`text` | `table` | `links` | `outline` | `cards` | `list`), `max` (character limit, default: 4000)

### 4. `find`
Locate up to 5 elements matching text or keyword query.
- **Args**: `q` (search query)

### 5. `shot`
Capture a viewport screenshot. CLI prints a PNG path. MCP returns an image, with `mcp --shot-as path` available for path output (pass `inline: true` to override and return inline image).
- **Args**: `target` (ref or `view`), `scale` (0.1 to 1.0), `inline` (boolean)

### 6. `upload`
Upload local files to target element or page file input without native OS dialog friction.
- **Args**: `files` (array of file paths), `target` (optional ref e.g. `i1` or CSS selector e.g. `css=input[type=file]`), `tab_id` (optional). Parameter aliases `ref` and `tab` are accepted. Supports multi-file batches and Windows path formatting.

### 7. `eval`
Execute arbitrary JavaScript in the active or target tab context and return the result.
- **Args**: `script` (JavaScript code string), `tab_id` (optional).
- **Capabilities**: Full access to the page context, `localStorage`, `sessionStorage`, cookies, Web APIs, DOM properties, and active web app clients (e.g., extracting Supabase JWT tokens, updating records via client SDKs, querying canvas/computed styles). Supports `async`/`await` promises and returns JSON/primitive values.

### 8. `set_value`
Directly set text value of input, textarea, or contenteditable/rich-text element without keystroke simulation or delimiter clashing.
- **Args**: `value` (raw text content, up to 100KB+), `target` (optional ref e.g. `i1` or CSS selector), `mode` (`set` | `append` | `paste`), `no_wait` (boolean, skip blocking eval wait), `wait_ms` (integer, max wait ms), `tab_id` (optional).
- **Use when**: Injecting large prompts, dossiers, markdown audits, or text containing quotes and semicolons. Bypasses DSL syntax parsing and eliminates focus-loss / typing latency.

### 9. `wait_for`
Event-driven condition waiting that eliminates manual polling loops and saves tokens.
- **Args**: `condition` (`text_appears` | `text_disappears` | `selector_appears` | `selector_disappears` | `stable` | `download_complete`), `target` (text, CSS selector, or filename/URL substring for `download_complete`), `timeout_ms` (optional, default: 30000, up to 300000), `tab_id` (optional).
- **Use when**: Waiting for AI generation to finish (e.g. `condition="text_disappears", target="Stop"`), waiting for form submission results, waiting for modals to appear/disappear, or waiting for a browser download to finish on disk.

### 10. `downloads`
List and verify browser downloads (status, byte progress, file path, and disk verification).
- **Args**: `limit` (integer, default 10), `wait_ms` (optional integer ms to wait for active downloads to complete), `query` (optional filename/URL substring filter).

### 11. `scroll`
Scroll the page, a modal/container, or a target element into view with position telemetry (`y=cur/max (pct%) ↓rem`).
- **Args**: `direction` (`down` | `up` | `left` | `right` | `top` | `end`), `amount` (px or pages e.g. `"600"`, `"1p"`, `"0.5p"`), `target` (ref or CSS selector), `tab_id` (optional).

### 12. `update`
Self-update Anarc from the latest signed GitHub release without cloning or re-running `install.sh`.
- **Args**: `check` (boolean, report only; status `update-available` is not an error), `force` (boolean, replace a dev build or update while the browser is running).
- **Behavior**: Verifies the release SHA-256, installs only when Anarc is closed, and falls back to `anarc-update --rollback` if needed. Works with the browser offline (returns an error status).
