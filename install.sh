#!/bin/sh
# Anarc installer — works on Linux (x86_64 / aarch64).
#
# Two modes:
#   1. Run inside a source checkout: builds with `cargo build --release` first.
#   2. Run next to a release bundle (lumen binary + cef runtime dir + logo):
#      installs directly, no Rust toolchain needed.
#
# Usage: ./install.sh [--prefix DIR] [--skip-build] [--no-desktop-entry] [--no-codecs] [--no-auto-update] [--no-launch]

set -eu

PREFIX="${XDG_DATA_HOME:-$HOME/.local/share}"
BIN_DIR="${XDG_BIN_HOME:-$HOME/.local/bin}"
DESKTOP_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
ICON_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/256x256/apps"
PIXMAPS_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/pixmaps"
SKIP_BUILD=0
NO_DESKTOP=0
NO_CODECS=0
NO_AUTO_UPDATE=0
NO_LAUNCH=0

while [ $# -gt 0 ]; do
    case "$1" in
        --prefix) PREFIX="$2"; shift 2 ;;
        --bindir) BIN_DIR="$2"; shift 2 ;;
        --skip-build) SKIP_BUILD=1; shift ;;
        --no-desktop-entry) NO_DESKTOP=1; shift ;;
        --no-codecs) NO_CODECS=1; shift ;;
        --no-auto-update) NO_AUTO_UPDATE=1; shift ;;
        --no-launch) NO_LAUNCH=1; shift ;;
        -h|--help) sed -n '2,10p' "$0"; exit 0 ;;
        *) echo "unknown option: $1" >&2; exit 1 ;;
    esac
done

OS="$(uname -s)"
ARCH="$(uname -m)"
[ "$OS" = "Linux" ] || { echo "error: only Linux is supported right now ($OS)" >&2; exit 1; }
case "$ARCH" in
    x86_64|amd64) CEF_ARCH=linux_x86_64 ;;
    aarch64|arm64) CEF_ARCH=linux_arm64 ;;
    *) echo "error: unsupported architecture: $ARCH" >&2; exit 1 ;;
esac

SCRIPT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
cd "$SCRIPT_DIR"

# --- Locate payload -------------------------------------------------------
# Release-bundle layout: ./anarc (or ./lumen) + ./cef_<arch>/ next to this script.
BUNDLE_BIN=""
BUNDLE_CEF=""
if [ -f ./anarc ] && [ -d "./cef_${CEF_ARCH}" ]; then
    BUNDLE_BIN="./anarc"
    BUNDLE_CEF="./cef_${CEF_ARCH}"
elif [ -f ./lumen ] && [ -d "./cef_${CEF_ARCH}" ]; then
    BUNDLE_BIN="./lumen"
    BUNDLE_CEF="./cef_${CEF_ARCH}"
fi

if [ -z "$BUNDLE_BIN" ] && [ "$SKIP_BUILD" -eq 0 ]; then
    if ! command -v cargo >/dev/null 2>&1; then
        echo "error: cargo not found and no bundled binary present" >&2
        echo "hint: install Rust (https://rustup.rs) or use the prebuilt release bundle" >&2
        exit 1
    fi
    echo "==> Building Anarc (release)..."
    cargo build --release
fi

if [ -z "$BUNDLE_BIN" ]; then
    # Cargo may redirect artifacts via target-dir in ~/.cargo/config.toml.
    CARGO_TARGET="$(cargo metadata --no-deps --format-version 1 2>/dev/null | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"
    if [ -x "target/release/anarc" ]; then
        BUNDLE_BIN="target/release/anarc"
    elif [ -n "$CARGO_TARGET" ] && [ -x "$CARGO_TARGET/release/anarc" ]; then
        BUNDLE_BIN="$CARGO_TARGET/release/anarc"
    else
        BUNDLE_BIN="target/release/lumen"
    fi
    [ -x "$BUNDLE_BIN" ] || { echo "error: $BUNDLE_BIN not found; build first" >&2; exit 1; }
