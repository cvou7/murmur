//! Opening a song's, artist's or album's own page on YouTube or SoundCloud in
//! the user's browser. Only https links to those sites are opened: the UI
//! can't use this to open anything else, such as a file or another program.

use tauri::Url;
use tauri_plugin_opener::OpenerExt;

const SITES: &[&str] = &[
    "youtube.com",
    "www.youtube.com",
    "m.youtube.com",
    "music.youtube.com",
    "youtu.be",
    "soundcloud.com",
    "www.soundcloud.com",
    "m.soundcloud.com",
    "on.soundcloud.com",
];

/// The one Last.fm page that opens: where the user allows Murmur to
/// connect to their account.
const LASTFM_HOST: &str = "www.last.fm";
const LASTFM_PATH: &str = "/api/auth/";

/// The link, if it's one the browser may be sent to.
fn allowed(url: &str) -> Option<Url> {
    let u = Url::parse(url).ok()?;
    let host = u.host_str()?.to_ascii_lowercase();
    let plain = u.scheme() == "https"
        && u.username().is_empty()
        && u.password().is_none()
        && u.port().is_none();
    let ok = SITES.contains(&host.as_str()) || (host == LASTFM_HOST && u.path() == LASTFM_PATH);
    (plain && ok).then_some(u)
}

/// Any plain https web page: an artist's links (Bandcamp, Instagram,
/// MusicBrainz, their own site), which come from MusicBrainz or the user.
/// Still never a file, another program or a link with a sign-in or a port.
fn web_page(url: &str) -> Option<Url> {
    let u = Url::parse(url).ok()?;
    let host = u.host_str()?;
    let plain = u.scheme() == "https"
        && u.username().is_empty()
        && u.password().is_none()
        && u.port().is_none()
        && host.contains('.')
        && host.parse::<std::net::IpAddr>().is_err()
        && !host
            .trim_start_matches('[')
            .starts_with(|c: char| c.is_ascii_digit() || c == ':');
    plain.then_some(u)
}

#[tauri::command]
pub fn open_link(app: tauri::AppHandle, url: String) -> Result<(), String> {
    let u = web_page(&url).ok_or("only https web pages can be opened")?;
    app.opener()
        .open_url(u.as_str(), None::<&str>)
        .map_err(|e| format!("couldn't open the browser: {e}"))
}

#[tauri::command]
pub fn open_page(app: tauri::AppHandle, url: String) -> Result<(), String> {
    let u =
        allowed(&url).ok_or("only YouTube, SoundCloud and Last.fm's sign-in page can be opened")?;
    app.opener()
        .open_url(u.as_str(), None::<&str>)
        .map_err(|e| format!("couldn't open the browser: {e}"))
}

#[cfg(test)]
mod tests {
    use super::{allowed, web_page};

    #[test]
    fn artist_links_open_only_as_web_pages() {
        assert!(web_page("https://alyx.bandcamp.com/").is_some());
        assert!(web_page("https://musicbrainz.org/artist/x").is_some());
        for bad in [
            "http://alyx.bandcamp.com/",
            "file:///C:/Windows/System32/calc.exe",
            "https://user@site.example/",
            "https://site.example:8443/",
            "https://127.0.0.1/",
            "https://localhost/",
            "calc.exe",
        ] {
            assert!(web_page(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn only_youtube_and_soundcloud_pages_open() {
        assert!(allowed("https://music.youtube.com/watch?v=dQw4w9WgXcQ").is_some());
        assert!(allowed("https://soundcloud.com/artist/song").is_some());
        assert!(allowed("https://www.youtube.com/channel/UC123").is_some());
        assert!(allowed("https://www.last.fm/api/auth/?api_key=k&token=t").is_some());
        assert!(allowed("https://www.last.fm/user/someone").is_none());
        assert!(allowed("https://last.fm/api/auth/").is_none());
        for bad in [
            "http://youtube.com/watch?v=x",
            "https://youtube.com.evil.example/x",
            "https://evil.example/?u=youtube.com",
            "file:///C:/Windows/System32/calc.exe",
            "https://user@soundcloud.com/a",
            "https://soundcloud.com:8443/a",
            "calc.exe",
        ] {
            assert!(allowed(bad).is_none(), "{bad}");
        }
    }
}
