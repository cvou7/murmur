//! Reading credits out of a title or description, and deciding what a song's
//! artists should be. No network here: `decide` gets what the sites said.
//!
//! The rules lean towards doing nothing. A list such as "B & C" or "B x C" is
//! only split when a site that matched the song lists the parts separately,
//! because "&" and "x" are often part of a real name ("Simon & Garfunkel").
//! Anything found by matching another site is a suggestion for the user to
//! review; only a single name credited in the title ("(w/ B)") is applied on
//! its own, the way "(feat. B)".

use murmur_core::names::{bracket_groups, compact, split_dash, tidy, FEATURE_WORDS};
use serde::{Deserialize, Serialize};

/// Names credited together in a title or description, as written, and that
/// text split at list separators. One part means a single name.
#[derive(Debug, Clone, PartialEq)]
pub struct CreditList {
    pub whole: String,
    pub parts: Vec<String>,
}

impl CreditList {
    fn new(text: &str) -> Option<CreditList> {
        let whole = clean_list(text)?;
        let parts = split_list(&whole);
        Some(CreditList { whole, parts })
    }
}

/// Words that start a credit inside brackets in a title.
const WITH_WORDS: &[&str] = &["with", "w/"];

/// The credits a title names: "(feat. B)", "[ft. B & C]", "(with B)",
/// "(w/ B)", " feat. B" after the title, and "A x B - Title" when the
/// uploader is one of the names. Producer credits ("prod.") never count.
pub fn from_title(title: &str, uploader: Option<&str>) -> Vec<CreditList> {
    let title = &plain_brackets(title);
    let mut out = Vec::new();
    for (inner, _) in bracket_groups(title) {
        if let Some(rest) = after_credit_word(inner, true) {
            out.extend(CreditList::new(rest));
        } else if let Some(rest) = unbracketed_credit(inner) {
            // 「 THE LONGEST NIGHT feat. luna lenta 」
            out.extend(CreditList::new(&rest));
        }
    }
    // Unbracketed credits, in the song part and the artist part of a title.
    let outside = without_brackets(title);
    let (left, right) = match split_dash(&outside) {
        Some((l, r)) => (Some(l), r),
        None => (None, outside.clone()),
    };
    for part in left.iter().chain(std::iter::once(&right)) {
        if let Some(rest) = unbracketed_credit(part) {
            out.extend(CreditList::new(&rest));
        }
    }
    // "A x B - Title" or "A & B - Title" uploaded by A or B.
    if let (Some(left), Some(up)) = (left, uploader) {
        let main = match unbracketed_credit_at(&left) {
            Some(i) => left[..i].trim().to_string(),
            None => left.clone(),
        };
        // An uploader with an alias in brackets ("qwerrxr [qx]") is matched
        // with and without it.
        let ups = [compact(up), compact(&without_brackets(up))];
        let is_up = |s: &str| {
            let k = compact(s);
            !k.is_empty() && ups.contains(&k)
        };
        if let Some(list) = CreditList::new(&main) {
            if list.parts.len() > 1 && !is_up(&list.whole) && list.parts.iter().any(|p| is_up(p)) {
                out.push(list);
            }
        }
    }
    dedupe_lists(out)
}

/// Credit lines in a description: lines that start with "feat.", "ft.",
/// "featuring" or "w/". Lines naming accounts ("@name"), links or long
/// sentences are skipped: an account name isn't the artist's name.
pub fn from_description(description: &str) -> Vec<CreditList> {
    let mut out = Vec::new();
    for line in description.lines().take(40) {
        let line = line.trim_start_matches(|c: char| c.is_whitespace() || "-•*·>".contains(c));
        let lower = line.to_lowercase();
        let rest = FEATURE_WORDS.iter().chain(["w/"].iter()).find_map(|w| {
            let rest = lower.strip_prefix(w)?;
            // "w/B" has no space; the others need one ("feature" isn't "feat").
            (w.ends_with('/') || rest.starts_with([' ', ':']))
                .then(|| &line[line.len() - rest.len()..])
        });
        let Some(rest) = rest else { continue };
        let rest = rest.trim_start_matches([' ', ':']);
        if rest.contains('@') || rest.contains("http") || rest.chars().count() > 80 {
            continue;
        }
        out.extend(CreditList::new(rest));
    }
    dedupe_lists(out)
}

