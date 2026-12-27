//! The tag editor's reading and writing of a file's tags.
//!
//! Only the fields asked for are changed; every other tag, the pictures and
//! the audio stay. Writing happens on a temporary copy that
//! [`crate::files::edit_song`] makes, and the copy is read back and compared
//! with the original before it may take its place.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

use lofty::config::{ParseOptions, WriteOptions};
use lofty::file::FileType;
use lofty::flac::FlacFile;
use lofty::ogg::tag::VorbisComments;
use lofty::ogg::{OpusFile, VorbisFile};
use lofty::prelude::*;
use lofty::tag::{ItemKey, Tag};
use serde::{Deserialize, Serialize};

use crate::names;

/// A tag the editor shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Title,
    /// Several artists as "A; B".
    Artist,
    Album,
    AlbumArtist,
    Track,
    TrackTotal,
    Disc,
    DiscTotal,
    /// "2024", "2024-05" or "2024-05-16".
    Date,
    /// Several genres as "A; B".
    Genre,
}

pub const ALL: [Field; 10] = [
    Field::Title,
    Field::Artist,
    Field::Album,
    Field::AlbumArtist,
    Field::Track,
    Field::TrackTotal,
    Field::Disc,
    Field::DiscTotal,
    Field::Date,
    Field::Genre,
];

/// The tags a file has; a field it doesn't have is left out.
pub type Values = BTreeMap<Field, String>;
/// What to change: `None` takes the tag away.
pub type Changes = BTreeMap<Field, Option<String>>;

fn list(values: impl Iterator<Item = String>) -> Option<String> {
    let all: Vec<String> = values
        .flat_map(|v| {
            v.split(';')
                .map(names::tidy)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
        })
        .collect();
    let all = names::dedupe(all);
    (!all.is_empty()).then(|| all.join(names::FILE_ARTIST_JOIN))
}

/// The file's tags as the editor shows them. Opens the file read-only.
pub fn read(path: &Path) -> Result<Values, String> {
    let info = crate::tags::read(path)?;
    let file = lofty::probe::Probe::open(path)
        .map_err(|e| e.to_string())?
        .guess_file_type()
        .map_err(|e| e.to_string())?
        .read()
        .map_err(|e| e.to_string())?;
    let tag = file.primary_tag().or_else(|| file.first_tag());
    let mut v = Values::new();
    let mut put = |f: Field, x: Option<String>| {
        if let Some(x) = x.filter(|x| !x.is_empty()) {
            v.insert(f, x);
        }
    };
    put(Field::Title, info.title);
    put(
        Field::Artist,
        (!info.artists.is_empty()).then(|| info.artists.join(names::FILE_ARTIST_JOIN)),
    );
    put(Field::Album, info.album);
    put(Field::AlbumArtist, info.album_artist);
    put(Field::Track, info.track.map(|n| n.to_string()));
    put(Field::Disc, info.disc.map(|n| n.to_string()));
    put(Field::DiscTotal, info.disc_total.map(|n| n.to_string()));
    put(Field::Date, info.released);
    if let Some(t) = tag {
        put(
            Field::TrackTotal,
            t.track_total().filter(|n| *n > 0).map(|n| n.to_string()),
        );
        put(
            Field::Genre,
            list(t.get_strings(ItemKey::Genre).map(str::to_string)),
        );
    }
    Ok(v)
}

/// What must be the same after a write: the length and the pictures.
fn body(path: &Path) -> Result<(f64, usize), String> {
    let file = lofty::probe::Probe::open(path)
        .map_err(|e| e.to_string())?
        .guess_file_type()
        .map_err(|e| e.to_string())?
        .read()
        .map_err(|e| e.to_string())?;
    let pictures = file.tags().iter().map(|t| t.pictures().len()).sum();
    Ok((file.properties().duration().as_secs_f64(), pictures))
}

/// Changes the tags of the file at `path` and checks the result: the changed
/// fields read back as asked, every other one as before, and the length and
/// pictures are the same. Only [`crate::files`] calls this, on a temporary
/// copy, so a failed check leaves the song's file as it was.
pub(crate) fn write(path: &Path, changes: &Changes) -> Result<(), String> {
    let mut want = read(path)?;
    let (length, pictures) = body(path)?;
    let before = want.clone();
    for (f, v) in changes {
        match v {
            Some(x) => want.insert(*f, x.clone()),
            None => want.remove(f),
        };
    }
    if want == before {
        return Ok(());
    }
    save(path, &want, changes)?;
    let now = read(path)?;
    let (length_now, pictures_now) = body(path)?;
    if now != want {
        let odd: Vec<String> = ALL
            .iter()
            .filter(|f| now.get(f) != want.get(f))
            .map(|f| format!("{f:?}"))
            .collect();
        return Err(format!(
            "the tags didn't read back as written ({}), so the file wasn't changed",
            odd.join(", ")
        ));
    }
    if (length - length_now).abs() > 0.05 || pictures != pictures_now {
        return Err("the file didn't check out after writing, so it wasn't changed".into());
    }
    Ok(())
}

