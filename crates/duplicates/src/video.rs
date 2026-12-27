//! The song behind a saved music video.
//!
//! YouTube Music says whether a link is a music video or a song, and what it
//! calls it. Its player also pairs the two (the Song / Video switch), but
//! only for signed-in listeners, so the song is looked for with the Songs
//! search instead: the same title by the same artist page is a good match,
//! the same artist name (or a very different length) is one to check. Both
//! lengths are shown, and nothing is swapped until the user says so.

use murmur_core::names::{tidy, MatchKey};
use murmur_core::ytmusic::{cover, find, first, id_ok, line, link, pages, runs, text, SONGS};
pub use murmur_core::ytmusic::{read_player, Live, Playing, Site};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// How the song was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    /// The same title on the same artist page, about as long.
    SameArtist,
    /// The same title and artist name, or the lengths are far apart.
    Search,
}

/// The song a music video belongs to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Suggestion {
    pub video_id: String,
    pub url: String,
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub duration: Option<f64>,
    pub cover_url: Option<String>,
    pub how: How,
}

/// What a check of one saved link found.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Checked {
    pub is_video: bool,
    pub song: Option<Suggestion>,
}

/// A video longer than its song by more than this has more in it than the
/// song (or is another version), so the user checks.
const FAR_APART: f64 = 45.0;

/// The song in a Songs search that this is a video of: the same title and
/// one of its artists. One by the same artist page goes first, then the
/// one closest in length.
pub fn read_search(v: &Value, video: &Playing) -> Option<Suggestion> {
    let want = MatchKey::new(&video.title, Some(&video.artists.join(", ")), None);
    if want.title.is_empty() || want.artists.is_empty() {
        return None;
    }
    let mut rows = Vec::new();
    find(v, "musicResponsiveListItemRenderer", &mut rows);
    let col = |row: &'_ Value, i: usize| -> Vec<Value> {
        runs(
            row.get("flexColumns")
                .and_then(|c| c.get(i))
                .and_then(|c| c.get("musicResponsiveListItemFlexColumnRenderer"))
                .and_then(|c| c.get("text")),
        )
        .to_vec()
    };
    let gap = |s: &Suggestion| match (s.duration, video.duration) {
        (Some(a), Some(b)) => (a - b).abs(),
        _ => f64::MAX,
    };
    rows.into_iter()
        .filter_map(|row| {
            let id = row
                .get("playlistItemData")?
                .get("videoId")?
                .as_str()
                .filter(|i| id_ok(i))?;
            let title = tidy(&col(row, 0).iter().map(text).collect::<String>());
            let by = col(row, 1);
            let (artists, album, length) = line(&by);
            let key = MatchKey::new(&title, Some(&artists.join(", ")), None);
            if !want.same_song(&key) {
                return None;
            }
            let mut s = Suggestion {
                video_id: id.to_string(),
                url: link(id),
                title,
                artists,
                album,
                duration: length,
                cover_url: row.get("thumbnail").and_then(cover),
                how: How::Search,
            };
            if pages(&by).iter().any(|p| video.pages.contains(p)) && gap(&s) <= FAR_APART {
                s.how = How::SameArtist;
            }
            Some(s)
        })
        .min_by(|a, b| {
            (a.how != How::SameArtist)
                .cmp(&(b.how != How::SameArtist))
                .then(gap(a).total_cmp(&gap(b)))
        })
}

