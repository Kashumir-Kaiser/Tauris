#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(any(windows, test))]
mod tunnel;

use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, RunEvent, WindowEvent,
};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_deep_link::DeepLinkExt;
use tauri_plugin_notification::{NotificationExt, PermissionState};
use tauris::Store;
use tokio::sync::{broadcast::error::RecvError, Notify};

// The first frame, a second launch and the startup timeout can all arrive
// close together. Only one may reveal the window automatically. A launch
// with --background stays hidden until an explicit open action.
struct StartupWindow(AtomicBool);

fn reveal_once(app: &AppHandle) {
    if app.state::<StartupWindow>().0.swap(false, Ordering::AcqRel) {
        show_window(app);
    }
}

fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        app.state::<StartupWindow>()
            .0
            .store(false, Ordering::Release);
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

// Work areas and borders are physical pixels. The design dimensions are
// logical pixels. On a scaled laptop even the default minimum may not fit.
#[cfg(any(windows, test))]
fn fit_axis(work: u32, frame: u32, scale: f64, preferred: u32, minimum: u32) -> (u32, u32, i32) {
    let px = |logical: u32| (f64::from(logical) * scale).round() as u32;
    let available = work.saturating_sub(frame).saturating_sub(px(24)).max(1);
    let size = available.min(px(preferred));
    let margin = work.saturating_sub(size.saturating_add(frame)) / 2;
    (size, size.min(px(minimum)), margin as i32)
}

#[cfg(any(windows, test))]
fn fit_to_work_area(app: &AppHandle) -> tauri::Result<()> {
    use tauri::{PhysicalPosition, PhysicalSize};
    let Some(window) = app.get_webview_window("main") else {
        return Ok(());
    };
    let monitor = match window.current_monitor()? {
        Some(monitor) => monitor,
        None => match window.primary_monitor()? {
            Some(monitor) => monitor,
            None => return Ok(()),
        },
    };
    let work = monitor.work_area();
    if work.size.width == 0 || work.size.height == 0 {
        return Ok(());
    }
    let inner = window.inner_size()?;
    let outer = window.outer_size()?;
    let scale = monitor.scale_factor();
    let (width, min_width, left) = fit_axis(
        work.size.width,
        outer.width.saturating_sub(inner.width),
        scale,
        1360,
        400,
    );
    let (height, min_height, top) = fit_axis(
        work.size.height,
        outer.height.saturating_sub(inner.height),
        scale,
        890,
        520,
    );
    window.set_min_size(Some(PhysicalSize::new(min_width, min_height)))?;
    window.set_size(PhysicalSize::new(width, height))?;
    window.set_position(PhysicalPosition::new(
        work.position.x.saturating_add(left),
        work.position.y.saturating_add(top),
    ))
}

fn workspace_link(url: &tauri::Url) -> Option<String> {
    // Links have exactly one behavior. Never route URL components to a command.
    let (kind, raw) = url.as_str().strip_prefix("tauris://")?.split_once('/')?;
    if !matches!(
        kind,
        "deadline" | "document" | "sheet" | "source" | "project" | "issue" | "note" | "entity"
    ) {
        return None;
    }
    if kind == "project" && raw == "personal" {
        return Some("project/personal".into());
    }
    let raw_id = if let Some((id, query)) = raw.split_once('?') {
        if kind != "source" || query.len() > 256 {
            return None;
        }
        let mut fields = std::collections::HashMap::new();
        for pair in query.split('&') {
            let (key, number) = pair.split_once('=')?;
            if !matches!(
                key,
                "page" | "start" | "end" | "paragraph" | "start_ms" | "end_ms"
            ) || number.len() > 15
                || !number.bytes().all(|byte| byte.is_ascii_digit())
                || fields.insert(key, number.parse::<u64>().ok()?).is_some()
            {
                return None;
            }
        }
        if *fields.get("page")? == 0
            || fields.get("paragraph") == Some(&0)
            || fields
                .get("start")
                .zip(fields.get("end"))
                .is_some_and(|(a, b)| a > b)
            || fields
                .get("start_ms")
                .zip(fields.get("end_ms"))
                .is_some_and(|(a, b)| a > b)
        {
            return None;
        }
        id
    } else {
        raw
    };
    let id = uuid::Uuid::parse_str(raw_id).ok()?.to_string();
    (raw_id == id).then(|| format!("{kind}/{raw}"))
}

