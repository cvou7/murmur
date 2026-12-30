//! Reading a music file's tags, and writing a song's title and artists.
//!
//! Only the title, the artist, the album and the date are ever written, on
//! files Murmur downloaded itself (album and date only by Look up metadata). Pictures and every other tag stay as they are,
//! and the audio is never touched. Writes go through [`crate::files`]
//! ([`write_names`] there), which refuses any file Murmur didn't make.

use std::path::Path;

use lofty::config::WriteOptions;
use lofty::file::FileType;
use lofty::flac::FlacFile;
use lofty::id3::v2::Frame;
use lofty::mpeg::MpegFile;
use lofty::ogg::tag::VorbisComments;
use lofty::ogg::{OpusFile, VorbisFile};
use lofty::prelude::*;
use lofty::tag::{ItemKey, Tag};

use crate::names;

/// What the library reads from a file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FileInfo {
    pub title: Option<String>,
    /// As the app shows it: several artists joined with ", ".
    pub artist: Option<String>,
    pub album: Option<String>,
    /// Seconds.
    pub duration: Option<f64>,
    /// Every http(s) link in the file's text tags (yt-dlp writes the song's
    /// page into "comment" and "purl").
    pub links: Vec<String>,
    /// The album artist tag, for auto-organize's folders.
    pub album_artist: Option<String>,
    /// The artist tag's artists, in order, before joining.
    pub artists: Vec<String>,
    pub track: Option<u32>,
    pub disc: Option<u32>,
    pub disc_total: Option<u32>,
    pub year: Option<i32>,
    /// The date tag as precisely as it says: "2021", "2021-05" or "2021-05-03".
    pub released: Option<String>,
    /// How many songs the tags say the release has.
    pub track_total: Option<u32>,
}

fn open(path: &Path) -> Result<lofty::file::TaggedFile, String> {
    // Go by the content, not the extension.
    let probe = lofty::probe::Probe::open(path).map_err(|e| e.to_string())?;
    let probe = probe.guess_file_type().map_err(|e| e.to_string())?;
    probe.read().map_err(|e| e.to_string())
}

/// For reading only: one field lofty can't make sense of (a date of "abcd")
/// mustn't cost the whole file its names and length, so a second, lenient
/// read skips it. Writing stays strict, since saving would drop the field.
pub(crate) fn open_to_read(path: &Path) -> Result<lofty::file::TaggedFile, String> {
    open(path).or_else(|strict| {
        let lenient =
            lofty::config::ParseOptions::new().parsing_mode(lofty::config::ParsingMode::Relaxed);
        lofty::probe::Probe::open(path)
            .and_then(|p| Ok(p.options(lenient).guess_file_type()?))
            .and_then(|p| p.read())
            .map_err(|_| strict)
    })
}

/// The artists of a tag as one line: several values, or "A; B" in one value.
fn artist_line(tag: &Tag) -> Option<String> {
    let all = artist_list(tag);
    (!all.is_empty()).then(|| all.join(names::ARTIST_JOIN))
}

/// The artists of a tag, in order.
fn artist_list(tag: &Tag) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for key in [ItemKey::TrackArtist, ItemKey::TrackArtists] {
        for v in tag.get_strings(key) {
            all.extend(v.split(';').map(names::tidy).filter(|s| !s.is_empty()));
        }
        if !all.is_empty() {
            break;
        }
    }
    names::dedupe(all)
}

/// The date tag as precisely as it says ("2021", "2021-05", "2021-05-03").
fn released_of(tag: &Tag) -> Option<String> {
    if let Some(d) = tag.date() {
        if (1900..=2200).contains(&d.year) {
            return Some(match (d.month, d.day) {
                (Some(m), Some(dd)) if (1..=12).contains(&m) && (1..=31).contains(&dd) => {
                    format!("{:04}-{m:02}-{dd:02}", d.year)
                }
                (Some(m), _) if (1..=12).contains(&m) => format!("{:04}-{m:02}", d.year),
                _ => format!("{:04}", d.year),
            });
        }
    }
    year_of(tag).map(|y| format!("{y:04}"))
}

