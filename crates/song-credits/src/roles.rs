//! The roles Murmur shows, and how each source words them.

use serde::{Deserialize, Serialize};

/// In the order they're shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Role {
    Producer,
    Writer,
    Composer,
    Lyricist,
    Arranger,
    Remixer,
    Performer,
    Recording,
    Mixing,
    Mastering,
    Engineer,
}

impl Role {
    pub fn label(self) -> &'static str {
        match self {
            Role::Producer => "Producer",
            Role::Writer => "Writer",
            Role::Composer => "Composer",
            Role::Lyricist => "Lyricist",
            Role::Arranger => "Arranger",
            Role::Remixer => "Remixer",
            Role::Performer => "Musicians",
            Role::Recording => "Recording",
            Role::Mixing => "Mixing",
            Role::Mastering => "Mastering",
            Role::Engineer => "Engineer",
        }
    }
}

/// A role as a distributor or Discogs words it ("Mixing Engineer",
/// "Written-By", "Co-Producer [Additional]"), with the extra words kept as a
/// detail. `None` for roles that aren't about making the song (artwork,
/// publishers, performers already named as its artists).
pub fn read_role(raw: &str) -> Option<(Role, Option<String>)> {
    // Discogs puts notes in square brackets: "Producer [Additional]".
    let (name, note) = match raw.split_once('[') {
        Some((a, b)) => (a, Some(b.trim_end_matches(']').trim().to_string())),
        None => (raw, None),
    };
    let mut words = name
        .to_lowercase()
        .replace('-', " ")
        .split_whitespace()
        .map(str::to_string)
        .collect::<Vec<_>>();
    let mut extra: Vec<String> = Vec::new();
    words.retain(|w| {
        let q = ["co", "additional", "executive", "assistant"].contains(&w.as_str());
        if q {
            extra.push(w.clone());
        }
        !q
    });
    let role = match words.join(" ").as_str() {
        "producer" | "produced by" | "music producer" => Role::Producer,
        "writer" | "written by" | "songwriter" | "composer lyricist" | "author composer" => {
            Role::Writer
        }
        "composer" | "composed by" | "music by" => Role::Composer,
        "lyricist" | "lyrics by" | "words by" | "author" => Role::Lyricist,
        "arranger" | "arranged by" => Role::Arranger,
        "remixer" | "remix" | "remix by" | "remixed by" => Role::Remixer,
        "recording engineer" | "recorded by" => Role::Recording,
        "mixer" | "mixing engineer" | "mixed by" | "mix engineer" => Role::Mixing,
        "mastering engineer" | "mastered by" | "masterer" => Role::Mastering,
        "engineer" | "studio engineer" => Role::Engineer,
        _ => return None,
    };
    if let Some(n) = note.filter(|n| !n.is_empty()) {
        extra.push(n.to_lowercase());
    }
    Some((role, (!extra.is_empty()).then(|| extra.join(", "))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_roles() {
        assert_eq!(read_role("Producer"), Some((Role::Producer, None)));
        assert_eq!(read_role("Written-By"), Some((Role::Writer, None)));
        assert_eq!(read_role("Mixing  Engineer"), Some((Role::Mixing, None)));
        assert_eq!(
            read_role("Co-Producer"),
            Some((Role::Producer, Some("co".into())))
        );
        assert_eq!(
            read_role("Producer [Additional]"),
            Some((Role::Producer, Some("additional".into())))
        );
        assert_eq!(read_role("Music Publisher"), None);
        assert_eq!(read_role("Artwork"), None);
    }
}
