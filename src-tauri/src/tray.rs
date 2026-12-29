//! Keeps Konto available after its window is closed: for assistants, or because
//! people want it. The icon in the menu bar or taskbar opens the window again.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WindowEvent};

use crate::session::{self, State};
use crate::{assistant, server};

const ID: &str = "konto";

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    /// Chosen by the user; an assistant that is connected does the same.
    stay: bool,
    /// The user has been told that closing does not end Konto.
    told: bool,
}

fn file() -> Option<PathBuf> {
    Some(server::context().ok()?.1.join("window.json"))
}

fn load() -> Settings {
    let read = || serde_json::from_slice(&std::fs::read(file()?).ok()?).ok();
    read().unwrap_or_default()
}

fn save(settings: &Settings) -> Result<(), String> {
    let text = serde_json::to_vec(settings).map_err(|e| e.to_string())?;
    std::fs::write(file().ok_or("no folder")?, text).map_err(|e| e.to_string())
}

fn stays() -> bool {
    load().stay || server::context().is_ok_and(|(_, data)| assistant::any_connected(data))
}

pub fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

pub fn init(app: &AppHandle) -> tauri::Result<()> {
    let mut tray = TrayIconBuilder::with_id(ID)
        .tooltip("Maravilla Konto")
        .menu(&menu(app, "Open Konto", "Quit Konto")?)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show(app),
            "quit" => app.exit(0),
            _ => {}
        });
    if cfg!(windows) {
        // There a click opens the program and only a right click the menu.
        tray = tray.show_menu_on_left_click(false).on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show(tray.app_handle());
            }
        });
    }
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?.set_visible(stays())
}

fn menu(app: &AppHandle, open: &str, quit: &str) -> tauri::Result<Menu<tauri::Wry>> {
    let open = MenuItem::with_id(app, "open", open, true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", quit, true, None::<&str>)?;
    Menu::with_items(app, &[&open, &quit])
}

/// Shows the icon only while closing the window does not end Konto.
pub fn refresh(app: &AppHandle) {
    if let Some(tray) = app.tray_by_id(ID) {
        let _ = tray.set_visible(stays());
    }
}

/// Closing the window hides it if Konto is to stay. The first time, the screens
/// explain that; if they do not answer, closing again hides it anyway.
pub fn on_window_event(window: &tauri::Window, event: &WindowEvent) {
    static ASKED: AtomicBool = AtomicBool::new(false);
    let WindowEvent::CloseRequested { api, .. } = event else { return };
    let works = matches!(session::state(), State::Running(_) | State::Locked);
    // Without the icon nobody could get the window back.
    let icon = window.app_handle().tray_by_id(ID).is_some();
    if window.label() != "main" || !works || !icon || !stays() {
        return;
    }
    api.prevent_close();
    if load().told || ASKED.swap(true, Ordering::Relaxed) {
        let _ = window.hide();
    } else {
        let _ = window.emit("window-stays", ());
    }
}

#[tauri::command]
pub fn window_stays() -> bool {
    load().stay
}

#[tauri::command]
pub fn window_set_stays(app: AppHandle, stay: bool) -> Result<(), String> {
    save(&Settings { stay, ..load() })?;
    refresh(&app);
    Ok(())
}

/// The answer to the explanation: `quit`, or stay without the window.
#[tauri::command]
pub fn window_put_away(window: tauri::Window, quit: bool) -> Result<(), String> {
    if quit {
        window.app_handle().exit(0);
        return Ok(());
    }
    save(&Settings { told: true, ..load() })?;
    window.hide().map_err(|e| e.to_string())
}

/// The screens know the language.
#[tauri::command]
pub fn window_menu_texts(app: AppHandle, open: String, quit: String, choose: String) -> Result<(), String> {
    assistant::set_choose_text(choose);
    let Some(tray) = app.tray_by_id(ID) else { return Ok(()) };
    let menu = menu(&app, &open, &quit).map_err(|e| e.to_string())?;
    tray.set_menu(Some(menu)).map_err(|e| e.to_string())
}
