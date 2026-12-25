//! System tray: with `keep_in_tray`, closing the window hides it to the
//! tray so the preview server and AI requests keep running, and "終了" in
//! the tray menu quits the app. Otherwise (the default) closing quits
//! (after the UI confirms that nothing is in progress) and the tray icon is
//! hidden.

use serde::{Deserialize, Serialize};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WindowEvent};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_notification::NotificationExt;

use crate::error::{Error, Result};
use crate::settings;

const TRAY_ID: &str = "main";
/// Passed when Windows starts the app at sign-in (registered from the app
/// settings, only together with `keep_in_tray`).
pub const AUTOSTART_ARG: &str = "--autostart";
/// Sent to the UI when the window is closed without `keep_in_tray`.
const EVENT_CLOSE_REQUESTED: &str = "close-requested";

pub fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub fn setup(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "ZWA CMS を開く", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "終了", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quit])?;

    let mut tray = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("ZWA CMS")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    let tray = tray.build(app)?;
    if quit_on_close(app) {
        tray.set_visible(false)?;
    } else if std::env::args().any(|a| a == AUTOSTART_ARG)
        && let Some(window) = app.get_webview_window("main")
    {
        log::info!("started at sign-in; staying in the tray");
        window.hide()?;
    }
    Ok(())
}

fn quit_on_close(app: &AppHandle) -> bool {
    !settings::load(app).is_ok_and(|s| s.keep_in_tray)
}

/// Hide the main window instead of closing it, or let the UI decide
/// whether to quit (it asks first when work would be lost).
pub fn on_window_event(window: &tauri::Window, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { api, .. } = event
        && window.label() == "main"
    {
        api.prevent_close();
        if quit_on_close(window.app_handle()) {
            let _ = window.app_handle().emit(EVENT_CLOSE_REQUESTED, ());
        } else {
            let _ = window.hide();
        }
    }
}

/// Shows a desktop notification (AI or publishing finished) if the main
/// window is hidden or minimized
/// (and notifications are not turned off).
pub fn notify_if_hidden(app: &AppHandle, title: &str, body: &str) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let hidden = !window.is_visible().unwrap_or(true) || window.is_minimized().unwrap_or(false);
    if !hidden || settings::load(app).is_ok_and(|s| s.notify_off) {
        return;
    }
    let _ = app.notification().builder().title(title).body(body).show();
}

#[derive(Serialize, Deserialize)]
pub struct WindowPrefs {
    keep_in_tray: bool,
    /// Start in the tray when signing in to Windows. The OS registration
    /// is the source of truth; only with `keep_in_tray`.
    #[serde(default)]
    autostart: bool,
    notify_off: bool,
    #[serde(default)]
    sound_off: bool,
    #[serde(default)]
    update_check_off: bool,
}

#[tauri::command]
pub fn window_prefs_get(app: AppHandle) -> Result<WindowPrefs> {
    let s = settings::load(&app)?;
    Ok(WindowPrefs {
        keep_in_tray: s.keep_in_tray,
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
        notify_off: s.notify_off,
        sound_off: s.sound_off,
        update_check_off: s.update_check_off,
    })
}

#[tauri::command]
pub fn window_prefs_set(app: AppHandle, prefs: WindowPrefs) -> Result<()> {
    let mut s = settings::load(&app)?;
    s.keep_in_tray = prefs.keep_in_tray;
    s.notify_off = prefs.notify_off;
    s.sound_off = prefs.sound_off;
    s.update_check_off = prefs.update_check_off;
    settings::save(&app, &s)?;
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        tray.set_visible(prefs.keep_in_tray)?;
    }
    // Started without a window, the app needs the tray to be reachable.
    let autostart = prefs.autostart && prefs.keep_in_tray;
    let launch = app.autolaunch();
    if autostart != launch.is_enabled().unwrap_or(false) {
        let done = if autostart { launch.enable() } else { launch.disable() };
        done.map_err(|e| Error::Invalid(format!("スタートアップの登録を変更できませんでした: {e}")))?;
    }
    Ok(())
}

/// Plays the system sound for a dialog: `warning` (Windows' "Exclamation")
/// or `info` ("Asterisk"), as message boxes do. Silent elsewhere or when
/// turned off.
#[tauri::command]
pub fn play_sound(app: AppHandle, kind: String) {
    if settings::load(&app).is_ok_and(|s| s.sound_off) {
        return;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
        use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONASTERISK, MB_ICONWARNING};
        let style = if kind == "warning" {
            MB_ICONWARNING
        } else {
            MB_ICONASTERISK
        };
        // SAFETY: MessageBeep takes a plain flag and only queues a sound.
        unsafe {
            MessageBeep(style);
        }
    }
    #[cfg(not(windows))]
    let _ = kind;
}

/// Opens the folder the log plugin writes to (see `lib.rs`).
#[tauri::command]
pub fn log_dir_open(app: AppHandle) -> crate::error::Result<()> {
    let dir = app.path().app_log_dir()?;
    std::fs::create_dir_all(&dir)?;
    tauri_plugin_opener::open_path(&dir, None::<&str>).map_err(|e| crate::error::Error::Invalid(e.to_string()))
}

/// Quits after the UI has confirmed (see `on_window_event`).
#[tauri::command]
pub fn app_quit(app: AppHandle) {
    app.exit(0);
}
