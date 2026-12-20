#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde_json::{json, Value};
use std::{
    sync::{Arc, Mutex},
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

fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn workspace_link(url: &tauri::Url) -> Option<String> {
    // Links have exactly one behavior. Never route URL components to a command.
    let (kind, raw) = url.as_str().strip_prefix("tauris://")?.split_once('/')?;
    if !matches!(
        kind,
        "deadline" | "document" | "sheet" | "source" | "project" | "issue" | "note"
    ) {
        return None;
    }
    if kind == "project" && raw == "personal" {
        return Some("project/personal".into());
    }
    let id = uuid::Uuid::parse_str(raw).ok()?.to_string();
    (raw == id).then(|| format!("{kind}/{id}"))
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
        "notifications": notifications,
        "autostart": app.autolaunch().is_enabled()?,
        "initial_target":app.state::<InitialLink>().0.lock().unwrap_or_else(|e|e.into_inner()).take()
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
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<Value> {
        match action.as_str() {
            "native_status" => desktop_status(&app),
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
            "set_preferences" | "restore_backup" => {
                let store = app.state::<Arc<Store>>();
                let refresh = action == "restore_backup" || args.get("theme").is_some();
                let result = store.call(&action, args, "user")?;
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
            if event["action"] != "save_document" {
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

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            show_window(app)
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
            let store = Arc::new(Store::open(&tauris::data_dir())?);
            tauris::start_bridge(store.clone())?;
            app.manage(store.clone());
            let handle = app.handle().clone();
            apply_theme(&handle, &store)?;
            install_links(&handle)?;
            install_tray(&handle)?;
            let alerts = handle.clone();
            app.notification()
                .on_action(move |_| show_window(&alerts))?;
            start_workers(handle.clone(), store);
            if !std::env::args_os().any(|arg| arg == "--background") {
                show_window(&handle);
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
        .expect("failed to start Tauris")
        .run(|app, event| match event {
            RunEvent::Resumed => {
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
    fn accepts_only_direct_canonical_workspace_links() {
        let id = uuid::Uuid::new_v4().to_string();
        let link = format!("tauris://deadline/{id}");
        for kind in [
            "deadline", "document", "sheet", "source", "project", "issue", "note",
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
        for invalid in [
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
