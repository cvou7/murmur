//! Spotify's public embed page (`open.spotify.com/embed/<kind>/<id>`).
//!
//! The page carries its data in `<script id="__NEXT_DATA__">`, at
//! `props.pageProps.state.data.entity`: the title, a subtitle (the user of a
//! playlist, the artist of an album), the cover, and `trackList` with each
//! song's title, its artists joined by ", " (`subtitle`) and its length in
//! milliseconds. It lists at most 100 songs and says nothing about the rest.

use serde_json::Value;

use crate::source::{Playlist, SourceTrack};

/// The JSON inside `<script id="__NEXT_DATA__" …>…</script>`.
pub fn next_data(html: &str) -> Option<Value> {
    let at = html.find("id=\"__NEXT_DATA__\"")?;
    let start = at + html[at..].find('>')? + 1;
    let end = start + html[start..].find("</script>")?;
    serde_json::from_str(&html[start..end]).ok()
}

fn s<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn https(u: &str) -> Option<String> {
    u.starts_with("https://").then(|| u.to_string())
}

/// The biggest cover: `coverArt.sources` on playlists, else
/// `visualIdentity.image` (albums).
fn cover(e: &Value) -> Option<String> {
    let biggest = |list: Option<&Vec<Value>>, w: &str| {
        list?
            .iter()
            .filter_map(|i| {
                Some((
                    i.get(w).and_then(Value::as_u64).unwrap_or(0),
                    https(s(i, "url")?)?,
                ))
            })
            .max_by_key(|(w, _)| *w)
            .map(|(_, u)| u)
    };
    biggest(
        e.pointer("/coverArt/sources").and_then(Value::as_array),
        "width",
    )
    .or_else(|| {
        biggest(
            e.pointer("/visualIdentity/image").and_then(Value::as_array),
            "maxWidth",
        )
    })
}

pub fn parse(html: &str) -> Option<Playlist> {
    let root = next_data(html)?;
    let e = root.pointer("/props/pageProps/state/data/entity")?;
    let list = e.get("trackList")?.as_array()?;
    let is_album = s(e, "type") == Some("album");
    let album_name = s(e, "title").or_else(|| s(e, "name")).map(str::to_string);
    let mut tracks = Vec::new();
    for t in list {
        if s(t, "entityType").is_some_and(|k| k != "track") {
            continue;
        }
        let Some(title) = s(t, "title") else { continue };
        let artists: Vec<String> = s(t, "subtitle")
            .map(|a| {
                a.split(',')
                    .map(|p| p.trim_matches(|c: char| c.is_whitespace()))
                    .filter(|a| !a.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        tracks.push(SourceTrack {
            title: title.to_string(),
            artists,
            album: if is_album { album_name.clone() } else { None },
            duration: t
                .get("duration")
                .and_then(Value::as_f64)
                .filter(|d| *d > 0.0)
                .map(|ms| ms / 1000.0),
            cover: None,
            stream: None,
            unavailable: false,
            protected: false,
            alt: None,
        });
    }
    Some(Playlist {
        title: album_name.unwrap_or_else(|| "Spotify playlist".into()),
        owner: s(e, "subtitle").map(str::to_string),
        cover: cover(e),
        total: None,
        tracks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(entity: &str) -> String {
        format!(
            r#"<html><head></head><body><script id="__NEXT_DATA__" type="application/json">{{"props":{{"pageProps":{{"state":{{"data":{{"entity":{entity}}}}}}}}}}}</script></body></html>"#
        )
    }

    #[test]
    fn playlist() {
        let html = page(
            r#"{"type":"playlist","name":"RapCaviar","title":"RapCaviar","subtitle":"Spotify",
            "coverArt":{"sources":[{"height":null,"width":null,"url":"https://i.scdn.co/image/ab67706f000000028895166680c92c7c6b049bde"}]},
            "trackList":[
              {"uri":"spotify:track:4KMiqxdXHoL0ibJ3thdUUT","title":"NEW LIFE (feat. Ye)","subtitle":"Don Toliver, Ye","duration":231940,"entityType":"track"},
              {"uri":"spotify:track:76jR5C9oKb1DJR3rab6dGV","title":"Ya Hit (feat. Drake, Travis Scott & Loe Shimmy)","subtitle":"Future, Drake, Travis Scott, Loe Shimmy","duration":214000,"entityType":"track"}
            ]}"#,
        );
        let p = parse(&html).unwrap();
        assert_eq!(p.title, "RapCaviar");
        assert_eq!(p.owner.as_deref(), Some("Spotify"));
        assert_eq!(
            p.cover.as_deref(),
            Some("https://i.scdn.co/image/ab67706f000000028895166680c92c7c6b049bde")
        );
        assert_eq!(p.tracks.len(), 2);
        assert_eq!(p.tracks[0].artists, vec!["Don Toliver", "Ye"]);
        assert_eq!(p.tracks[0].duration, Some(231.94));
        assert_eq!(p.tracks[1].album, None);
    }

    #[test]
    fn album_takes_its_cover_from_the_visual_identity() {
        let html = page(
            r#"{"type":"album","name":"DAMN.","title":"DAMN.","subtitle":"Kendrick Lamar",
            "visualIdentity":{"image":[{"url":"https://i.scdn.co/300","maxHeight":300,"maxWidth":300},{"url":"https://i.scdn.co/64","maxHeight":64,"maxWidth":64},{"url":"https://i.scdn.co/640","maxHeight":640,"maxWidth":640}]},
            "trackList":[{"title":"HUMBLE.","subtitle":"Kendrick Lamar","duration":177000,"entityType":"track"}]}"#,
        );
        let p = parse(&html).unwrap();
        assert_eq!(p.cover.as_deref(), Some("https://i.scdn.co/640"));
        assert_eq!(p.tracks[0].album.as_deref(), Some("DAMN."));
    }

    #[test]
    fn a_page_without_data_reads_as_nothing() {
        assert!(parse("<html>Log in</html>").is_none());
    }
}
