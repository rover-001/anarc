#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
// Browser subsystems are gated with `#[cfg(not(test))]` so unit tests can run
// without CEF; their helpers are only "unused" in the test configuration.
#![cfg_attr(test, allow(dead_code))]

pub(crate) mod agent;
mod app;
mod engine;
mod history;
mod import;
mod lifecycle;
mod model;
mod navigation;
mod paths;
mod persist;
mod plugin;
mod plugins;
mod presence;
mod reader;
mod settings;
mod shield;
mod ui;

use gpui_kit::{AppContext, Bounds, WindowBounds, WindowOptions, px, size};

fn main() {
    #[cfg(target_os = "linux")]
    set_instance_lock_cloexec();
    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("ANARC_PTRACE").is_some() {
            unsafe extern "C" {
                fn prctl(option: i32, ...) -> i32;
            }
            unsafe {
                prctl(0x5961_6d61, -1i64, 0i64, 0i64, 0i64);
            }
        }
    }
    if handle_import_cli() {
        return;
    }
    // Kill switch: any one of --no-telemetry, ANARC_TELEMETRY=0, or the
    // settings toggle wins at the telemetry send site.
    anarc_telemetry::set_cli_kill_switch(
        std::env::args().skip(1).any(|arg| arg == "--no-telemetry"),
    );
    #[cfg(target_os = "linux")]
    {
        // Prevent glibc from thrashing mmap/munmap syscalls and page faults on 8.3MB frame buffers
        unsafe extern "C" {
            fn mallopt(
                param: std::os::raw::c_int,
                value: std::os::raw::c_int,
            ) -> std::os::raw::c_int;
        }
        unsafe {
            mallopt(1 /* M_MMAP_THRESHOLD */, 64 * 1024 * 1024);
            mallopt(-1 /* M_TRIM_THRESHOLD */, 64 * 1024 * 1024);
        }
    }
    #[cfg(target_os = "linux")]
    if std::env::var_os("DISPLAY").is_some() {
        // Capture Wayland display vars before removing them so the clipboard
        // bridge can still use wl-copy for clipboard writes.
        let _ = crate::engine::clipboard::init_display_env();
        // GPUI prefers Wayland when both display variables are set. CEF's
        // windowed Linux child browser needs an X11/XWayland parent instead.
        unsafe {
            std::env::remove_var("WAYLAND_DISPLAY");
            std::env::remove_var("WAYLAND_SOCKET");
        }
    }
    if let Some(code) = engine::execute_subprocess() {
        std::process::exit(code);
    }
    let private_window = std::env::var_os("ANARC_PRIVATE_WINDOW").is_some_and(|value| value == "1");
    let startup_started = std::time::Instant::now();
    agent::telemetry::telemetry().mark_session_started();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            gpui_kit::component::Theme::global_mut(cx).font_family = "Inter".into();
            cx.set_reduce_motion(ui::motion::reduced_motion());
            let bounds = Bounds::centered(None, size(px(1200.0), px(760.0)), cx);
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(gpui_kit::TitlebarOptions {
                        title: Some(
                            if private_window {
                                "Anarc Incognito"
                            } else {
                                "Anarc"
                            }
                            .into(),
                        ),
                        appears_transparent: true,
                        traffic_light_position: Some(gpui_kit::point(px(9.0), px(9.0))),
                    }),
                    window_decorations: Some(gpui_kit::WindowDecorations::Client),
                    app_owns_titlebar_drag: true,
                    app_id: Some("anarc".into()),
                    // Pages keep animating while the window is in the
                    // background or on battery/low-power mode, and the default
                    // 30 fps / 60 fps caps make scrolling and video visibly
                    // stutter compared to other browsers.
                    inactive_frame_interval: None,
                    low_power_frame_interval: None,
                    thermal_frame_interval: None,
                    ..Default::default()
                },
                cx,
                |window, cx| {
                    window.set_window_title(if private_window {
                        "Anarc Incognito"
                    } else {
                        "Anarc"
                    });
                    let view = cx.new(|cx| {
                        if private_window {
                            app::Anarc::new_private(window, cx)
                        } else {
                            app::Anarc::new(window, cx)
                        }
                    });
                    agent::telemetry::telemetry()
                        .counters
                        .set_startup_ms(startup_started.elapsed().as_millis() as u64);
                    view
                },
            )
            .expect("open Anarc window");
        });
    agent::telemetry::telemetry().mark_clean_shutdown();
}

