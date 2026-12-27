//! "Use this release for the album": a release's track list beside the
//! album's songs, paired only by the same title and lengths within 3 s.
//! Anything that doesn't pair one-to-one is listed and left alone.

use murmur_core::names::{title_key, LENGTH_TOLERANCE};
use serde::Serialize;

use crate::candidate::{self, Candidate, Current, Field, Row};
use crate::sources::ReleaseTrack;

/// A song of the album as the plan sees it.
#[derive(Debug, Clone)]
pub struct Song {
    pub track_id: i64,
    pub current: Current,
}

#[derive(Debug, Clone, Serialize)]
pub struct PairRow {
    pub track_id: i64,
    pub title: String,
    pub number: Option<String>,
    pub candidate: Candidate,
    pub rows: Vec<Row>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Unpaired {
    pub track_id: Option<i64>,
    pub number: Option<String>,
    pub title: String,
    pub duration: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    pub pairs: Vec<PairRow>,
    pub songs_left: Vec<Unpaired>,
    pub tracks_left: Vec<Unpaired>,
}

fn same(song: &Current, t: &ReleaseTrack) -> bool {
    let k = title_key(&song.title);
    !k.is_empty()
        && k == title_key(&t.title)
        && matches!((song.duration, t.duration), (Some(a), Some(b)) if (a - b).abs() <= LENGTH_TOLERANCE)
}

/// Pairs songs with tracks. `release` carries the release-wide details
/// (album, type, date, cover) each paired song is offered.
pub fn plan(release: &Candidate, tracks: &[ReleaseTrack], songs: &[Song]) -> Plan {
    let mut pairs = Vec::new();
    let mut used_tracks = vec![false; tracks.len()];
    let mut used_songs = vec![false; songs.len()];
    for (si, s) in songs.iter().enumerate() {
        let hits: Vec<usize> = (0..tracks.len())
            .filter(|&ti| same(&s.current, &tracks[ti]))
            .collect();
        let [ti] = hits[..] else { continue };
        // One-to-one both ways: no other song fits that track.
        if songs
            .iter()
            .enumerate()
            .any(|(o, x)| o != si && same(&x.current, &tracks[ti]))
        {
            continue;
        }
        let t = &tracks[ti];
        used_tracks[ti] = true;
        used_songs[si] = true;
        let c = Candidate {
            id: format!("{}#{}", release.id, ti),
            title: t.title.clone(),
            artists: t.artists.clone(),
            duration: t.duration,
            recording_id: t.recording_id.clone(),
            track_number: t.number.clone(),
            ..release.clone()
        };
        let mut rows = candidate::rows(&s.current, &c);
        for r in rows.iter_mut() {
            // Artists stay as they are unless the user ticks them: the
            // release's own credit can be thinner than the song's.
            if r.field == Field::Artist {
                r.tick = false;
            }
            // The release's picture for every song.
            if r.field == Field::Cover && c.release_cover {
                r.tick = !r.same;
            }
        }
        pairs.push(PairRow {
            track_id: s.track_id,
            title: s.current.title.clone(),
            number: t.number.clone(),
            candidate: c,
            rows,
        });
    }
    let songs_left = songs
        .iter()
        .zip(&used_songs)
        .filter(|(_, u)| !**u)
        .map(|(s, _)| Unpaired {
            track_id: Some(s.track_id),
            number: None,
            title: s.current.title.clone(),
            duration: s.current.duration,
        })
        .collect();
    let tracks_left = tracks
        .iter()
        .zip(&used_tracks)
        .filter(|(_, u)| !**u)
        .map(|(t, _)| Unpaired {
            track_id: None,
            number: t.number.clone(),
            title: t.title.clone(),
            duration: t.duration,
        })
        .collect();
    Plan {
        pairs,
        songs_left,
        tracks_left,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: i64, title: &str, d: f64) -> Song {
        Song {
            track_id: id,
            current: Current {
                title: title.into(),
                artist: Some("Lucy Bedroque".into()),
                album: Some("syxx illusions".into()),
                released: Some("2024".into()),
                duration: Some(d),
                ..Default::default()
            },
        }
    }

    fn track(n: &str, title: &str, d: f64) -> ReleaseTrack {
        ReleaseTrack {
            number: Some(n.into()),
            title: title.into(),
            artists: vec!["Lucy Bedroque".into()],
            duration: Some(d),
            recording_id: None,
        }
    }

    #[test]
    fn songs_pair_only_by_title_and_length() {
        let release = Candidate {
            id: "mb:x:y".into(),
            source: "musicbrainz".into(),
            album: Some("syxx illusions".into()),
            kind: Some("ep".into()),
            released: Some("2024-08-02".into()),
            cover_url: Some("https://coverartarchive.org/release/y/front-500".into()),
            release_cover: true,
            ..Default::default()
        };
        let tracks = vec![
            track("1", "syxx illusions", 131.0),
            track("2", "warning 1313", 99.0),
            track("3", "à la mode", 120.5),
        ];
        let songs = vec![
            song(10, "syxx illusions (Official Audio)", 131.6),
            song(11, "warning 1313", 140.0), // same title, other length
            song(12, "not on it", 100.0),
        ];
        let p = plan(&release, &tracks, &songs);
        assert_eq!(p.pairs.len(), 1);
        let row = &p.pairs[0];
        assert_eq!(row.track_id, 10);
        assert_eq!(row.number.as_deref(), Some("1"));
        let tick = |f: Field| row.rows.iter().find(|r| r.field == f).map(|r| r.tick);
        assert_eq!(tick(Field::Kind), Some(true));
        assert_eq!(tick(Field::Released), Some(true));
        assert_eq!(tick(Field::Cover), Some(true));
        assert_eq!(tick(Field::Title), Some(true), "the title differs");
        assert_eq!(
            tick(Field::Album),
            None.or(Some(false)),
            "same album: shown, not ticked"
        );
        assert_eq!(p.songs_left.len(), 2);
        assert_eq!(p.tracks_left.len(), 2);
    }

    #[test]
    fn two_songs_fitting_one_track_pair_neither() {
        let release = Candidate::default();
        let tracks = vec![track("1", "a", 100.0)];
        let songs = vec![song(1, "a", 100.0), song(2, "a", 101.0)];
        let p = plan(&release, &tracks, &songs);
        assert!(p.pairs.is_empty());
        assert_eq!(p.songs_left.len(), 2);
    }
}