/// Whether an MP3's tag is ID3v2.3, so it's written back as the same version.
fn is_id3v23(path: &Path) -> bool {
    let mut head = [0u8; 4];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut head))
        .is_ok()
        && &head == b"ID3\x03"
}

fn save(path: &Path, want: &Values, changes: &Changes) -> Result<(), String> {
    let kind = lofty::probe::Probe::open(path)
        .map_err(|e| e.to_string())?
        .guess_file_type()
        .map_err(|e| e.to_string())?
        .file_type();
    let open = || std::fs::File::open(path).map_err(|e| e.to_string());
    let opts = WriteOptions::default();
    // Vorbis comments are edited in place, like `tags::write_details`: the
    // generic tag drops keys it doesn't know.
    match kind {
        Some(FileType::Opus) => {
            let mut f = OpusFile::read_from(&mut open()?, ParseOptions::new())
                .map_err(|e| e.to_string())?;
            set_vorbis(f.vorbis_comments_mut(), want, changes);
            f.save_to_path(path, opts).map_err(|e| e.to_string())
        }
        Some(FileType::Vorbis) => {
            let mut f = VorbisFile::read_from(&mut open()?, ParseOptions::new())
                .map_err(|e| e.to_string())?;
            set_vorbis(f.vorbis_comments_mut(), want, changes);
            f.save_to_path(path, opts).map_err(|e| e.to_string())
        }
        Some(FileType::Flac) => {
            let mut f = FlacFile::read_from(&mut open()?, ParseOptions::new())
                .map_err(|e| e.to_string())?;
            if f.vorbis_comments().is_none() {
                f.set_vorbis_comments(VorbisComments::default());
            }
            set_vorbis(f.vorbis_comments_mut().expect("just set"), want, changes);
            f.save_to_path(path, opts).map_err(|e| e.to_string())
        }
        _ => set_generic(path, want, changes),
    }
}

/// The fields to write: a number and its total go together ("3/12").
fn touched(changes: &Changes) -> Vec<Field> {
    let mut out: Vec<Field> = changes.keys().copied().collect();
    for (a, b) in [
        (Field::Track, Field::TrackTotal),
        (Field::Disc, Field::DiscTotal),
    ] {
        if out.contains(&a) || out.contains(&b) {
            out.extend([a, b]);
        }
    }
    out.sort();
    out.dedup();
    out
}

fn set_vorbis(vc: &mut VorbisComments, want: &Values, changes: &Changes) {
    for f in touched(changes) {
        // The first key is written; the others are spellings of the same tag.
        let keys: &[&str] = match f {
            Field::Title => &["TITLE"],
            Field::Artist => &["ARTIST", "ARTISTS"],
            Field::Album => &["ALBUM"],
            Field::AlbumArtist => &["ALBUMARTIST", "ALBUM ARTIST"],
            Field::Track => &["TRACKNUMBER", "TRACKNUM"],
            Field::TrackTotal => &["TRACKTOTAL", "TOTALTRACKS"],
            Field::Disc => &["DISCNUMBER"],
            Field::DiscTotal => &["DISCTOTAL", "TOTALDISCS"],
            Field::Date => &["DATE", "YEAR"],
            Field::Genre => &["GENRE"],
        };
        for k in keys {
            vc.remove(k).for_each(drop);
        }
        let Some(v) = want.get(&f) else { continue };
        if f == Field::Genre {
            for g in v.split(';').map(str::trim).filter(|g| !g.is_empty()) {
                vc.push(keys[0].into(), g.to_string());
            }
        } else {
            vc.push(keys[0].into(), v.clone());
        }
    }
}