/// The year of a date tag ("2021", "2021-05-03").
fn year_of(tag: &Tag) -> Option<i32> {
    if let Some(d) = tag.date() {
        if d.year > 0 {
            return Some(d.year as i32);
        }
    }
    [
        ItemKey::RecordingDate,
        ItemKey::Year,
        ItemKey::OriginalReleaseDate,
    ]
    .iter()
    .filter_map(|k| tag.get_string(*k))
    .find_map(|s| {
        let digits: String = s.trim().chars().take(4).collect();
        (digits.len() == 4 && digits.chars().all(|c| c.is_ascii_digit()))
            .then(|| digits.parse().ok())
            .flatten()
    })
}

fn text(tag: Option<&Tag>, key: ItemKey) -> Option<String> {
    tag.and_then(|t| t.get_string(key))
        .map(names::tidy)
        .filter(|s| !s.is_empty())
}

/// Reads a file's names, length and links. Opens the file read-only.
pub fn read(path: &Path) -> Result<FileInfo, String> {
    let file = open_to_read(path)?;
    let tag = file.primary_tag().or_else(|| file.first_tag());
    let duration = file.properties().duration().as_secs_f64();
    let mut texts: Vec<String> = raw_texts(path, file.file_type());
    for t in file.tags() {
        for item in t.items() {
            if let Some(s) = item.value().text() {
                texts.push(s.to_string());
            }
        }
    }
    let mut links: Vec<String> = Vec::new();
    for s in &texts {
        for word in s.split_whitespace() {
            if (word.starts_with("https://") || word.starts_with("http://"))
                && !links.iter().any(|l| l == word)
            {
                links.push(word.to_string());
            }
        }
    }
    Ok(FileInfo {
        title: text(tag, ItemKey::TrackTitle),
        artist: tag.and_then(artist_line),
        album: text(tag, ItemKey::AlbumTitle),
        duration: (duration > 0.0).then_some(duration),
        links,
        album_artist: text(tag, ItemKey::AlbumArtist),
        artists: tag.map(artist_list).unwrap_or_default(),
        track: tag.and_then(|t| t.track()).filter(|n| *n > 0),
        disc: tag.and_then(|t| t.disk()).filter(|n| *n > 0),
        disc_total: tag.and_then(|t| t.disk_total()).filter(|n| *n > 0),
        year: tag.and_then(year_of),
        released: tag.and_then(released_of),
        track_total: tag.and_then(|t| t.track_total()).filter(|n| *n > 0),
    })
}

/// What a file's audio is like, for the song info view.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct AudioProps {
    /// Average bitrate in kbit/s.
    pub bitrate_kbps: Option<u32>,
    pub sample_rate_hz: Option<u32>,
    pub channels: Option<u8>,
    pub bit_depth: Option<u8>,
}

/// Reads a file's audio properties. Opens the file read-only.
pub fn audio_props(path: &Path) -> Result<AudioProps, String> {
    let file = open_to_read(path)?;
    let p = file.properties();
    Ok(AudioProps {
        bitrate_kbps: p.audio_bitrate().or(p.overall_bitrate()),
        sample_rate_hz: p.sample_rate(),
        channels: p.channels(),
        bit_depth: p.bit_depth(),
    })
}