fi

# anarc-ctl is a second Cargo bin target built alongside anarc. Release bundles
# may ship it next to this script; source checkouts have it under the build dir.
ANARC_CTL_BIN=""
if [ -x ./anarc-ctl ]; then
    ANARC_CTL_BIN="./anarc-ctl"
elif [ -x "target/release/anarc-ctl" ]; then
    ANARC_CTL_BIN="target/release/anarc-ctl"
elif [ -n "${CARGO_TARGET:-}" ] && [ -x "$CARGO_TARGET/release/anarc-ctl" ]; then
    ANARC_CTL_BIN="$CARGO_TARGET/release/anarc-ctl"
fi

# CEF runtime: bundled dir, $CEF_PATH, or the copy the build script fetched.
if [ -z "$BUNDLE_CEF" ]; then
    if [ -n "${CEF_PATH:-}" ] && [ -d "$CEF_PATH" ]; then
        BUNDLE_CEF="$CEF_PATH"
    else
        BUNDLE_CEF="$(find target/release/build target/debug/build -maxdepth 3 -type d -name "cef_${CEF_ARCH}" 2>/dev/null | head -1)"
        if [ -z "$BUNDLE_CEF" ] && [ -n "${CARGO_TARGET:-}" ]; then
            BUNDLE_CEF="$(find "$CARGO_TARGET/release/build" "$CARGO_TARGET/debug/build" -maxdepth 3 -type d -name "cef_${CEF_ARCH}" 2>/dev/null | head -1)"
        fi
    fi
    [ -n "$BUNDLE_CEF" ] && [ -d "$BUNDLE_CEF" ] || {
        echo "error: CEF runtime not found." >&2
        echo "hint: set CEF_PATH to an extracted CEF distribution, or build first so cef-dll-sys downloads it" >&2
        exit 1
    }
fi
[ -f "$BUNDLE_CEF/libcef.so" ] || { echo "error: no libcef.so in $BUNDLE_CEF" >&2; exit 1; }

# Version stamp consumed by tools/anarc-update.sh. Release bundles carry a
# VERSION file; a git checkout at an exact tag uses that tag; any other source
# build is marked dev-* so the updater never silently replaces a dev binary.
if [ -f "$SCRIPT_DIR/VERSION" ]; then
    VERSION_STAMP="$(sed -n '1p' "$SCRIPT_DIR/VERSION" | tr -d '[:space:]')"
elif command -v git >/dev/null 2>&1 && git -C "$SCRIPT_DIR" rev-parse --git-dir >/dev/null 2>&1; then
    VERSION_STAMP="$(git -C "$SCRIPT_DIR" describe --tags --exact-match HEAD 2>/dev/null || true)"
    if [ -z "$VERSION_STAMP" ]; then
        VERSION_STAMP="dev-$(git -C "$SCRIPT_DIR" rev-parse --short HEAD 2>/dev/null || echo unknown)"
    fi