struct InitialLink(Mutex<Option<String>>);

fn install_links(app: &AppHandle) -> anyhow::Result<()> {
    let id = app
        .deep_link()
        .get_current()?
        .iter()
        .flatten()
        .find_map(workspace_link);
    app.manage(InitialLink(Mutex::new(id)));
    let handle = app.clone();
    app.deep_link().on_open_url(move |event| {
        if let Some(id) = event.urls().iter().find_map(workspace_link) {
            show_window(&handle);
            let _ = handle.emit("open-item", id);
        }
    });
    Ok(())
}

fn desktop_status(app: &AppHandle) -> anyhow::Result<Value> {
    let notifications = matches!(
        app.notification().permission_state()?,
        PermissionState::Granted
    );
    Ok(json!({
        "chatgpt": cfg!(windows),
        "notifications": notifications,
        "autostart": app.autolaunch().is_enabled()?
    }))
}

// Keep native window decorations and menus in step with the webview.
fn apply_theme(app: &AppHandle, store: &Store) -> anyhow::Result<()> {
    let settings = store.call("get_settings", json!({}), "user")?;
    app.set_theme(match settings["theme"].as_str() {
        Some("dark") => Some(tauri::Theme::Dark),
        Some("light") => Some(tauri::Theme::Light),
        _ => None,
    });
    Ok(())
}

fn send_alert(app: &AppHandle, title: &str, body: &str) -> anyhow::Result<()> {
    // Delivery here means the notification plugin accepted the request. The
    // operating system can still silence it via Focus or Do Not Disturb.
    app.notification()
        .builder()
        .title(title)
        .body(body)
        .show()?;
    Ok(())
}

#[tauri::command]
async fn request(app: AppHandle, action: String, args: Value) -> Result<Value, String> {
    // Neither startup call requires file access or a blocking plugin query.
    if action == "initial_target" {
        let target = app
            .state::<InitialLink>()
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        return Ok(json!(target));
    }
    if action == "show_when_ready" {
        reveal_once(&app);
        return Ok(json!({}));
    }
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<Value> {
        match action.as_str() {
            "native_status" => desktop_status(&app),
            #[cfg(windows)]
            name if name.starts_with("chatgpt_") => {
                app.state::<tunnel::Tunnel>().command(&app, name, &args)
            }
            name if name.starts_with("phone_") => {
                app.state::<tauris::phone::Phone>().command(name, &args)
            }
            "set_autostart" => {
                if args["enabled"]
                    .as_bool()
                    .ok_or_else(|| anyhow::anyhow!("Expected a boolean for enabled"))?
                {
                    app.autolaunch().enable()?;
                } else {
                    app.autolaunch().disable()?;
                }
                desktop_status(&app)
            }
            "test_notification" => {
                send_alert(&app, "Tauris", "Your deadline reminders will appear here.")?;
                Ok(json!({}))
            }
            "hide_window" => {
                if let Some(window) = app.get_webview_window("main") {
                    window.hide()?;
                }
                Ok(json!({}))
            }
            "quit_app" => {
                app.exit(0);
                Ok(json!({}))
            }
            "set_preferences" | "restore_backup" | "restore_point" => {
                let store = app.state::<Arc<Store>>();
                let refresh = matches!(action.as_str(), "restore_backup" | "restore_point")
                    || args.get("theme").is_some();
                let result = store.call(&action, args, "user")?;
                #[cfg(windows)]
                app.state::<tunnel::Tunnel>().refresh();
                if refresh {
                    apply_theme(&app, &store)?;
                }
                Ok(result)
            }
            _ => app.state::<Arc<Store>>().call(&action, args, "user"),
        }
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

fn install_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Tauris", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Tauris", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    let mut tray = TrayIconBuilder::new()
        .tooltip("Tauris")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_window(app),
            "quit" => {
                let _ = app.emit("prepare-quit", ());
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                show_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

fn start_workers(app: AppHandle, store: Arc<Store>) {
    let mut events = store.subscribe();
    let wake = Arc::new(Notify::new());
    app.manage(wake.clone());
    let ui = app.clone();
    let changes = wake.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            let event = match events.recv().await {
                Ok(event) => event,
                // The UI only needs invalidation, not a full event replay.
                Err(RecvError::Lagged(_)) => json!({"actor":"assistant","action":"refresh"}),
                Err(RecvError::Closed) => break,
            };
            if !matches!(
                event["action"].as_str(),
                Some("save_document" | "backup_changed")
            ) {
                changes.notify_one();
            }
            let _ = ui.emit("changed", event);
        }
    });
    tauri::async_runtime::spawn(async move {
        loop {
            let db = store.clone();
            let handle = app.clone();
            let result = tauri::async_runtime::spawn_blocking(move || {
                db.dispatch(&|title, body| send_alert(&handle, title, body).is_ok())
            })
            .await;
            let delay = match result {
                Ok(Ok(seconds)) => seconds,
                error => {
                    eprintln!("Could not dispatch reminders: {error:?}");
                    30
                }
            };
            // Rescan on edits or resume. Bound the wait too, since not all
            // platforms signal resume or advance monotonic timers in sleep.
            let timeout = Duration::from_secs(delay.clamp(1, 60) as u64);
            let _ = tokio::time::timeout(timeout, wake.notified()).await;
        }
    });
}