/// Other brackets as round ones: "{FT. X}", "【MV】", "「 Title 」".
fn plain_brackets(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '{' | '【' | '「' | '『' | '〔' | '（' => '(',
            '}' | '】' | '」' | '』' | '〕' | '）' => ')',
            c => c,
        })
        .collect()
}

/// The text after a credit word at the start of `s` ("feat. B" → "B").
/// "+B" and "(+ B)" count too: the scene's way of writing "with".
fn after_credit_word(s: &str, with_too: bool) -> Option<&str> {
    let lower = s.to_ascii_lowercase();
    let words = FEATURE_WORDS
        .iter()
        .chain(if with_too { WITH_WORDS } else { &[] }.iter())
        .chain(if with_too { &["+"][..] } else { &[] }.iter());
    for w in words {
        let Some(rest) = lower.strip_prefix(w) else {
            continue;
        };
        let ok = if w.ends_with('/') || w.ends_with('.') || *w == "+" {
            // "w/B", "feat.B", "+B": no space needed.
            rest.trim_start()
                .chars()
                .next()
                .is_some_and(|c| c.is_alphanumeric())
        } else {
            rest.starts_with(' ')
        };
        if ok {
            let r = s[s.len() - rest.len()..].trim();
            return (!r.is_empty()).then_some(r);
        }
    }
    None
}

/// Where an unbracketed credit starts: " feat. B", " ft B", " featuring B",
/// " w/ B", " w/B", " feat.B" or " +B" (a "+" right before a name).
fn unbracketed_credit_at(s: &str) -> Option<usize> {
    let lower = format!("{} ", s.to_ascii_lowercase());
    let mut at = FEATURE_WORDS
        .iter()
        .chain(["w/"].iter())
        .filter_map(|w| lower.find(&format!(" {w} ")))
        .min();
    for w in ["w/", "feat.", "ft.", "+"] {
        let pat = format!(" {w}");
        let mut from = 0;
        while let Some(i) = lower[from..].find(&pat).map(|i| i + from) {
            let next = lower[i + pat.len()..].chars().next();
            if next.is_some_and(|c| c.is_alphanumeric()) {
                at = Some(at.map_or(i, |a| a.min(i)));
                break;
            }
            from = i + pat.len();
        }
    }
    at
}

fn unbracketed_credit(s: &str) -> Option<String> {
    let i = unbracketed_credit_at(s)?;
    let rest = &s[i + 1..];
    after_credit_word(rest, true).map(str::to_string)
}

fn without_brackets(s: &str) -> String {
    let mut t = s.to_string();
    for (_, whole) in bracket_groups(s) {
        t = t.replacen(whole, " ", 1);
    }
    tidy(&t)
}

/// A credit's text without a trailing producer credit or punctuation.
fn clean_list(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let mut end = text.len();
    for stop in [
        " prod.",
        " prod ",
        " prod by",
        " produced by",
        " | ",
        " - ",
        "(",
        "[",
    ] {
        if let Some(i) = lower.find(stop) {
            end = end.min(i);
        }
    }
    let t = tidy(&text[..end]);
    let t =
        t.trim_matches(|c: char| c == ',' || c == '.' || c == ')' || c == ']' || c.is_whitespace());
    (!t.is_empty()).then(|| t.to_string())
}

/// Splits a credit list at ", ", " & ", " x ", " and ", " + " and " / ".
pub fn split_list(text: &str) -> Vec<String> {
    let mut s = format!(" {text} ");
    for sep in [",", ";", " & ", " x ", " X ", " × ", " and ", " + ", " / "] {
        s = s.replace(sep, "\u{1}");
    }
    let mut seen = std::collections::HashSet::new();
    s.split('\u{1}')
        .map(tidy)
        .filter(|p| !p.is_empty() && seen.insert(compact(p)))
        .collect()
}

