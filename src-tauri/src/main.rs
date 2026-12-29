// Prevents additional console window on Windows in release
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assistant;
mod backup;
mod books;
mod cloud;
mod commands;
mod relay;
mod server;
mod session;
mod tray;
mod update;

use commands::{
    crypto_change_password, crypto_disable_password, crypto_enable_password, crypto_status,
    crypto_unlock, get_app_version, get_server_address, reset_database, set_server_port,
};
use tauri::Manager;
use tauri::PhysicalSize;

fn main() {
    if assistant::serve_if_asked() {
        return;
    }

    // Initialize tracing for the Tauri process
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive("maravilla_konto=info".parse().unwrap()),
        )
        .init();

    // Leak the runtime so it outlives the Tauri event loop.
    // The embedded Axum server runs as a spawned task that needs
    // the runtime alive for the entire application lifetime.
    let rt: &'static tokio::runtime::Runtime = Box::leak(Box::new(
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_stack_size(8 * 1024 * 1024)
            .build()
            .expect("Failed to build tokio runtime"),
    ));

    let _guard = rt.enter();

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                // Forward --experimental flag from second instance
                if args.iter().any(|a| a == "--experimental") {
                    let _ = window.eval("localStorage.setItem('konto_experimental','true');location.reload()");
                }
            }
            tray::show(app);
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_window_state::Builder::new().build())
        .plugin(tauri_plugin_store::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            get_server_address,
            get_app_version,
            reset_database,
            crypto_status,
            crypto_unlock,
            crypto_enable_password,
            crypto_change_password,
            crypto_disable_password,
            backup::backup_status,
            backup::backup_create,
            backup::backup_choose,
            backup::backup_inspect,
            backup::backup_restore,
            backup::restart_app,
            assistant::assistant_list,
            assistant::assistant_connect,
            assistant::assistant_disconnect,
            assistant::assistant_take_page,
            assistant::assistant_sign_in,
            tray::window_stays,
            tray::window_set_stays,
            tray::window_put_away,
            tray::window_menu_texts,
            cloud::cloud_status,
            cloud::cloud_connect,
            cloud::cloud_take_event,
            cloud::cloud_use,
            cloud::cloud_disconnect,
            cloud::cloud_copy_books,
            cloud::cloud_resume_local,
            update::update_check,
            update::update_install
        ])
        .on_window_event(tray::on_window_event)
        .setup(move |app| {
            // NOTE: nothing in here may panic. macOS runs `setup` from
            // `applicationDidFinishLaunching`, an Objective-C callback a Rust
            // panic cannot unwind out of, so a panic aborts the process on the
            // spot — no window, no message, just a crash report. Boot failures
            // are recorded instead and rendered by the frontend.
            let app_data_dir = match app.path().app_data_dir() {
                Ok(dir) => Some(dir),
                Err(e) => {
                    let msg = format!("Failed to get app data directory: {e}");
                    tracing::error!("{msg}");
                    server::set_boot_error(msg);
                    None
                }
            };

            // Resolve the encryption key and (unless locked behind a master
            // password) start the embedded Axum server.
            if let Some(dir) = app_data_dir.as_ref() {
                match server::init(rt, dir.clone()) {
                    Ok(server::InitOutcome::Ready(port)) => {
                        set_server_port(port);
                        tracing::info!("Maravilla Konto started, server on port {port}");
                    }
                    Ok(server::InitOutcome::Locked) => {
                        tracing::info!("Awaiting master password; server not yet started");
                    }
                    Err(e) => {
                        tracing::error!("Startup failed: {e}");
                        server::set_boot_error(e);
                    }
                }
            }

            cloud::listen(app.handle());
            if let Err(e) = tray::init(app.handle()) {
                tracing::error!("No icon in the menu bar: {e}");
            }
            if let Some(dir) = app_data_dir.as_ref() {
                assistant::start(app.handle(), rt, dir);
            }

            // Forward --experimental CLI flag to the frontend via localStorage
            let experimental = std::env::args().any(|a| a == "--experimental");

            // The window is created regardless of the outcome above: it is what
            // shows the user the error when startup failed.
            if let Some(window) = app.get_webview_window("main") {
                if experimental {
                    let _ = window.eval("localStorage.setItem('konto_experimental','true')");
                }

                // On first launch, size window relative to monitor.
                // On subsequent launches, tauri_plugin_window_state restores saved size.
                if let Some(dir) = app_data_dir.as_ref() {
                    let marker = dir.join(".window-initialized");
                    if !marker.exists() {
                        resize_to_monitor(&window);
                        std::fs::write(&marker, "").ok();
                    }
                }

                apply_vibrancy(&window);
            }

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("Error while starting Maravilla Konto")
        .run(|_app, _event| {
            // A click on the icon in the Dock brings the hidden window back.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { has_visible_windows: false, .. } = _event {
                tray::show(_app);
            }
        });
}

/// Resize the window to ~80% of the current monitor, clamped to sensible bounds.
fn resize_to_monitor(window: &tauri::WebviewWindow) {
    let monitor = match window.current_monitor() {
        Ok(Some(m)) => m,
        _ => return,
    };

    let PhysicalSize { width, height } = *monitor.size();
    let scale = monitor.scale_factor();

    // Convert to logical pixels
    let logical_w = width as f64 / scale;
    let logical_h = height as f64 / scale;

    // 80% of screen, clamped between min (960x600) and max (1600x1000)
    let w = (logical_w * 0.80).clamp(960.0, 1600.0);
    let h = (logical_h * 0.85).clamp(600.0, 1000.0);

    let _ = window.set_size(tauri::LogicalSize::new(w, h));
    let _ = window.center();
}

#[allow(unused_variables)]
fn apply_vibrancy(window: &tauri::WebviewWindow) {
    #[cfg(target_os = "macos")]
    {
        use window_vibrancy::{apply_vibrancy, NSVisualEffectMaterial};
        // Use native corner radius so the actual window surface is rounded,
        // not just the HTML content.
        let _ = apply_vibrancy(window, NSVisualEffectMaterial::Sidebar, None, Some(14.0));
    }

    #[cfg(target_os = "windows")]
    {
        use window_vibrancy::apply_mica;
        let _ = apply_mica(window, None);
    }
}
