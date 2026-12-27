//! The maths of a battle: how strong each item is from the picks so far,
//! which pair to show next, how many picks settle a ranking, and ratings
//! suggested from the ranking. No database here, so it's all easy to test.
//!
//! **Strength** is a Bradley–Terry fit: each item gets a strength `p` such
//! that A beats B with chance `pA / (pA + pB)`. Every item also starts with
//! one win and one loss against an imaginary item of strength 1, so a single
//! pick doesn't send a song to the top or bottom of the scale, and items
//! that haven't played stay in the middle. Strengths are reported as
//! `ln p` (0 is average).
//!
//! **Pairs** work like a Swiss tournament: the item that has played least
//! goes next, against the closest-ranked item it hasn't met. Early picks
//! spread everyone out; later ones settle neighbours, which is where a
//! ranking is unsure. No pair is shown twice (a skipped pair counts as met).

/// One pick: `a` against `b`, and which won. `None` is a skipped pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Vote {
    pub a: usize,
    pub b: usize,
    pub winner: Option<usize>,
}

/// Picks after which the ranking counts as settled: about `n·log2(n)/2`,
/// at least enough for everyone to play once (`n - 1`), and never more
/// than every pair.
pub fn target(n: usize) -> usize {
    if n < 2 {
        return 0;
    }
    let all = n * (n - 1) / 2;
    let settle = ((n as f64) * (n as f64).log2() / 2.0).ceil() as usize;
    settle.max(n - 1).min(all)
}

/// The fitted strength of each item, as `ln p`.
pub fn strengths(n: usize, votes: &[Vote]) -> Vec<f64> {
    // Prior: one win and one loss against an item of strength 1.
    const PRIOR_WINS: f64 = 1.0;
    const PRIOR_GAMES: f64 = 2.0;
    let mut wins = vec![PRIOR_WINS; n];
    let mut games: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
    for v in votes {
        let Some(w) = v.winner else { continue };
        if v.a >= n || v.b >= n || v.a == v.b {
            continue;
        }
        wins[w] += 1.0;
        games[v.a].push((v.b, 1.0));
        games[v.b].push((v.a, 1.0));
    }
    let mut p = vec![1.0f64; n];
    // Hunter's MM steps; converges quickly for the sizes a battle has.
    for _ in 0..300 {
        let mut next = vec![0.0; n];
        let mut moved: f64 = 0.0;
        for i in 0..n {
            let mut denom = PRIOR_GAMES / (p[i] + 1.0);
            for &(j, g) in &games[i] {
                denom += g / (p[i] + p[j]);
            }
            next[i] = wins[i] / denom;
            moved = moved.max((next[i].ln() - p[i].ln()).abs());
        }
        p = next;
        if moved < 1e-9 {
            break;
        }
    }
    p.into_iter().map(f64::ln).collect()
}

/// One item's place in the ranking.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Standing {
    pub index: usize,
    pub strength: f64,
    pub wins: u32,
    pub losses: u32,
}

/// Items from strongest to weakest. Ties go to the one with more wins,
/// then to the earlier item in the list.
pub fn ranking(n: usize, votes: &[Vote]) -> Vec<Standing> {
    let s = strengths(n, votes);
    let mut out: Vec<Standing> = (0..n)
        .map(|i| Standing {
            index: i,
            strength: s[i],
            wins: 0,
            losses: 0,
        })
        .collect();
    for v in votes {
        let Some(w) = v.winner else { continue };
        if v.a >= n || v.b >= n {
            continue;
        }
        let l = if w == v.a { v.b } else { v.a };
        out[w].wins += 1;
        out[l].losses += 1;
    }
    out.sort_by(|x, y| {
        y.strength
            .partial_cmp(&x.strength)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(y.wins.cmp(&x.wins))
            .then(x.index.cmp(&y.index))
    });
    out
}

/// A small deterministic random source, so the same battle shows the same
/// pair after a restart.
struct Mix(u64);

