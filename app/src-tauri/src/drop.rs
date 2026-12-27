//! The real paths of music files dragged in from the computer.
//!
//! Tauri's own file drop is off (`dragDropEnabled: false`), because with it on
//! the web view's drag and drop (songs onto playlists, reordering) stops
//! working on Windows. With it off the page only gets the files' contents,
//! never their paths. WebView2 can hand the paths over though: the page posts
//! the dropped files with `chrome.webview.postMessageWithAdditionalObjects`,
//! and this turns each into its path and sends the list back as a
//! `dropped-paths` event, with the id the page gave. Only files the user
//! dropped can be sent this way. Other systems get no paths (the page then
//! uploads the files instead).

#[cfg(windows)]
pub fn setup(window: &tauri::WebviewWindow) {
    use tauri::{Emitter, Manager};
    use webview2_com::take_pwstr;
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2File, ICoreWebView2WebMessageReceivedEventArgs2,
    };
    use webview2_com::WebMessageReceivedEventHandler;
    use windows::core::{Interface, PWSTR};

    let app = window.app_handle().clone();
    let result = window.with_webview(move |wv| unsafe {
        let Ok(core) = wv.controller().CoreWebView2() else {
            return;
        };
        let handler = WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else {
                return Ok(());
            };
            // Messages without files (Tauri's own) are none of ours.
            let Ok(args2) = args.cast::<ICoreWebView2WebMessageReceivedEventArgs2>() else {
                return Ok(());
            };
            let Ok(objects) = args2.AdditionalObjects() else {
                return Ok(());
            };
            let mut count = 0u32;
            if objects.Count(&mut count).is_err() || count == 0 {
                return Ok(());
            }
            let mut message = PWSTR::null();
            if args.TryGetWebMessageAsString(&mut message).is_err() {
                return Ok(());
            }
            let id = take_pwstr(message);
            let mut paths = Vec::new();
            for i in 0..count {
                let Ok(item) = objects.GetValueAtIndex(i) else {
                    continue;
                };
                let Ok(file) = item.cast::<ICoreWebView2File>() else {
                    continue;
                };
                let mut path = PWSTR::null();
                if file.Path(&mut path).is_ok() {
                    paths.push(take_pwstr(path));
                }
            }
            let _ = app.emit(
                "dropped-paths",
                serde_json::json!({ "id": id, "paths": paths }),
            );
            Ok(())
        }));
        let mut token = Default::default();
        let _ = core.add_WebMessageReceived(&handler, &mut token);
    });
    if let Err(e) = result {
        eprintln!("dropped files keep no paths: {e}");
    }
}

#[cfg(not(windows))]
pub fn setup(_window: &tauri::WebviewWindow) {}