fn workspace_url(url: &tauri::Url) -> bool {
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    matches!(
        (url.scheme(), url.host_str(), url.port()),
        ("tauri", Some("localhost"), None) | ("http" | "https", Some("tauri.localhost"), None)
    ) || (tauri::is_dev() && url.origin().ascii_serialization() == "http://127.0.0.1:1420")
}

fn startup_error(message: &str) {
    eprintln!("Tauris could not start. {message}");
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        let body: Vec<u16> = message.encode_utf16().chain([0]).collect();
        let title: Vec<u16> = "Tauris could not start".encode_utf16().chain([0]).collect();
        // SAFETY: both strings are NUL-terminated and live for the entire
        // synchronous dialog. Startup errors may precede window creation.
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                body.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONERROR,
            );
        }
    }
}

fn open_workspace(directory: &std::path::Path) -> anyhow::Result<Store> {
    Store::open_for_host(directory).map_err(|error| {
        if error.is::<std::fs::TryLockError>() {
            anyhow::anyhow!(
                "Another copy of Tauris is using this workspace.\n\n\
                 If the browser version is running, stop its server with Ctrl+C in the terminal. \
                 If another desktop copy is running, choose Quit Tauris from its tray menu. \
                 Then open Tauris again.\n\nWorkspace folder\n{}",
                directory.display()
            )
        } else {
            error
        }
    })
}

fn setup_desktop(app: &mut tauri::App) -> anyhow::Result<()> {
    let store = Arc::new(open_workspace(&tauris::data_dir())?);
    if !store.in_recovery() && tauris::start_bridge(store.clone())? {
        let startup = app.autolaunch();
        if !startup.is_enabled().unwrap_or(false) {
            if let Err(error) = startup.enable() {
                eprintln!("Could not enable Tauris startup at sign-in: {error}");
            }
        }
    }
    #[cfg(windows)]
    app.manage(tunnel::Tunnel::new(store.clone()));
    app.manage(tauris::phone::Phone::new(store.clone()));
    app.manage(store.clone());
    let handle = app.handle().clone();
    #[cfg(any(windows, test))]
    if let Err(error) = fit_to_work_area(&handle) {
        eprintln!("Could not adjust the initial window size: {error}");
    }
    apply_theme(&handle, &store)?;
    install_links(&handle)?;
    install_tray(&handle)?;
    let alerts = handle.clone();
    app.notification()
        .on_action(move |_| show_window(&alerts))?;
    start_workers(handle.clone(), store.clone());
    store.start_maintenance()?;
    // A frontend initialization error must never strand a hidden window.
    if handle.state::<StartupWindow>().0.load(Ordering::Acquire) {
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            reveal_once(&handle);
        });
    }
    Ok(())
}

