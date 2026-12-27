//! Apple Music's public pages (`music.apple.com/<country>/playlist|album/…`).
//!
//! The page carries its data in
//! `<script type="application/json" id="serialized-server-data">`, at
//! `data[0].data.sections`: a header (`title`, curator in
//! `subtitleLinks[0].title`, `trackCount`, `artwork.dictionary.url` as a
//! `{w}x{h}bb.{f}` template) and the songs (`title`, `artistName`,
//! `duration` in milliseconds, album in `tertiaryLinks[0].title`). Every song
//! of the playlist is on the page, however long it is.

use serde_json::Value;

use crate::source::{Playlist, SourceTrack};

fn script(html: &str) -> Option<Value> {
    let at = html.find("id=\"serialized-server-data\"")?;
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

/// Apple's artwork template at a fixed size.
fn art(v: &Value, size: u32) -> Option<String> {
    let url = v
        .pointer("/artwork/dictionary/url")
        .and_then(Value::as_str)?;
    if !url.starts_with("https://") {
        return None;
    }
    Some(
        url.replace("{w}", &size.to_string())
            .replace("{h}", &size.to_string())
            .replace("{f}", "jpg"),
    )
}

/// "KAROL G, Judeline & rusowsky" as three artists, for matching and search.
fn split_artists(a: &str) -> Vec<String> {
    a.split(", ")
        .flat_map(|p| p.split(" & "))
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect()
}

fn is_song(item: &Value) -> bool {
    item.pointer("/contentDescriptor/kind")
        .and_then(Value::as_str)
        == Some("song")
        && s(item, "title").is_some()
}

pub fn parse(html: &str) -> Option<Playlist> {
    let root = script(html)?;
    let sections = root.pointer("/data/0/data/sections")?.as_array()?;
    let items = |sec: &Value| {
        sec.get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let header = sections
        .iter()
        .find(|sec| s(sec, "itemKind") == Some("containerDetailHeaderLockup"))
        .and_then(|sec| items(sec).into_iter().next());
    let owner = header
        .as_ref()
        .and_then(|h| h.pointer("/subtitleLinks/0/title"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let title = header
        .as_ref()
        .and_then(|h| s(h, "title"))
        .map(str::to_string);
    let is_album = header.as_ref().is_some_and(|h| {
        h.pointer("/contentDescriptor/kind").and_then(Value::as_str) == Some("album")
    });
    let mut tracks = Vec::new();
    for sec in sections {
        if s(sec, "itemKind").is_some_and(|k| k.contains("Header") || k.contains("Footer")) {
            continue;
        }
        for it in items(sec) {
            if !is_song(&it) {
                continue;
            }
            let artist = s(&it, "artistName")
                .map(str::to_string)
                .or_else(|| owner.clone().filter(|_| is_album));
            let album = it
                .pointer("/tertiaryLinks/0/title")
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| title.clone().filter(|_| is_album));
            tracks.push(SourceTrack {
                title: s(&it, "title").unwrap_or_default().to_string(),
                artists: artist.as_deref().map(split_artists).unwrap_or_default(),
                album,
                duration: it
                    .get("duration")
                    .and_then(Value::as_f64)
                    .filter(|d| *d > 0.0)
                    .map(|ms| ms / 1000.0),
                cover: art(&it, 300),
                stream: None,
                unavailable: s(&it, "title").is_none(),
                protected: false,
                alt: None,
            });
        }
    }
    if tracks.is_empty() && header.is_none() {
        return None;
    }
    let read = tracks.len();
    Some(Playlist {
        title: title.unwrap_or_else(|| "Apple Music playlist".into()),
        owner,
        cover: header.as_ref().and_then(|h| art(h, 600)),
        total: header
            .as_ref()
            .and_then(|h| h.get("trackCount"))
            .and_then(Value::as_u64)
            .map(|n| n as usize)
            .filter(|n| *n > read),
        tracks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r#"<html><script type="application/json" id="serialized-server-data">{"data":[{"intent":{},"data":{"sections":[
      {"itemKind":"containerDetailHeaderLockup","items":[{"title":"Today's Hits","subtitleLinks":[{"title":"Apple Music Pop"}],"trackCount":3,
        "contentDescriptor":{"kind":"playlist"},
        "artwork":{"dictionary":{"url":"https://is1-ssl.mzstatic.com/image/thumb/x/{w}x{h}cc.{f}","width":3000,"height":3000}}}]},
      {"itemKind":"trackLockup","items":[
        {"title":"BbY WOW","artistName":"KAROL G, Judeline & rusowsky","duration":225835,"tertiaryLinks":[{"title":"NO ME ARREPIENTO DE SENTIR TANTO"}],
         "contentDescriptor":{"kind":"song","identifiers":{"storeAdamID":"6796864754"}},
         "artwork":{"dictionary":{"url":"https://is1-ssl.mzstatic.com/image/thumb/y/{w}x{h}bb.{f}"}}},
        {"title":"VOGUE (feat. Tame Impala & FKA twigs)","artistName":"Don Toliver","duration":187907,"tertiaryLinks":[{"title":"NITROUS"}],
         "contentDescriptor":{"kind":"song"}}
      ]},
      {"itemKind":"containerDetailTracklistFooterLockup","items":[{"description":"3 songs, 2 hours"}]}
    ]}}]}</script></html>"#;

    #[test]
    fn playlist() {
        let p = parse(PAGE).unwrap();
        assert_eq!(p.title, "Today's Hits");
        assert_eq!(p.owner.as_deref(), Some("Apple Music Pop"));
        assert_eq!(
            p.cover.as_deref(),
            Some("https://is1-ssl.mzstatic.com/image/thumb/x/600x600cc.jpg")
        );
        assert_eq!(p.tracks.len(), 2);
        assert_eq!(p.tracks[0].artists, vec!["KAROL G", "Judeline", "rusowsky"]);
        assert_eq!(
            p.tracks[0].album.as_deref(),
            Some("NO ME ARREPIENTO DE SENTIR TANTO")
        );
        assert_eq!(p.tracks[1].duration, Some(187.907));
        // Says 3, read 2: the review says so.
        assert_eq!(p.total, Some(3));
    }

    #[test]
    fn other_pages_read_as_nothing() {
        assert!(parse("<html>nothing</html>").is_none());
    }
}