/// MP3, M4A and WAV keep unknown frames through lofty's generic tag.
fn set_generic(path: &Path, want: &Values, changes: &Changes) -> Result<(), String> {
    let mut opts = WriteOptions::default();
    if is_id3v23(path) {
        opts.use_id3v23(true);
    }
    let mut file = lofty::probe::Probe::open(path)
        .map_err(|e| e.to_string())?
        .guess_file_type()
        .map_err(|e| e.to_string())?
        .read()
        .map_err(|e| e.to_string())?;
    if file.primary_tag().is_none() {
        let kind = file.primary_tag_type();
        // Only an old tag (ID3v1): the new one starts with what it says.
        let new = match file.first_tag() {
            Some(old) => {
                let mut t = old.clone();
                t.re_map(kind);
                t
            }
            None => Tag::new(kind),
        };
        file.insert_tag(new);
    }
    let tag = file.primary_tag_mut().expect("just inserted");
    for f in touched(changes) {
        let keys: &[ItemKey] = match f {
            Field::Title => &[ItemKey::TrackTitle],
            Field::Artist => &[ItemKey::TrackArtist, ItemKey::TrackArtists],
            Field::Album => &[ItemKey::AlbumTitle],
            Field::AlbumArtist => &[ItemKey::AlbumArtist],
            Field::Track => &[ItemKey::TrackNumber],
            Field::TrackTotal => &[ItemKey::TrackTotal],
            Field::Disc => &[ItemKey::DiscNumber],
            Field::DiscTotal => &[ItemKey::DiscTotal],
            Field::Date => &[ItemKey::RecordingDate, ItemKey::Year],
            Field::Genre => &[ItemKey::Genre],
        };
        for k in keys {
            tag.remove_key(*k);
        }
        if let Some(v) = want.get(&f) {
            tag.insert_text(keys[0], v.clone());
        }
    }
    file.save_to_path(path, opts).map_err(|e| e.to_string())
}

/// Tidies what the user typed for a field. `Ok(None)` is an empty box.
pub fn typed(f: Field, v: &str) -> Result<Option<String>, String> {
    let v = names::tidy(v);
    if v.is_empty() {
        return Ok(None);
    }
    if v.chars().count() > 500 {
        return Err("that's longer than any tag can be".into());
    }
    match f {
        Field::Track | Field::TrackTotal | Field::Disc | Field::DiscTotal => {
            let n: u32 = v
                .parse()
                .ok()
                .filter(|n| (1..=9999).contains(n))
                .ok_or("track and disc numbers are whole numbers from 1")?;
            Ok(Some(n.to_string()))
        }
        Field::Date => crate::tracks::tidy_date(&v)
            .map(Some)
            .ok_or_else(|| "write the date like 2024, 2024-05 or 2024-05-16".into()),
        Field::Artist | Field::Genre => Ok(list(std::iter::once(v))),
        _ => Ok(Some(v)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tags::tests::write_wav;
    use lofty::tag::{TagExt, TagType};

    fn set(pairs: &[(Field, Option<&str>)]) -> Changes {
        pairs
            .iter()
            .map(|(f, v)| (*f, v.map(str::to_string)))
            .collect()
    }

    #[test]
    fn changes_only_what_was_asked() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.wav");
        write_wav(&p);
        let mut tag = Tag::new(TagType::Id3v2);
        tag.insert_text(ItemKey::TrackTitle, "Song".into());
        tag.insert_text(ItemKey::TrackNumber, "3".into());
        tag.insert_text(ItemKey::TrackTotal, "12".into());
        tag.insert_text(ItemKey::Comment, "mine".into());
        tag.save_to_path(&p, WriteOptions::default()).unwrap();
        write(
            &p,
            &set(&[
                (Field::Artist, Some("A; B")),
                (Field::AlbumArtist, Some("A")),
                (Field::Genre, Some("Rage; Digicore")),
                (Field::Track, Some("4")),
                (Field::Date, Some("2024-05-16")),
            ]),
        )
        .unwrap();
        let v = read(&p).unwrap();
        assert_eq!(v[&Field::Title], "Song");
        assert_eq!(v[&Field::Artist], "A; B");
        assert_eq!(v[&Field::Genre], "Rage; Digicore");
        assert_eq!(v[&Field::Track], "4");
        assert_eq!(v[&Field::TrackTotal], "12");
        assert_eq!(v[&Field::Date], "2024-05-16");
        write(&p, &set(&[(Field::Genre, None), (Field::TrackTotal, None)])).unwrap();
        let v = read(&p).unwrap();
        assert!(!v.contains_key(&Field::Genre));
        assert!(!v.contains_key(&Field::TrackTotal));
        assert_eq!(v[&Field::Track], "4");
    }

    #[test]
    fn typed_values_are_tidied_or_refused() {
        assert_eq!(typed(Field::Track, " 07 "), Ok(Some("7".into())));
        assert!(typed(Field::Track, "A1").is_err());
        assert!(typed(Field::Date, "last year").is_err());
        assert_eq!(
            typed(Field::Date, "20240516"),
            Ok(Some("2024-05-16".into()))
        );
        assert_eq!(typed(Field::Artist, "A;B ; A"), Ok(Some("A; B".into())));
        assert_eq!(
            typed(Field::Artist, "Tyler, the Creator"),
            Ok(Some("Tyler, the Creator".into()))
        );
        assert_eq!(typed(Field::Album, "  "), Ok(None));
    }
}