fn main() {
    let background = std::env::args_os().any(|arg| arg == "--background");
    tauri::Builder::default()
        .manage(StartupWindow(AtomicBool::new(!background)))
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if !args.iter().any(|arg| arg == "--background") {
                show_window(app)
            }
        }))
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .arg("--background")
                .build(),
        )
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(
            tauri::plugin::Builder::<tauri::Wry>::new("local-navigation")
                .on_navigation(|_, url| workspace_url(url))
                .build(),
        )
        .invoke_handler(tauri::generate_handler![request])
        .setup(|app| {
            if let Err(error) = setup_desktop(app) {
                startup_error(&format!("{error:#}"));
                app.handle().exit(1);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                // The editor acknowledges only after outstanding saves finish.
                api.prevent_close();
                let _ = window.emit("prepare-close", ());
            }
        })
        .build(tauri::generate_context!())
        .unwrap_or_else(|error| {
            startup_error(&error.to_string());
            std::process::exit(1)
        })
        .run(|app, event| match event {
            #[cfg(windows)]
            RunEvent::Exit => {
                if let Some(tunnel) = app.try_state::<tunnel::Tunnel>() {
                    tunnel.shutdown();
                }
            }
            RunEvent::Resumed => {
                #[cfg(windows)]
                if app.try_state::<tunnel::Tunnel>().is_some() {
                    let handle = app.clone();
                    tauri::async_runtime::spawn_blocking(move || {
                        handle.state::<tunnel::Tunnel>().refresh()
                    });
                }
                if let Some(wake) = app.try_state::<Arc<Notify>>() {
                    wake.notify_one();
                }
            }
            RunEvent::ExitRequested {
                api, code: None, ..
            } => {
                api.prevent_exit();
                let _ = app.emit("prepare-quit", ());
            }
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { .. } => show_window(app),
            _ => {}
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_busy_workspace_explains_how_to_stop_the_other_host() -> anyhow::Result<()> {
        let folder = tempfile::tempdir()?;
        let _web = Store::open(folder.path())?;
        let error = open_workspace(folder.path())
            .err()
            .expect("second host must fail");
        assert!(error.to_string().contains("Ctrl+C"));
        assert!(error.to_string().contains("Quit Tauris"));
        Ok(())
    }

    #[test]
    fn startup_size_respects_scaling_taskbar_borders_and_small_monitors() {
        assert_eq!(fit_axis(2560, 16, 1.25, 1360, 400), (1700, 500, 422));
        for scale in [1., 1.25, 1.5, 2.] {
            for work in [480, 720, 768, 1040, 1440] {
                let (content, min, top) = fit_axis(work, 38, scale, 890, 520);
                assert!(min <= content && min >= 1);
                assert!(content + 38 + 2 * top as u32 <= work);
                assert!(top >= 12);
            }
        }
    }

    #[test]
    fn accepts_only_direct_canonical_workspace_links() {
        let id = uuid::Uuid::new_v4().to_string();
        let link = format!("tauris://deadline/{id}");
        for kind in [
            "deadline", "document", "sheet", "source", "project", "issue", "note", "entity",
        ] {
            let route = format!("{kind}/{id}");
            assert_eq!(
                workspace_link(&format!("tauris://{route}").parse().unwrap()),
                Some(route)
            );
        }
        assert_eq!(
            workspace_link(&"tauris://project/personal".parse().unwrap()),
            Some("project/personal".to_string())
        );
        let anchor = format!("source/{id}?page=1&start=4&end=10&paragraph=2&start_ms=33&end_ms=89");
        assert_eq!(
            workspace_link(&format!("tauris://{anchor}").parse().unwrap()),
            Some(anchor)
        );
        for invalid in [
            format!("tauris://source/{id}?page=1&page=2"),
            format!("tauris://source/{id}?page=1&action=delete"),
            format!("tauris://source/{id}?page=0"),
            format!("tauris://source/{id}?page=1&start=5&end=4"),
            format!("tauris://source/{id}?page=1&end_ms=-1"),
            format!("{link}?action=delete"),
            format!("tauris://files/{id}"),
            format!("https://deadline/{id}"),
            format!("{link}/edit"),
            "tauris://deadline/foo".into(),
            "tauris://source/personal".into(),
            format!("tauris://issue/{id}#resolve"),
        ] {
            assert!(workspace_link(&invalid.parse().unwrap()).is_none());
        }
    }

    #[test]
    fn navigation_keeps_untrusted_websites_out_of_the_app() {
        for url in ["tauri://localhost/", "http://tauri.localhost/document/1"] {
            assert!(workspace_url(&url.parse().unwrap()));
        }
        for url in [
            "https://example.org/",
            "https://tauri.localhost.example.org/",
            "https://tauri.localhost@example.org/",
            "http://tauri.localhost:3000/",
            "file:///unrelated",
            "http://127.0.0.1:3000/",
        ] {
            assert!(!workspace_url(&url.parse().unwrap()));
        }
    }
}
