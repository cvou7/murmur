//! Murmur's desktop shell. It shows the web UI and makes sure the backend is
//! running; all data and playback live in the backend.

mod backend;
mod close;
mod drop;
mod media;
mod open;
mod picture;
mod shell_log;
mod startup;
mod update;

use tauri::{Manager, RunEvent};

/// The web view keeps its storage (panel sizes and other view state) in a folder
/// named after the app identifier. After the rename that name changed, so an old
/// folder is renamed before the window opens. If that can't be done the view
/// state starts fresh; nothing is deleted.
fn carry_over_view_state() {
    // A trial build has its own identifier and takes nothing over.
    if backend::TRIAL {
        return;
    }
    let Some(base) = dirs::data_local_dir() else {
        return;
    };
    let new = base.join("app.murmur.desktop");
    if new.exists() {
        return;
    }
    for old in ["app.strata.desktop", "app.yayue.desktop"].map(|n| base.join(n)) {
        if old.is_dir() {
            let _ = std::fs::rename(old, new);
            return;
        }
    }
}

pub fn run() {
    carry_over_view_state();
    let minimized = startup::start_minimized(std::env::args_os());
    let mut context = tauri::generate_context!();
    if minimized {
        // Made hidden and unfocused, so it goes to the taskbar without first
        // covering what the user is doing.
        for window in &mut context.config_mut().app.windows {
            window.visible = false;
            window.focus = false;
        }
    }
    tauri::Builder::default()
        // The save dialog for exporting playlists; the backend writes the file.
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        // Song, artist and album pages open in the browser (see open.rs).
        .plugin(tauri_plugin_opener::init())
        // In-app updates, in builds that were given a key (see update.rs).
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(backend::Backend::default())
        .manage(media::Media::default())
        .setup(move |app| {
            shell_log::watch_main_loop(app.handle().clone());
            media::setup(app);
            if let Some(w) = app.get_webview_window("main") {
                drop::setup(&w);
                if minimized {
                    let _ = w.show();
                    let _ = w.minimize();
                }
            }
            Ok(())
        })
        .on_window_event(close::on_window_event)
        .invoke_handler(tauri::generate_handler![
            backend::ensure_backend,
            backend::restart_backend,
            media::media_update,
            open::open_page,
            open::open_link,
            picture::save_image,
            update::app_info,
            update::update_check,
            update::update_install,
            startup::startup_state,
            startup::set_startup
        ])
        .build(context)
        .expect("error while starting Murmur")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                app.state::<backend::Backend>().stop();
            }
        });
}
