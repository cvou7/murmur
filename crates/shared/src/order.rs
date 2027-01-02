//! Places in a list as short text, so a song can go between two others
//! without touching them, and two people adding at once don't clash.
//!
//! A place is a base-62 fraction, compared as text. It never ends in `0`:
//! there would be no room before it.

const ABC: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
/// Longest place kept. Past it the whole list is spaced out again.
pub const MAX: usize = 64;
/// Appending counts up in the first digits instead of halving what's left.
const HEAD: usize = 5;
const STEP: i64 = 62;

fn digit(c: u8) -> Option<u128> {
    ABC.iter().position(|&a| a == c).map(|p| p as u128)
}

pub fn valid(p: &str) -> bool {
    !p.is_empty() && p.len() <= MAX && !p.ends_with('0') && p.bytes().all(|c| digit(c).is_some())
}

fn number(digits: &[u8], len: usize) -> u128 {
    (0..len).fold(0, |n, i| {
        n * 62 + digits.get(i).and_then(|&c| digit(c)).unwrap_or(0)
    })
}

fn text(mut n: u128, len: usize) -> String {
    let mut out = vec![b'0'; len];
    for slot in out.iter_mut().rev() {
        *slot = ABC[(n % 62) as usize];
        n /= 62;
    }
    while out.last() == Some(&b'0') {
        out.pop();
    }
    String::from_utf8(out).expect("the digits are ASCII")
}

/// `n` places between `after` and `before`, in order. None when there's no
/// room (or the two aren't in order): space the list out again.
pub fn between(after: Option<&str>, before: Option<&str>, n: usize) -> Option<Vec<String>> {
    if n == 0 {
        return Some(vec![]);
    }
    let whole = 62i64.pow(HEAD as u32);
    let count = |start: i64| -> Option<Vec<String>> {
        let end = start.checked_add(STEP * n as i64)?;
        (start > 0 && end < whole).then(|| {
            (0..n as i64)
                .map(|i| text((start + i * STEP) as u128, HEAD))
                .collect()
        })
    };
    let head = |p: &str| number(p.as_bytes(), HEAD) as i64 / STEP * STEP;
    match (after, before) {
        (None, None) => count(whole / 2 / STEP * STEP + 1),
        (Some(a), None) => count(head(a) + STEP + 1).or_else(|| fraction(a, None, n)),
        (None, Some(b)) => {
            count(head(b) - STEP * n as i64 + 1).or_else(|| fraction("", Some(b), n))
        }
        (Some(a), Some(b)) if a < b => fraction(a, Some(b), n),
        _ => None,
    }
}

fn fraction(a: &str, b: Option<&str>, n: usize) -> Option<Vec<String>> {
    let (a, b) = (a.as_bytes(), b.map(str::as_bytes));
    // The start both share stays as it is.
    let shared = b.map_or(0, |b| {
        (0..b.len())
            .take_while(|&i| a.get(i).copied().unwrap_or(b'0') == b[i])
            .count()
    });
    let a_rest = a.get(shared..).unwrap_or(&[]);
    for len in 1..=20 {
        let lo = number(a_rest, len);
        let hi = b.map_or(62u128.pow(len as u32), |b| number(&b[shared..], len));
        // `lo` may be cut short, so only what's a whole step past it counts.
        let gap = hi.saturating_sub(lo + 1);
        let step = gap / (n as u128 + 1);
        if step == 0 {
            continue;
        }
        let start: String = (0..shared)
            .map(|i| a.get(i).copied().unwrap_or(b'0') as char)
            .collect();
        let out: Vec<String> = (1..=n as u128)
            .map(|i| start.clone() + &text(lo + step * i, len))
            .collect();
        return out.iter().all(|p| valid(p)).then_some(out);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(a: Option<&str>, b: Option<&str>, n: usize) -> Vec<String> {
        let out = between(a, b, n).unwrap_or_else(|| panic!("no room: {a:?} {b:?} {n}"));
        assert_eq!(out.len(), n);
        let mut last = a.unwrap_or("").to_string();
        for p in &out {
            assert!(valid(p), "{p}");
            assert!(*p > last, "{p} after {last} ({a:?} {b:?} {n})");
            last = p.clone();
        }
        if let Some(b) = b {
            assert!(last.as_str() < b, "{last} before {b}");
        }
        out
    }

    #[test]
    fn places_are_always_between() {
        let first = check(None, None, 3);
        check(Some(&first[0]), Some(&first[1]), 1);
        check(Some(&first[0]), Some(&first[1]), 5000);
        check(None, Some(&first[0]), 40);
        check(Some(&first[2]), None, 5000);
        for (a, b) in [
            ("1", "2"),
            ("1", "11"),
            ("1zzz", "2"),
            ("1", "101"),
            ("zzzzz", "zzzzzz1"),
        ] {
            check(Some(a), Some(b), 1);
            check(Some(a), Some(b), 7);
        }
        check(Some("zzzzzz"), None, 3);
        check(None, Some("00001"), 3);
        assert_eq!(between(Some("2"), Some("1"), 1), None);
        assert_eq!(between(Some("2"), Some("2"), 1), None);
    }

    #[test]
    fn adding_at_either_end_stays_short() {
        let mut last = check(None, None, 1)[0].clone();
        let mut first = last.clone();
        for _ in 0..5000 {
            last = check(Some(&last), None, 1)[0].clone();
            first = check(None, Some(&first), 1)[0].clone();
        }
        assert!(last.len() <= HEAD && first.len() <= HEAD);
    }

    #[test]
    fn the_same_gap_runs_out_only_after_many() {
        let (a, mut b) = ("V1".to_string(), "V2".to_string());
        let mut n = 0;
        while let Some(p) = between(Some(&a), Some(&b), 1) {
            assert!(p[0] > a && p[0] < b);
            b = p[0].clone();
            n += 1;
        }
        assert!(n > 100, "{n}");
    }

    #[test]
    fn odd_places_are_refused() {
        for p in ["", "10", "é", "a b", &"1".repeat(65)] {
            assert!(!valid(p), "{p}");
        }
    }
}