/// Text tags lofty's generic tag leaves out: keys it doesn't know, such as
/// the "purl" link yt-dlp writes into Opus files and the `TXXX` frame it
/// writes into MP3s.
fn raw_texts(path: &Path, kind: FileType) -> Vec<String> {
    let Ok(mut f) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let opts = lofty::config::ParseOptions::new().read_properties(false);
    let vorbis = |vc: &VorbisComments| vc.items().map(|(_, v)| v.to_string()).collect();
    match kind {
        FileType::Opus => OpusFile::read_from(&mut f, opts)
            .map(|x| vorbis(x.vorbis_comments()))
            .unwrap_or_default(),
        FileType::Vorbis => VorbisFile::read_from(&mut f, opts)
            .map(|x| vorbis(x.vorbis_comments()))
            .unwrap_or_default(),
        FileType::Flac => FlacFile::read_from(&mut f, opts)
            .ok()
            .and_then(|x| x.vorbis_comments().map(vorbis))
            .unwrap_or_default(),
        FileType::Mpeg => MpegFile::read_from(&mut f, opts)
            .ok()
            .and_then(|x| {
                x.id3v2().map(|t| {
                    t.into_iter()
                        .filter_map(|frame| match frame {
                            Frame::UserText(x) => Some(x.content.to_string()),
                            Frame::UserUrl(x) => Some(x.content.to_string()),
                            Frame::Comment(x) => Some(x.content.to_string()),
                            _ => None,
                        })
                        .collect()
                })
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// The title and artist exactly as the file has them, for putting back later.
pub fn read_names(path: &Path) -> Result<(Option<String>, Option<String>), String> {
    let file = open_to_read(path)?;
    let tag = file.primary_tag().or_else(|| file.first_tag());
    let artist = tag.and_then(|t| {
        let v: Vec<&str> = t.get_strings(ItemKey::TrackArtist).collect();
        (!v.is_empty()).then(|| v.join(names::FILE_ARTIST_JOIN))
    });
    Ok((
        tag.and_then(|t| t.get_string(ItemKey::TrackTitle).map(str::to_string)),
        artist,
    ))
}

/// What a write changes in a file's tags: the title and artist always; the
/// album and date only when `Some` (`Some(None)` removes the tag).
#[derive(Debug, Clone, Copy, Default)]
pub struct Details<'a> {
    pub title: &'a str,
    pub artist: Option<&'a str>,
    pub album: Option<Option<&'a str>>,
    pub date: Option<Option<&'a str>>,
}

/// Writes the title and artist into the file's main tag (creating it if the
/// file has none). `None` removes the artist. Only [`crate::files`] calls
/// this, on a temporary copy of a file Murmur made.
pub(crate) fn write_names(path: &Path, title: &str, artist: Option<&str>) -> Result<(), String> {
    write_details(
        path,
        &Details {
            title,
            artist,
            ..Default::default()
        },
    )
}

/// Writes [`Details`] into the file's main tag, like [`write_names`].
pub(crate) fn write_details(path: &Path, d: &Details<'_>) -> Result<(), String> {
    let kind = lofty::probe::Probe::open(path)
        .map_err(|e| e.to_string())?
        .guess_file_type()
        .map_err(|e| e.to_string())?
        .file_type();
    let open = || std::fs::File::open(path).map_err(|e| e.to_string());
    let opts = || lofty::config::ParseOptions::new();
    // Vorbis comments are edited in place: going through lofty's generic tag
    // drops keys it doesn't know, such as the "purl" link yt-dlp writes.
    match kind {
        Some(FileType::Opus) => {
            let mut f = OpusFile::read_from(&mut open()?, opts()).map_err(|e| e.to_string())?;
            set_vorbis(f.vorbis_comments_mut(), d);
            f.save_to_path(path, WriteOptions::default())
                .map_err(|e| e.to_string())
        }
        Some(FileType::Vorbis) => {
            let mut f = VorbisFile::read_from(&mut open()?, opts()).map_err(|e| e.to_string())?;
            set_vorbis(f.vorbis_comments_mut(), d);
            f.save_to_path(path, WriteOptions::default())
                .map_err(|e| e.to_string())
        }
        Some(FileType::Flac) => {
            let mut f = FlacFile::read_from(&mut open()?, opts()).map_err(|e| e.to_string())?;
            if f.vorbis_comments().is_none() {
                f.set_vorbis_comments(VorbisComments::default());
            }
            set_vorbis(f.vorbis_comments_mut().expect("just set"), d);
            f.save_to_path(path, WriteOptions::default())
                .map_err(|e| e.to_string())
        }
        _ => write_generic(path, d),
    }
}

fn set_vorbis(vc: &mut VorbisComments, d: &Details<'_>) {
    vc.insert("TITLE".into(), d.title.to_string());
    vc.remove("ARTIST").for_each(drop);
    // A separate artists list would disagree with the new artist line.
    vc.remove("ARTISTS").for_each(drop);
    if let Some(a) = d.artist.filter(|a| !a.is_empty()) {
        vc.push("ARTIST".into(), a.to_string());
    }
    if let Some(album) = d.album {
        vc.remove("ALBUM").for_each(drop);
        if let Some(a) = album.filter(|a| !a.is_empty()) {
            vc.push("ALBUM".into(), a.to_string());
        }
    }
    if let Some(date) = d.date {
        vc.remove("DATE").for_each(drop);
        if let Some(x) = date.filter(|x| !x.is_empty()) {
            vc.push("DATE".into(), x.to_string());
        }
    }
}

/// MP3, M4A and WAV keep unknown frames through lofty's generic tag.
fn write_generic(path: &Path, d: &Details<'_>) -> Result<(), String> {
    let mut file = open(path)?;
    if file.primary_tag().is_none() {
        let kind = file.primary_tag_type();
        file.insert_tag(Tag::new(kind));
    }
    let tag = file.primary_tag_mut().expect("just inserted");
    tag.insert_text(ItemKey::TrackTitle, d.title.to_string());
    tag.remove_key(ItemKey::TrackArtist);
    tag.remove_key(ItemKey::TrackArtists);
    if let Some(a) = d.artist.filter(|a| !a.is_empty()) {
        tag.insert_text(ItemKey::TrackArtist, a.to_string());
    }
    if let Some(album) = d.album {
        tag.remove_key(ItemKey::AlbumTitle);
        if let Some(a) = album.filter(|a| !a.is_empty()) {
            tag.insert_text(ItemKey::AlbumTitle, a.to_string());
        }
    }
    if let Some(date) = d.date {
        tag.remove_key(ItemKey::RecordingDate);
        tag.remove_key(ItemKey::Year);
        if let Some(x) = date.filter(|x| !x.is_empty()) {
            tag.insert_text(ItemKey::RecordingDate, x.to_string());
        }
    }
    file.save_to_path(path, WriteOptions::default())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use lofty::picture::{MimeType, Picture, PictureType};
    use lofty::tag::{TagExt, TagType};

    /// A tiny valid WAV file: 2 s of silence.
    pub fn write_wav(path: &Path) {
        let samples = 8000u32 * 2;
        let data_len = samples * 2;
        let mut b = Vec::new();
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&(36 + data_len).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&8000u32.to_le_bytes());
        b.extend_from_slice(&16000u32.to_le_bytes());
        b.extend_from_slice(&2u16.to_le_bytes());
        b.extend_from_slice(&16u16.to_le_bytes());
        b.extend_from_slice(b"data");
        b.extend_from_slice(&data_len.to_le_bytes());
        b.resize(b.len() + data_len as usize, 0);
        std::fs::write(path, b).unwrap();
    }

    #[test]
    fn writes_names_and_keeps_the_cover_and_other_tags() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.wav");
        write_wav(&p);
        let mut tag = Tag::new(TagType::Id3v2);
        tag.insert_text(ItemKey::TrackTitle, "Song (Official Video)".into());
        tag.insert_text(ItemKey::TrackArtist, "ArtistVEVO".into());
        tag.insert_text(ItemKey::AlbumTitle, "Album".into());
        tag.insert_text(
            ItemKey::Comment,
            "https://www.youtube.com/watch?v=abcdefghijk".into(),
        );
        tag.push_picture(
            Picture::unchecked(b"\x89PNG\r\n\x1a\nx".to_vec())
                .pic_type(PictureType::CoverFront)
                .mime_type(MimeType::Png)
                .build(),
        );
        tag.save_to_path(&p, WriteOptions::default()).unwrap();

        let before = read_names(&p).unwrap();
        assert_eq!(
            before,
            (
                Some("Song (Official Video)".into()),
                Some("ArtistVEVO".into())
            )
        );
        write_names(&p, "Song", Some("Artist; Guest")).unwrap();
        let info = read(&p).unwrap();
        assert_eq!(info.title.as_deref(), Some("Song"));
        assert_eq!(info.artist.as_deref(), Some("Artist, Guest"));
        assert_eq!(info.album.as_deref(), Some("Album"));
        assert_eq!(
            info.links,
            vec!["https://www.youtube.com/watch?v=abcdefghijk"]
        );
        assert!((info.duration.unwrap() - 2.0).abs() < 0.1);
        assert!(crate::covers::read(&p).is_some(), "the cover survives");

        // Undo puts the original back.
        write_names(&p, before.0.as_deref().unwrap(), before.1.as_deref()).unwrap();
        assert_eq!(read_names(&p).unwrap(), before);
    }

    #[test]
    fn one_bad_date_keeps_the_names_and_length_and_is_never_written_over() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.wav");
        write_wav(&p);
        let mut tag = Tag::new(TagType::Id3v2);
        tag.insert_text(ItemKey::TrackTitle, "Song".into());
        tag.insert_text(ItemKey::TrackArtist, "Artist".into());
        tag.insert_text(ItemKey::RecordingDate, "2020".into());
        tag.save_to_path(&p, WriteOptions::default()).unwrap();
        // Spoil the date in place, as some taggers leave it.
        let mut b = std::fs::read(&p).unwrap();
        let at = b.windows(4).rposition(|w| w == b"2020").unwrap();
        b[at..at + 4].copy_from_slice(b"abcd");
        std::fs::write(&p, &b).unwrap();

        let info = read(&p).unwrap();
        assert_eq!(info.title.as_deref(), Some("Song"));
        assert_eq!(info.artist.as_deref(), Some("Artist"));
        assert!(info.duration.is_some());
        assert_eq!(read_names(&p).unwrap().0.as_deref(), Some("Song"));
        assert!(write_names(&p, "Other", None).is_err());
        assert_eq!(std::fs::read(&p).unwrap(), b, "left as it was");
    }

    #[test]
    fn writes_album_and_date_and_takes_them_away() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("c.wav");
        write_wav(&p);
        write_details(
            &p,
            &Details {
                title: "T",
                artist: Some("A"),
                album: Some(Some("Album")),
                date: Some(Some("2024-05-16")),
            },
        )
        .unwrap();
        let info = read(&p).unwrap();
        assert_eq!(info.album.as_deref(), Some("Album"));
        assert_eq!(info.released.as_deref(), Some("2024-05-16"));
        // Names only: the album and date stay.
        write_names(&p, "T2", Some("A")).unwrap();
        assert_eq!(read(&p).unwrap().album.as_deref(), Some("Album"));
        write_details(
            &p,
            &Details {
                title: "T2",
                artist: Some("A"),
                album: Some(None),
                date: Some(None),
            },
        )
        .unwrap();
        let info = read(&p).unwrap();
        assert_eq!(info.album, None);
        assert_eq!(info.released, None);
    }

    #[test]
    fn a_file_with_no_tags_gets_one() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("b.wav");
        write_wav(&p);
        assert_eq!(read(&p).unwrap().title, None);
        write_names(&p, "T", None).unwrap();
        assert_eq!(read(&p).unwrap().title.as_deref(), Some("T"));
        assert!(read(&dir.path().join("missing.wav")).is_err());
    }
}