/// Asks about one saved link.
pub async fn check(site: &dyn Site, video_id: &str) -> anyhow::Result<Checked> {
    if !id_ok(video_id) {
        return Ok(Checked::default());
    }
    let answer = site.player(video_id.to_string()).await?;
    // Nothing about it: gone, or not in YouTube Music. Not a video to swap.
    let Some(video) = read_player(&answer, video_id).filter(|p| p.is_video) else {
        return Ok(Checked::default());
    };
    let query = format!("{} {}", video.title, video.artists.join(" "));
    let found = site.search(query, Some(SONGS)).await?;
    // When it's asked too much, the site says "No results" for songs it has.
    // That's no answer: the link stays unchecked, and a few in a row end the
    // check until the user tries again.
    if first(&found, "musicResponsiveListItemRenderer").is_none() {
        anyhow::bail!("the Songs search found nothing at all");
    }
    Ok(Checked {
        is_video: true,
        song: read_search(&found, &video).filter(|s| s.video_id != video_id),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture(name: &str) -> Value {
        let p = format!(
            "{}/../search/tests/fixtures/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
    }

    /// The first entry of a real answer.
    fn asked(v: &Value) -> String {
        first(v, "videoId").unwrap().as_str().unwrap().to_string()
    }

    #[test]
    fn real_answers_tell_a_video_from_a_song() {
        let v = fixture("ytm_next_video.json");
        let p = read_player(&v, &asked(&v)).unwrap();
        assert!(p.is_video);
        assert_eq!(p.artists, ["Novulent"]);
        assert_eq!(p.pages.len(), 1);
        let s = fixture("ytm_next_song.json");
        assert!(!read_player(&s, &asked(&s)).unwrap().is_video);
        // Nothing said about the song asked for.
        assert_eq!(read_player(&s, "zzzzzzzzzzz"), None);
    }

    #[test]
    fn the_song_is_found_by_title_and_artist() {
        let v = fixture("ytmusic_songs.json");
        let mut rows = Vec::new();
        find(&v, "musicResponsiveListItemRenderer", &mut rows);
        let title = first(&rows[0]["flexColumns"][0], "runs").unwrap()[0]["text"]
            .as_str()
            .unwrap();
        let by = runs(
            rows[0]["flexColumns"][1]["musicResponsiveListItemFlexColumnRenderer"].get("text"),
        );
        let (artists, album, duration) = line(by);
        assert!(!artists.is_empty() && album.is_some() && duration.is_some());
        let video = Playing {
            is_video: true,
            title: format!("{title} (Official Video)"),
            artists,
            pages: vec!["UCsomeoneelse".into()],
            duration,
        };
        let s = read_search(&v, &video).unwrap();
        assert_eq!((s.title.as_str(), s.how), (title, How::Search));
        let own = Playing {
            pages: vec!["UCthisartist".into()],
            ..video.clone()
        };
        // The same rows, with their artist linked.
        let mut linked = v.clone();
        link_artists(&mut linked);
        assert_eq!(read_search(&linked, &own).unwrap().how, How::SameArtist);
        // Much longer than the song: to check.
        let long = Playing {
            duration: own.duration.map(|d| d + 90.0),
            ..own.clone()
        };
        assert_eq!(read_search(&linked, &long).unwrap().how, How::Search);
        for (title, artists) in [
            (video.title.clone(), vec!["Nobody At All".to_string()]),
            (video.title.clone(), vec![]),
            ("A Title Nobody Has".into(), video.artists.clone()),
        ] {
            let other = Playing {
                title,
                artists,
                ..video.clone()
            };
            assert_eq!(read_search(&v, &other), None);
        }
    }

    /// Gives every row's artist line one artist page.
    fn link_artists(v: &mut Value) {
        match v {
            Value::Object(m) => {
                if let Some(run) = m
                    .get_mut("flexColumns")
                    .and_then(|c| c.get_mut(1))
                    .and_then(|c| {
                        c.pointer_mut("/musicResponsiveListItemFlexColumnRenderer/text/runs/0")
                    })
                {
                    run["navigationEndpoint"] = json!({ "browseEndpoint": {
                        "browseId": "UCthisartist", "pageType": "MUSIC_PAGE_TYPE_ARTIST" } });
                }
                m.values_mut().for_each(link_artists);
            }
            Value::Array(a) => a.iter_mut().for_each(link_artists),
            _ => {}
        }
    }
}