else
    VERSION_STAMP="v$(sed -n 's/^version = "\([^"]*\)".*/\1/p' "$SCRIPT_DIR/Cargo.toml" 2>/dev/null | head -1)"
fi
[ -n "$VERSION_STAMP" ] || VERSION_STAMP=unknown

# --- Install ---------------------------------------------------------------
APP_DIR="$PREFIX/anarc"
CEF_DIR="$PREFIX/anarc-cef"

echo "==> Installing to $APP_DIR"
mkdir -p "$APP_DIR/bin" "$BIN_DIR"
# Install atomically via temp file to avoid 'Text file busy' (ETXTBSY) if anarc is currently running
rm -f "$APP_DIR/bin/anarc.tmp" 2>/dev/null || true
cp -f "$BUNDLE_BIN" "$APP_DIR/bin/anarc.tmp"
chmod 755 "$APP_DIR/bin/anarc.tmp"
mv -f "$APP_DIR/bin/anarc.tmp" "$APP_DIR/bin/anarc"

# Install anarc-ctl too: harness configs written by `anarc-ctl install` invoke
# `anarc-ctl mcp`, so the binary must be present on PATH. Symlink the PATH entry
# so later installs of the app-dir binary are picked up without touching the
# launcher wrapper at $BIN_DIR/anarc.
if [ -n "$ANARC_CTL_BIN" ]; then
    echo "==> Installing anarc-ctl to $APP_DIR/bin and $BIN_DIR"
    rm -f "$APP_DIR/bin/anarc-ctl.tmp" 2>/dev/null || true
    cp -f "$ANARC_CTL_BIN" "$APP_DIR/bin/anarc-ctl.tmp"
    chmod 755 "$APP_DIR/bin/anarc-ctl.tmp"
    mv -f "$APP_DIR/bin/anarc-ctl.tmp" "$APP_DIR/bin/anarc-ctl"
    ln -sf "$APP_DIR/bin/anarc-ctl" "$BIN_DIR/anarc-ctl"
    echo "==> Configuring agent MCP and anarc-agent skill"
    "$APP_DIR/bin/anarc-ctl" install --auto || true
else
    echo "warning: anarc-ctl binary not found; harness MCP configs need it on PATH" >&2
fi

# Self-updater: once installed, future releases are applied by `anarc update`
# or by the optional daily timer below — no re-clone or manual install needed.
UPDATER_SRC=""
for candidate in "$SCRIPT_DIR/tools/anarc-update.sh" "$SCRIPT_DIR/anarc-update.sh"; do
    if [ -f "$candidate" ]; then UPDATER_SRC="$candidate"; break; fi
done
if [ -n "$UPDATER_SRC" ]; then
    echo "==> Installing anarc-update to $APP_DIR/bin and $BIN_DIR"
    rm -f "$APP_DIR/bin/anarc-update.tmp" 2>/dev/null || true
    cp -f "$UPDATER_SRC" "$APP_DIR/bin/anarc-update.tmp"
    chmod 755 "$APP_DIR/bin/anarc-update.tmp"
    mv -f "$APP_DIR/bin/anarc-update.tmp" "$APP_DIR/bin/anarc-update"
    ln -sf "$APP_DIR/bin/anarc-update" "$BIN_DIR/anarc-update"
fi

# CEF runtime: reuse an already-installed runtime when it matches, otherwise
# copy only runtime files (skip cmake/, include/, CMakeLists, etc.)
CEF_REUSED=0
if [ "$NO_CODECS" -eq 0 ] && [ -f "$SCRIPT_DIR/tools/install-cef-codecs.sh" ] && \
   CEF_INSTALL_DIR="$CEF_DIR" sh "$SCRIPT_DIR/tools/install-cef-codecs.sh" --check; then
    echo "==> Reusing existing codec-enabled CEF runtime in $CEF_DIR"
    CEF_REUSED=1
elif [ -f "$CEF_DIR/libcef.so" ] && cmp -s "$BUNDLE_CEF/libcef.so" "$CEF_DIR/libcef.so"; then
    echo "==> Reusing existing CEF runtime in $CEF_DIR"
else
    echo "==> Installing CEF runtime to $CEF_DIR"
    mkdir -p "$CEF_DIR"
    rm -f "$CEF_DIR/.cef-codecs-stamp" 2>/dev/null || true
    for item in libcef.so libcef_dll chrome-sandbox chrome_100_percent.pak \
                chrome_200_percent.pak icudtl.dat resources.pak v8_context_snapshot.bin \
                vk_swiftshader_icd.json libvk_swiftshader.so libvulkan.so.1 locales; do
        if [ -e "$BUNDLE_CEF/$item" ]; then
            if [ -f "$BUNDLE_CEF/$item" ]; then
                cp -f "$BUNDLE_CEF/$item" "$CEF_DIR/$item.tmp" 2>/dev/null && mv -f "$CEF_DIR/$item.tmp" "$CEF_DIR/$item" || cp -rf "$BUNDLE_CEF/$item" "$CEF_DIR/"
            else
                cp -rf "$BUNDLE_CEF/$item" "$CEF_DIR/"
            fi
        fi
    done
fi

# By default, swap in a codec-enabled CEF runtime: the stock cef-dll-sys
# download is a minimal build without H.264/AAC, so video previews fail in
# web apps. Keep installs working offline by treating download failures as
# warnings; pass --no-codecs to skip this step entirely.
if [ "$CEF_REUSED" -eq 0 ] && [ "$NO_CODECS" -eq 0 ] && [ -f "$SCRIPT_DIR/tools/install-cef-codecs.sh" ]; then
    if ! CEF_INSTALL_DIR="$CEF_DIR" sh "$SCRIPT_DIR/tools/install-cef-codecs.sh"; then
        echo "warning: codec-enabled CEF install failed; MP4/H.264 previews may not work" >&2
    fi
fi

# Symlink anarc into CEF runtime directory as anarc, chrome, and chromium so CEF child processes
# (renderer, gpu, utility) never search system PATH or trigger external /usr/bin/chromium.
ln -sf "$APP_DIR/bin/anarc" "$CEF_DIR/anarc"
ln -sf "$APP_DIR/bin/anarc" "$CEF_DIR/chrome"
ln -sf "$APP_DIR/bin/anarc" "$CEF_DIR/chromium"

cat > "$BIN_DIR/anarc" <<EOF
#!/bin/sh
export PATH="$APP_DIR/bin:$BIN_DIR:$CEF_DIR:\$PATH"
export LD_LIBRARY_PATH="$CEF_DIR\${LD_LIBRARY_PATH:+:\$LD_LIBRARY_PATH}"
# Several Anarc windows can run side by side. Each launch claims a slot: slot 1
# uses the default CEF profile, slots 2-9 get their own profile root so no two
# processes ever open the same cookie/cache database. Everything else (settings,
# spaces, history) stays shared.
if command -v flock >/dev/null 2>&1; then
    LOCK_DIR="\${XDG_RUNTIME_DIR:-/tmp}"
    SLOT=1
    while [ "\$SLOT" -le 9 ]; do
        if [ "\$SLOT" -eq 1 ]; then
            LOCK="\$LOCK_DIR/anarc.lock"
        else
            LOCK="\$LOCK_DIR/anarc-\$SLOT.lock"
        fi
        exec 9>"\$LOCK"
        if flock -n 9; then
            break
        fi
        SLOT=\$((SLOT + 1))
    done
    if [ "\$SLOT" -gt 9 ]; then
        echo "anarc: 9 windows are already running" >&2
        exit 1
    fi
    if [ "\$SLOT" -gt 1 ]; then
        export ANARC_INSTANCE_SLOT="\$SLOT"
    fi
fi
exec "$APP_DIR/bin/anarc" "\$@"
EOF
chmod 755 "$BIN_DIR/anarc"

# --- Desktop entry + icon ---------------------------------------------------
if [ "$NO_DESKTOP" -eq 0 ]; then
    mkdir -p "$ICON_DIR" "$PIXMAPS_DIR" "$DESKTOP_DIR"
    SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
    LOGO=""
    for candidate in "$SCRIPT_DIR/assets/anarc_logo.png" "$SCRIPT_DIR/anarc_logo.png" ./assets/anarc_logo.png ../assets/anarc_logo.png; do
        [ -f "$candidate" ] && LOGO="$candidate" && break
    done
    if [ -n "$LOGO" ]; then
        cp "$LOGO" "$PIXMAPS_DIR/anarc.png"
        # Install every standard hicolor size so desktop environments pick the
        # new logo at any scale instead of caching an old 256-only entry.
        ICON_ROOT="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor"
        if command -v magick >/dev/null 2>&1 || command -v convert >/dev/null 2>&1; then
            RESIZER=$(command -v magick >/dev/null 2>&1 && echo magick || echo convert)
            for size in 16 32 48 64 128 256; do
                mkdir -p "$ICON_ROOT/${size}x${size}/apps"
                "$RESIZER" "$LOGO" -background none -resize "${size}x${size}" \
                    "$ICON_ROOT/${size}x${size}/apps/anarc.png"
            done
        else
            for size in 16 32 48 64 128 256; do
                mkdir -p "$ICON_ROOT/${size}x${size}/apps"
                cp "$LOGO" "$ICON_ROOT/${size}x${size}/apps/anarc.png"
            done
        fi
        # Keep the Windows icon resource beside the binary for bundle installs;
        # the ico is also embedded into the exe at build time (build.rs).
        [ -f "$SCRIPT_DIR/assets/anarc.ico" ] && cp "$SCRIPT_DIR/assets/anarc.ico" "$BIN_DIR/anarc.ico" || true
    fi
    cat > "$DESKTOP_DIR/anarc.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Anarc
Comment=Anarc browser
Exec=$BIN_DIR/anarc %U
TryExec=$BIN_DIR/anarc
Icon=anarc
Terminal=false
Categories=Network;WebBrowser;
StartupWMClass=anarc
StartupNotify=true
MimeType=text/html;text/xml;application/xhtml+xml;application/xml;application/rss+xml;application/rdf+xml;x-scheme-handler/http;x-scheme-handler/https;
EOF
    command -v update-desktop-database >/dev/null 2>&1 && \
        update-desktop-database "$DESKTOP_DIR" 2>/dev/null || true
    command -v gtk-update-icon-cache >/dev/null 2>&1 && \
        gtk-update-icon-cache -f "${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor" 2>/dev/null || true
fi

# Record what was installed so the updater can compare release tags. BUILD_TIME
# lets source/dev installs accept releases published after this build.
printf '%s\n' "$VERSION_STAMP" > "$APP_DIR/VERSION"
date -u +%s > "$APP_DIR/BUILD_TIME" 2>/dev/null || true

# Optional daily auto-update. Unit files are always written (harmless without
# systemd); enabling is best-effort so installs never fail on a user bus error.
if [ "$NO_AUTO_UPDATE" -eq 0 ] && [ -f "$APP_DIR/bin/anarc-update" ] && command -v systemctl >/dev/null 2>&1; then
    UNIT_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
    mkdir -p "$UNIT_DIR"
    cat > "$UNIT_DIR/anarc-update.service" <<EOF
[Unit]
Description=Check for and install Anarc updates
After=network-online.target
Wants=network-online.target

[Service]
Type=oneshot
ExecStart="$APP_DIR/bin/anarc-update" --auto
EOF
    cat > "$UNIT_DIR/anarc-update.timer" <<EOF
[Unit]
Description=Daily Anarc update check

[Timer]
OnCalendar=daily
RandomizedDelaySec=6h
Persistent=true

[Install]
WantedBy=timers.target
EOF
    if systemctl --user daemon-reload >/dev/null 2>&1 && \
       systemctl --user enable --now anarc-update.timer >/dev/null 2>&1; then
        echo "==> Enabled daily automatic updates (systemctl --user status anarc-update.timer)"
    else
        echo "warning: could not enable the update timer; run 'anarc update' manually" >&2
    fi
fi

echo "==> Done. Run 'anarc' to start, or find it in your app launcher."
echo "    Update anytime with 'anarc-ctl update' (auto updates run daily when systemd is available)."

if [ "$NO_LAUNCH" -eq 0 ] && { [ -n "${DISPLAY:-}" ] || [ -n "${WAYLAND_DISPLAY:-}" ]; }; then
    echo "==> Launching Anarc"
    if [ -x "$BIN_DIR/anarc-ctl" ]; then
        "$BIN_DIR/anarc-ctl" start >/dev/null 2>&1 || nohup "$BIN_DIR/anarc" >/dev/null 2>&1 &
    else
        nohup "$BIN_DIR/anarc" >/dev/null 2>&1 &
    fi
fi
