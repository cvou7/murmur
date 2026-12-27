//! "Save image": asks where, then writes the picture the user right-clicked. It writes a PNG to a `.png` path, nothing else.

use std::path::Path;
use tauri_plugin_dialog::DialogExt;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let png = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("png"));
    if !path.is_absolute() || !png || !bytes.starts_with(PNG) {
        return Err("only a PNG picture can be saved, to a .png file".into());
    }
    std::fs::write(path, bytes).map_err(|e| format!("couldn't save the picture: {e}"))
}

/// The body is the picture; the `name` header is the suggested file name,
/// percent-encoded. The save dialog is opened here, so the page never says
/// where a file goes. `false` when the dialog was closed.
#[tauri::command]
pub async fn save_image(
    window: tauri::WebviewWindow,
    request: tauri::ipc::Request<'_>,
) -> Result<bool, String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("no picture was sent".into());
    };
    let name = request
        .headers()
        .get("name")
        .and_then(|v| v.to_str().ok())
        .and_then(decode)
        .unwrap_or_else(|| "Cover.png".into());
    let Some(path) = window
        .dialog()
        .file()
        .set_parent(&window)
        .set_file_name(name)
        .add_filter("PNG picture", &["png"])
        .blocking_save_file()
    else {
        return Ok(false);
    };
    let path = path.into_path().map_err(|e| e.to_string())?;
    write(&path, bytes).map(|()| true)
}

fn decode(s: &str) -> Option<String> {
    let mut out = Vec::with_capacity(s.len());
    let mut bytes = s.bytes();
    while let Some(b) = bytes.next() {
        if b != b'%' {
            out.push(b);
            continue;
        }
        let hex = [bytes.next()?, bytes.next()?];
        out.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_only_a_png_to_a_png_path() {
        let dir = std::env::temp_dir().join(format!("murmur-picture-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut png = PNG.to_vec();
        png.push(0);
        write(&dir.join("a.PNG"), &png).unwrap();
        assert!(write(&dir.join("a.exe"), &png).is_err());
        assert!(write(&dir.join("b.png"), b"MZ").is_err());
        assert!(write(Path::new("c.png"), &png).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reads_an_encoded_name() {
        assert_eq!(decode("C%3A%5C%C3%A9.png").as_deref(), Some("C:\\é.png"));
        assert_eq!(decode("%zz"), None);
    }
}