fn dedupe_lists(lists: Vec<CreditList>) -> Vec<CreditList> {
    let mut seen = std::collections::HashSet::new();
    lists
        .into_iter()
        .filter(|l| seen.insert(compact(&l.whole)))
        .collect()
}

/// A site's artist list for a song that matched this one exactly.
#[derive(Debug, Clone, PartialEq)]
pub struct SiteCredits {
    /// "YouTube Music" or "MusicBrainz".
    pub site: &'static str,
    pub artists: Vec<String>,
}

/// One set of artists the user can pick, and who says so.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub artists: Vec<String>,
    /// "the title", "the description", "YouTube Music", "MusicBrainz", "now".
    pub from: Vec<String>,
}

/// What to do with a song's artists.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Decision {
    /// Artists to save at once: only single names credited in the title.
    pub apply: Option<Vec<String>>,
    /// Found by matching and agreeing with everything else: shown with Apply.
    pub found: Option<Choice>,
    /// Sources disagree or a list can't be split for sure: the user picks.
    /// The first choice is always the artists as they are.
    pub review: Option<Vec<Choice>>,
}

fn keys(list: &[String]) -> Vec<String> {
    list.iter()
        .map(|a| compact(a))
        .filter(|k| !k.is_empty())
        .collect()
}

fn contains(list: &[String], name: &str) -> bool {
    let k = compact(name);
    !k.is_empty() && list.iter().any(|a| compact(a) == k)
}

fn subset(a: &[String], b: &[String]) -> bool {
    let bk = keys(b);
    keys(a).iter().all(|k| bk.contains(k))
}

fn same(a: &[String], b: &[String]) -> bool {
    subset(a, b) && subset(b, a)
}

fn push_new(list: &mut Vec<String>, name: &str) -> bool {
    if contains(list, name) {
        return false;
    }
    list.push(name.to_string());
    true
}