impl Mix {
    fn next(&mut self) -> f64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// The next pair to show, or `None` once every pair has been met.
/// `seed` makes the choice repeatable (the battle and how many picks it has).
pub fn next_pair(n: usize, votes: &[Vote], seed: u64) -> Option<(usize, usize)> {
    if n < 2 {
        return None;
    }
    let mut met = vec![vec![false; n]; n];
    let mut played = vec![0u32; n];
    for v in votes {
        if v.a >= n || v.b >= n || v.a == v.b {
            continue;
        }
        met[v.a][v.b] = true;
        met[v.b][v.a] = true;
        played[v.a] += 1;
        played[v.b] += 1;
    }
    let s = strengths(n, votes);
    // The last pair's items wait a turn when there's anyone else to pick.
    let last: Vec<usize> = votes.last().map(|v| vec![v.a, v.b]).unwrap_or_default();
    let mut rng = Mix(seed ^ 0xA076_1D64_78BD_642F);
    let open = |i: usize| (0..n).any(|j| j != i && !met[i][j]);

    // First: who plays. Fewest games, not just played, then chance.
    let mut first: Option<(f64, usize)> = None;
    for (i, &games) in played.iter().enumerate() {
        if !open(i) {
            continue;
        }
        let waits = if last.contains(&i) { 0.5 } else { 0.0 };
        let key = games as f64 + waits + rng.next() * 0.1;
        if first.is_none_or(|(k, _)| key < k) {
            first = Some((key, i));
        }
    }
    let (_, a) = first?;

    // Then: the closest in strength it hasn't met, leaning towards those
    // that have played less.
    let avg = played.iter().map(|&g| g as f64).sum::<f64>() / n as f64;
    let mut second: Option<(f64, usize)> = None;
    for j in 0..n {
        if j == a || met[a][j] {
            continue;
        }
        let waits = if last.contains(&j) { 0.3 } else { 0.0 };
        let key = (s[a] - s[j]).abs()
            + 0.15 * (played[j] as f64 - avg).max(0.0)
            + waits
            + rng.next() * 0.05;
        if second.is_none_or(|(k, _)| key < k) {
            second = Some((key, j));
        }
    }
    let (_, b) = second?;
    // Which side each goes on is chance too, so the first pick isn't always left.
    Some(if rng.next() < 0.5 { (a, b) } else { (b, a) })
}

/// The scale ratings are suggested on when nothing is rated yet: the top
/// item gets this, the bottom one `DEFAULT_TOP - DEFAULT_SPREAD`.
pub const DEFAULT_TOP: f64 = 9.0;
pub const DEFAULT_SPREAD: f64 = 5.0;

/// Ratings suggested from strengths, in the order given, rounded to 0.1.
///
/// `anchors` are items that are already rated (`index`, rating). With two
/// or more that agree with the ranking, the suggestion is the straight line
/// through them, so the new ratings sit where the user's own would. With
/// one, it keeps that rating and spreads the rest at the default slope.
/// With none, the ranking is spread from 9.0 down to 4.0. A higher strength
/// never gets a lower suggestion.
pub fn suggest(strengths: &[f64], anchors: &[(usize, f64)]) -> Vec<f64> {
    let n = strengths.len();
    if n == 0 {
        return Vec::new();
    }
    let anchors: Vec<(f64, f64)> = anchors
        .iter()
        .filter(|(i, r)| *i < n && r.is_finite() && (0.0..=10.0).contains(r))
        .map(|&(i, r)| (strengths[i], r))
        .collect();
    let lo = strengths.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = strengths.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let range = hi - lo;
    // The default slope spreads the ranking over DEFAULT_SPREAD points.
    let slope0 = if range > 1e-6 {
        DEFAULT_SPREAD / range
    } else {
        0.0
    };

    let (slope, at, value) = match anchors.len() {
        0 => (slope0, (hi + lo) / 2.0, DEFAULT_TOP - DEFAULT_SPREAD / 2.0),
        _ => {
            let k = anchors.len() as f64;
            let mx = anchors.iter().map(|a| a.0).sum::<f64>() / k;
            let my = anchors.iter().map(|a| a.1).sum::<f64>() / k;
            let sxx: f64 = anchors.iter().map(|a| (a.0 - mx).powi(2)).sum();
            let sxy: f64 = anchors.iter().map(|a| (a.0 - mx) * (a.1 - my)).sum();
            let fitted = if anchors.len() >= 2 && sxx > 1e-6 {
                Some(sxy / sxx)
            } else {
                None
            };
            let slope = match fitted {
                // Keeps a fit from a couple of close anchors sane.
                Some(b) if b > 0.0 && slope0 > 0.0 => b.clamp(slope0 / 3.0, slope0 * 3.0),
                Some(b) if b > 0.0 => b,
                // No fit, or the old ratings disagree with the ranking.
                _ => slope0,
            };
            (slope, mx, my)
        }
    };
    strengths
        .iter()
        .map(|&z| {
            let r = value + slope * (z - at);
            (r.clamp(0.0, 10.0) * 10.0).round() / 10.0
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(a: usize, b: usize) -> Vote {
        Vote {
            a,
            b,
            winner: Some(a),
        }
    }

    #[test]
    fn targets_grow_like_n_log_n() {
        assert_eq!(target(0), 0);
        assert_eq!(target(1), 0);
        assert_eq!(target(2), 1);
        assert_eq!(target(3), 3);
        assert_eq!(target(4), 4);
        assert_eq!(target(12), 22);
        assert_eq!(target(50), 142);
    }

    #[test]
    fn nobody_played_means_all_equal() {
        let s = strengths(4, &[]);
        assert!(s.iter().all(|x| x.abs() < 1e-9));
    }

    #[test]
    fn winners_rank_above_losers() {
        // 0 > 1 > 2 > 3, a chain.
        let votes = [win(0, 1), win(1, 2), win(2, 3), win(0, 2), win(1, 3)];
        let r = ranking(4, &votes);
        let order: Vec<usize> = r.iter().map(|s| s.index).collect();
        assert_eq!(order, vec![0, 1, 2, 3]);
        assert_eq!(r[0].wins, 2);
        assert_eq!(r[3].losses, 2);
    }

    #[test]
    fn skips_change_nothing() {
        let skip = Vote {
            a: 0,
            b: 1,
            winner: None,
        };
        assert_eq!(strengths(3, &[skip]), strengths(3, &[]));
    }

    #[test]
    fn one_pick_does_not_send_a_song_to_the_extremes() {
        let s = strengths(3, &[win(0, 1)]);
        assert!(s[0] > 0.0 && s[0] < 1.0, "{s:?}");
        assert!(s[1] < 0.0 && s[1] > -1.0, "{s:?}");
        assert!(s[2].abs() < 1e-6);
    }

    #[test]
    fn pairs_are_repeatable_and_never_repeat() {
        let n = 6;
        let mut votes = Vec::new();
        let mut seen = std::collections::HashSet::new();
        while let Some((a, b)) = next_pair(n, &votes, 7 + votes.len() as u64) {
            assert_ne!(a, b);
            assert_eq!(next_pair(n, &votes, 7 + votes.len() as u64), Some((a, b)));
            assert!(seen.insert((a.min(b), a.max(b))), "pair shown twice");
            votes.push(win(a.min(b), a.max(b)));
        }
        assert_eq!(seen.len(), 15, "every pair, then nothing");
    }

    #[test]
    fn first_round_spreads_everyone_out() {
        // After n/2 picks, every item has played once (like a Swiss round).
        let n = 8;
        let mut votes = Vec::new();
        for k in 0..4 {
            let (a, b) = next_pair(n, &votes, k).unwrap();
            votes.push(win(a, b));
        }
        let mut played = [0; 8];
        for v in &votes {
            played[v.a] += 1;
            played[v.b] += 1;
        }
        assert!(played.iter().all(|&p| p == 1), "{played:?}");
    }

    /// Picks with a hidden true order settle close to it within the target.
    #[test]
    fn a_consistent_picker_gets_their_order_back() {
        let n = 16;
        let mut votes = Vec::new();
        for k in 0..target(n) {
            let (a, b) = next_pair(n, &votes, k as u64).unwrap();
            // The lower index is the better song.
            let w = a.min(b);
            votes.push(Vote {
                a,
                b,
                winner: Some(w),
            });
        }
        let order: Vec<usize> = ranking(n, &votes).iter().map(|s| s.index).collect();
        // Every item ends within a few places of where it belongs.
        for (place, &i) in order.iter().enumerate() {
            assert!(
                (place as i64 - i as i64).abs() <= 3,
                "item {i} ended at {place}: {order:?}"
            );
        }
        assert_eq!(order[0], 0, "{order:?}");
    }

    #[test]
    fn suggestions_spread_nine_to_four_without_anchors() {
        let s = [2.0, 0.0, -2.0];
        assert_eq!(suggest(&s, &[]), vec![9.0, 6.5, 4.0]);
    }

    #[test]
    fn one_anchor_keeps_its_rating() {
        let s = [2.0, 0.0, -2.0];
        let r = suggest(&s, &[(1, 7.0)]);
        assert_eq!(r, vec![9.5, 7.0, 4.5]);
    }

    #[test]
    fn two_anchors_set_the_line() {
        let s = [2.0, 1.0, 0.0, -1.0, -2.0];
        let r = suggest(&s, &[(0, 8.0), (4, 6.0)]);
        assert_eq!(r, vec![8.0, 7.5, 7.0, 6.5, 6.0]);
    }

    #[test]
    fn anchors_that_disagree_fall_back_to_the_default_slope() {
        let s = [2.0, 0.0, -2.0];
        // The old ratings say the opposite of the battle.
        let r = suggest(&s, &[(0, 3.0), (2, 9.0)]);
        assert!(r[0] >= r[1] && r[1] >= r[2], "{r:?}");
        assert_eq!(r[1], 6.0);
    }

    #[test]
    fn suggestions_stay_in_range() {
        let s = [10.0, 0.0, -10.0];
        let r = suggest(&s, &[(1, 9.8)]);
        assert!(r.iter().all(|x| (0.0..=10.0).contains(x)), "{r:?}");
        assert_eq!(r[0], 10.0);
    }

    #[test]
    fn equal_strengths_get_one_suggestion() {
        assert_eq!(suggest(&[0.0, 0.0], &[]), vec![6.5, 6.5]);
        assert_eq!(suggest(&[0.0, 0.0], &[(0, 6.0)]), vec![6.0, 6.0]);
    }
}