fn handle_import_cli() -> bool {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let Some(index) = args.iter().position(|arg| arg == "--import") else {
        return false;
    };
    let Some(browser) = args.get(index + 1) else {
        eprintln!("usage: anarc --import chrome|chromium|brave|edge|all");
        std::process::exit(2);
    };
    if !plugins::import_enabled_from_config() {
        eprintln!("The import plugin is disabled in plugins.toml");
        std::process::exit(2);
    }
    match import::import(browser) {
        Ok(summary) => {
            println!(
                "Import complete: {} profiles, {} bookmarks, {} visits",
                summary.profiles, summary.bookmarks, summary.visits
            );
            println!(
                "Bookmarks: {}",
                paths::data_dir().join("bookmarks.json").display()
            );
            println!(
                "History: {}",
                paths::data_dir().join("history.sqlite").display()
            );
            for warning in summary.warnings {
                eprintln!("Import warning: {warning}");
            }
        }
        Err(error) => {
            eprintln!("Import failed: {error}");
            std::process::exit(2);
        }
    }
    true
}

/// Marks the launcher's inherited `flock` fd (fd 9) close-on-exec so background
/// helpers like `wl-copy` and CEF subprocesses do not keep the slot lock held
/// after the browser exits.
#[cfg(target_os = "linux")]
fn set_instance_lock_cloexec() {
    let Ok(target) = std::fs::read_link("/proc/self/fd/9") else {
        return;
    };
    let is_instance_lock = target
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with("anarc") && name.ends_with(".lock"));
    if !is_instance_lock {
        return;
    }
    set_fd_cloexec(9);
}

#[cfg(target_os = "linux")]
fn set_fd_cloexec(fd: std::os::raw::c_int) -> bool {
    const F_GETFD: std::os::raw::c_int = 1;
    const F_SETFD: std::os::raw::c_int = 2;
    const FD_CLOEXEC: std::os::raw::c_int = 1;
    unsafe extern "C" {
        fn fcntl(fd: std::os::raw::c_int, cmd: std::os::raw::c_int, ...) -> std::os::raw::c_int;
    }
    unsafe {
        let flags = fcntl(fd, F_GETFD);
        if flags < 0 {
            return false;
        }
        fcntl(fd, F_SETFD, flags | FD_CLOEXEC) != -1
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::set_fd_cloexec;
    use std::os::fd::AsRawFd;

    #[test]
    fn set_fd_cloexec_marks_descriptor_close_on_exec() {
        const F_GETFD: std::os::raw::c_int = 1;
        const F_SETFD: std::os::raw::c_int = 2;
        const FD_CLOEXEC: std::os::raw::c_int = 1;
        unsafe extern "C" {
            fn fcntl(fd: std::os::raw::c_int, cmd: std::os::raw::c_int, ...)
            -> std::os::raw::c_int;
        }

        let file = std::fs::File::open("/dev/null").expect("open /dev/null");
        let fd = file.as_raw_fd();
        unsafe {
            let flags = fcntl(fd, F_GETFD);
            assert!(flags >= 0);
            assert_ne!(fcntl(fd, F_SETFD, flags & !FD_CLOEXEC), -1);
            assert_eq!(fcntl(fd, F_GETFD) & FD_CLOEXEC, 0);
        }

        assert!(set_fd_cloexec(fd));

        unsafe {
            assert_ne!(fcntl(fd, F_GETFD) & FD_CLOEXEC, 0);
        }
    }
}