/// Decides a song's artists from its current artists, the credits read from
/// its title (`title`) and description (`described`), and the artist lists of
/// sites whose song matched it exactly (`sites`).
///
/// - A single name credited in the title is added at once.
/// - A list ("B & C") is split only when a matching site lists every part,
///   kept whole when a site lists it whole, and otherwise left for review.
/// - When a site's list holds everything the song has and more, the fuller
///   list is offered (sites drop features, they rarely add wrong ones).
/// - When lists disagree (each has a name the other lacks), every version is
///   offered for review, and nothing changes until the user picks.
pub fn decide(
    current: &[String],
    title: &[CreditList],
    described: &[CreditList],
    sites: &[SiteCredits],
    known: &dyn Fn(&str) -> bool,
) -> Decision {
    let mut d = Decision::default();
    let mut now = current.to_vec();

    // 1. Single names credited in the title: as sure as "feat.".
    let mut applied = false;
    for l in title.iter().filter(|l| l.parts.len() == 1) {
        let covered = now.iter().any(|a| {
            let (ak, lk) = (compact(a), compact(&l.whole));
            ak == lk || (!lk.is_empty() && ak.contains(&lk) && a.contains([',', '&']))
        });
        if !covered {
            applied |= push_new(&mut now, &l.whole);
        }
    }
    if applied {
        d.apply = Some(now.clone());
    }

    // 2. Lists and description credits, settled by the sites where possible.
    let mut proposed = now.clone();
    let mut by_sites = false;
    let mut unsure: Vec<(&CreditList, &'static str)> = Vec::new();
    let lists = title
        .iter()
        .filter(|l| l.parts.len() > 1)
        .map(|l| (l, "the title"))
        .chain(described.iter().map(|l| (l, "the description")));
    for (l, where_) in lists {
        let split_by = sites
            .iter()
            .find(|s| l.parts.iter().all(|p| contains(&s.artists, p)));
        let whole_by = sites.iter().find(|s| contains(&s.artists, &l.whole));
        // Every part is an artist the library already has, and the whole isn't.
        let split_by_library =
            l.parts.len() > 1 && !known(&l.whole) && l.parts.iter().all(|p| known(p));
        if split_by.is_some() || split_by_library {
            // Replace a whole "B & C" with its parts.
            if let Some(i) = proposed
                .iter()
                .position(|a| compact(a) == compact(&l.whole))
            {
                proposed.remove(i);
                for (j, p) in l.parts.iter().enumerate() {
                    if !contains(&proposed, p) {
                        proposed.insert((i + j).min(proposed.len()), p.clone());
                    }
                }
            } else {
                for p in &l.parts {
                    push_new(&mut proposed, p);
                }
            }
            by_sites = true;
        } else if whole_by.is_some() || (l.parts.len() > 1 && known(&l.whole)) {
            // A site or the library knows the whole as one name.
            by_sites |= push_new(&mut proposed, &l.whole);
        } else if l.parts.iter().all(|p| contains(&proposed, p))
            || contains(&proposed, &l.whole) && l.parts.len() == 1
        {
            // Already credited.
        } else {
            unsure.push((l, where_));
        }
    }

    // 3. The sites' own lists: the fuller one wins when one holds the other.
    let mut conflicts: Vec<&SiteCredits> = Vec::new();
    for s in sites {
        if s.artists.is_empty() || subset(&s.artists, &proposed) {
            continue;
        }
        if subset(&proposed, &s.artists) {
            for a in &s.artists {
                by_sites |= push_new(&mut proposed, a);
            }
        } else {
            conflicts.push(s);
        }
    }

    let library_split = by_library(title, described, sites, known);
    let sources = |_: &[&str]| -> Vec<String> {
        let mut f: Vec<String> = sites
            .iter()
            .filter(|s| subset(&s.artists, &proposed) && !s.artists.is_empty())
            .map(|s| s.site.to_string())
            .collect();
        if library_split {
            f.push("artists in your library".into());
        }
        f.dedup();
        f
    };

    if !conflicts.is_empty() || !unsure.is_empty() {
        let mut choices = vec![Choice {
            artists: now.clone(),
            from: vec!["now".into()],
        }];
        let mut add = |c: Choice| {
            if !choices.iter().any(|x| same(&x.artists, &c.artists)) {
                choices.push(c);
            }
        };
        if !same(&proposed, &now) {
            add(Choice {
                artists: proposed.clone(),
                from: sources(&[]),
            });
        }
        for s in &conflicts {
            let mut list = s.artists.clone();
            // Keep the names that every source agrees on in front.
            list.sort_by_key(|a| !contains(&now, a));
            add(Choice {
                artists: list,
                from: vec![s.site.to_string()],
            });
        }
        for (l, where_) in &unsure {
            let mut whole = proposed.clone();
            push_new(&mut whole, &l.whole);
            let mut split = proposed
                .iter()
                .filter(|a| compact(a) != compact(&l.whole))
                .cloned()
                .collect::<Vec<_>>();
            for p in &l.parts {
                push_new(&mut split, p);
            }
            if l.parts.len() > 1 {
                add(Choice {
                    artists: split,
                    from: vec![format!("{where_}, as separate artists")],
                });
                add(Choice {
                    artists: whole,
                    from: vec![format!("{where_}, as one artist")],
                });
            } else {
                add(Choice {
                    artists: whole,
                    from: vec![where_.to_string()],
                });
            }
        }
        if choices.len() > 1 {
            d.review = Some(choices);
        }
    } else if by_sites && proposed != now {
        // More names, or a list split the way the sites have it.
        d.found = Some(Choice {
            artists: proposed.clone(),
            from: sources(&[]),
        });
    }
    d
}

/// Whether a list was split only because the library knows every part.
fn by_library(
    title: &[CreditList],
    described: &[CreditList],
    sites: &[SiteCredits],
    known: &dyn Fn(&str) -> bool,
) -> bool {
    title.iter().chain(described).any(|l| {
        l.parts.len() > 1
            && !known(&l.whole)
            && l.parts.iter().all(|p| known(p))
            && !sites
                .iter()
                .any(|s| l.parts.iter().all(|p| contains(&s.artists, p)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    fn wholes(l: &[CreditList]) -> Vec<&str> {
        l.iter().map(|l| l.whole.as_str()).collect()
    }

    fn dec(c: &[String], t: &[CreditList], d: &[CreditList], s: &[SiteCredits]) -> Decision {
        decide(c, t, d, s, &|_| false)
    }

    #[test]
    fn a_list_splits_when_the_library_knows_every_part() {
        let title = from_title("Song (w/ mod, stobart)", Some("AYVN"));
        let known = |n: &str| ["mod", "stobart", "ayvn"].contains(&compact(n).as_str());
        let d = decide(&v(&["AYVN"]), &title, &[], &[], &known);
        let f = d.found.unwrap();
        assert_eq!(f.artists, v(&["AYVN", "mod", "stobart"]));
        assert_eq!(f.from, v(&["artists in your library"]));
        // A known duo stays whole.
        let title = from_title("Song (feat. Simon & Garfunkel)", Some("A"));
        let known =
            |n: &str| ["simon", "garfunkel", "simonandgarfunkel"].contains(&compact(n).as_str());
        let d = decide(&v(&["A", "Simon & Garfunkel"]), &title, &[], &[], &known);
        assert_eq!(d, Decision::default());
    }

    fn site(site: &'static str, a: &[&str]) -> SiteCredits {
        SiteCredits {
            site,
            artists: v(a),
        }
    }

    #[test]
    fn title_credit_styles() {
        assert_eq!(wholes(&from_title("Song (feat. B)", Some("A"))), ["B"]);
        assert_eq!(
            wholes(&from_title("Song [ft. B & C]", Some("A"))),
            ["B & C"]
        );
        assert_eq!(wholes(&from_title("Song (w/ B)", Some("A"))), ["B"]);
        assert_eq!(wholes(&from_title("Song (w/B)", Some("A"))), ["B"]);
        assert_eq!(wholes(&from_title("Song (with B)", Some("A"))), ["B"]);
        assert_eq!(
            wholes(&from_title("Song feat. B, C & D", Some("A"))),
            ["B, C & D"]
        );
        assert_eq!(
            from_title("Song feat. B, C & D", Some("A"))[0].parts,
            v(&["B", "C", "D"])
        );
        assert_eq!(wholes(&from_title("A feat. B - Song", Some("A"))), ["B"]);
        assert_eq!(wholes(&from_title("Song w/ B (prod. C)", Some("A"))), ["B"]);
        assert_eq!(
            wholes(&from_title("Song feat. B prod. C", Some("A"))),
            ["B"]
        );
    }

    #[test]
    fn credit_styles_from_the_library() {
        assert_eq!(wholes(&from_title("saving ft cru", Some("1mint"))), ["cru"]);
        assert_eq!(
            wholes(&from_title("skin ft sennai (263jj)", Some("1mint"))),
            ["sennai"]
        );
        assert_eq!(
            wholes(&from_title(
                "chaindiver (w/lunanescence)",
                Some("Mil3sperhou")
            )),
            ["lunanescence"]
        );
        let l = from_title("Transgression. w/mod,stobart", Some("AYVN"));
        assert_eq!(l[0].parts, v(&["mod", "stobart"]));
        let l = from_title("DOOM! [W/BVNG & KILLKARMA]", Some("JsMn"));
        assert_eq!(l[0].parts, v(&["BVNG", "KILLKARMA"]));
        let l = from_title("ASCEND w/ zephyr x hyphr", Some("UNKXWN"));
        assert_eq!(l[0].parts, v(&["zephyr", "hyphr"]));
        assert_eq!(
            wholes(&from_title(
                "「 THE LONGEST NIGHT feat. luna lenta 」",
                Some("nuphory")
            )),
            ["luna lenta"]
        );
        assert_eq!(wholes(&from_title("Song {FT. B}", Some("A"))), ["B"]);
        assert_eq!(
            wholes(&from_title("かめりあ feat.初音ミク", Some("Camellia"))),
            ["初音ミク"]
        );
        assert_eq!(
            wholes(&from_title("echoes +dennis", Some("Sevrd"))),
            ["dennis"]
        );
        assert_eq!(
            wholes(&from_title("alignment (+ kaumai)", Some("airy"))),
            ["kaumai"]
        );
        assert_eq!(
            wholes(&from_title("dart(@ayowitty)ft. TJAY", Some("ayowitty"))),
            ["TJAY"]
        );
        assert_eq!(
            wholes(&from_title(
                "its not easy ft sennai prod sennai veilvate",
                Some("1mint")
            )),
            ["sennai"]
        );
        let l = from_title("Leftoz x QWERRXR - deep", Some("qwerrxr [qx]"));
        assert_eq!(l[0].parts, v(&["Leftoz", "QWERRXR"]));
        let l = from_title("akiaura, LONOWN, STM - Internet Shelter", Some("akiaura"));
        assert_eq!(l[0].parts, v(&["akiaura", "LONOWN", "STM"]));
    }

    #[test]
    fn remixes_duos_and_handles_name_nobody() {
        assert!(from_title("ooes - права (killxve x stayson remix)", Some("killxve")).is_empty());
        assert!(from_title("Song (key vs. locket)", Some("A")).is_empty());
        assert!(from_title("carey price @onegloww", Some("2wo7ven")).is_empty());
        assert!(from_title("Song + Other Song", Some("A")).is_empty());
        assert!(from_title("A + B", Some("A")).is_empty());
    }

    #[test]
    fn producers_and_plain_titles_name_nobody() {
        assert!(from_title("Song (prod. C)", Some("A")).is_empty());
        assert!(from_title("Song", Some("A")).is_empty());
        assert!(from_title("Without You", Some("A")).is_empty());
        assert!(from_title("Song (Withdrawn Mix)", Some("A")).is_empty());
        assert!(from_title("Song (Remix)", Some("A")).is_empty());
    }

    #[test]
    fn dash_lists_count_only_when_the_uploader_is_in_them() {
        let l = from_title("A x B - Song", Some("A"));
        assert_eq!(wholes(&l), ["A x B"]);
        assert_eq!(l[0].parts, v(&["A", "B"]));
        assert!(from_title("Simon & Garfunkel - The Boxer", Some("Simon & Garfunkel")).is_empty());
        assert!(from_title("C x D - Song", Some("A")).is_empty());
        assert!(from_title("A - Song", Some("A")).is_empty());
    }

    #[test]
    fn description_lines() {
        let d = "new song out now\nfeat. B & C\nprod. D\n";
        assert_eq!(wholes(&from_description(d)), ["B & C"]);
        assert_eq!(wholes(&from_description("ft: B")), ["B"]);
        assert_eq!(wholes(&from_description("- w/ B")), ["B"]);
        assert!(from_description("ft. @someone").is_empty());
        assert!(from_description("featuring https://x.y").is_empty());
        assert!(from_description("feature film soundtrack").is_empty());
        assert!(from_description("featured on the radio").is_empty());
    }

    #[test]
    fn single_title_credit_is_applied() {
        let d = dec(&v(&["A"]), &from_title("Song (w/ B)", Some("A")), &[], &[]);
        assert_eq!(d.apply, Some(v(&["A", "B"])));
        assert_eq!(d.found, None);
        assert_eq!(d.review, None);
    }

    #[test]
    fn already_credited_changes_nothing() {
        let d = dec(
            &v(&["A", "B"]),
            &from_title("Song (feat. B)", Some("A")),
            &[],
            &[],
        );
        assert_eq!(d, Decision::default());
        let d = dec(&v(&["A"]), &[], &[], &[site("MusicBrainz", &["A"])]);
        assert_eq!(d, Decision::default());
    }

    #[test]
    fn a_list_splits_only_when_a_site_lists_the_parts() {
        let title = from_title("Song (feat. B & C)", Some("A"));
        // "B & C" was saved whole.
        let now = v(&["A", "B & C"]);
        let d = dec(&now, &title, &[], &[site("MusicBrainz", &["A", "B", "C"])]);
        assert_eq!(d.found.unwrap().artists, v(&["A", "B", "C"]));
        let d = dec(&now, &title, &[], &[]);
        let r = d.review.unwrap();
        assert_eq!(r[0].artists, now);
        assert!(r.iter().any(|c| c.artists == v(&["A", "B", "C"])));
    }

    #[test]
    fn a_name_with_and_in_it_stays_whole_when_a_site_says_so() {
        let title = from_title("Song (feat. Simon & Garfunkel)", Some("A"));
        let now = v(&["A", "Simon & Garfunkel"]);
        let d = dec(
            &now,
            &title,
            &[],
            &[site("MusicBrainz", &["A", "Simon & Garfunkel"])],
        );
        assert_eq!(d, Decision::default());
    }

    #[test]
    fn the_fuller_list_wins_when_one_holds_the_other() {
        let d = dec(&v(&["A"]), &[], &[], &[site("YouTube Music", &["A", "B"])]);
        let f = d.found.unwrap();
        assert_eq!(f.artists, v(&["A", "B"]));
        assert_eq!(f.from, v(&["YouTube Music"]));
        let d = dec(
            &v(&["A"]),
            &[],
            &[],
            &[
                site("YouTube Music", &["A", "B"]),
                site("MusicBrainz", &["A"]),
            ],
        );
        assert_eq!(d.found.unwrap().artists, v(&["A", "B"]));
    }

    #[test]
    fn disagreeing_sites_are_left_for_review() {
        let d = dec(
            &v(&["A"]),
            &[],
            &[],
            &[
                site("YouTube Music", &["A", "B"]),
                site("MusicBrainz", &["A", "C"]),
            ],
        );
        assert_eq!(d.found, None);
        let r = d.review.unwrap();
        assert_eq!(r[0].artists, v(&["A"]));
        assert!(r.iter().any(|c| c.artists == v(&["A", "B"])));
        assert!(r.iter().any(|c| c.artists == v(&["A", "C"])));
    }

    #[test]
    fn a_dash_list_without_a_site_is_left_for_review() {
        let title = from_title("A x B - Song", Some("A"));
        let d = dec(&v(&["A"]), &title, &[], &[]);
        let r = d.review.unwrap();
        assert!(r.iter().any(|c| c.artists == v(&["A", "B"])));
        assert!(r.iter().any(|c| c.artists == v(&["A", "A x B"])));
        let d = dec(&v(&["A"]), &title, &[], &[site("MusicBrainz", &["A", "B"])]);
        assert_eq!(d.found.unwrap().artists, v(&["A", "B"]));
    }

    #[test]
    fn description_credits_are_never_applied_alone() {
        let d = dec(&v(&["A"]), &[], &from_description("ft. B"), &[]);
        assert_eq!(d.apply, None);
        assert_eq!(d.review.unwrap()[1].artists, v(&["A", "B"]));
        let d = dec(
            &v(&["A"]),
            &[],
            &from_description("ft. B"),
            &[site("MusicBrainz", &["A", "B"])],
        );
        assert_eq!(d.found.unwrap().artists, v(&["A", "B"]));
    }

    #[test]
    fn tyler_stays_one_artist() {
        let d = dec(
            &v(&["Tyler, the Creator"]),
            &[],
            &[],
            &[site("MusicBrainz", &["Tyler, the Creator"])],
        );
        assert_eq!(d, Decision::default());
    }
}
