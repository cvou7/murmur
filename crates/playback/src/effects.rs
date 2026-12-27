//! The equalizer and loudness choices as mpv audio filters.
//!
//! Every filter string is built here from numbers; nothing from a request is
//! ever put in one as text.

use murmur_core::sound::{Sound, DEFAULT_TARGET_LUFS, EQ_BANDS};

/// Bands closer to zero than this do nothing worth a filter.
const FLAT_DB: f64 = 0.05;

/// Catches only the peaks a boost pushes past full volume. Anything under the
/// limit passes unchanged. `latency=1` keeps gapless joins whole.
const LIMITER: &str = "alimiter=limit=0.97:level=false:latency=1";

/// One filter per band that does something. Nothing else is turned down for a
/// boost: the limiter at the end of the chain sees to the peaks.
fn eq_filters(gains: &[f64; 10]) -> Vec<String> {
    EQ_BANDS
        .iter()
        .zip(gains)
        .filter(|(_, g)| g.abs() >= FLAT_DB)
        .map(|(f, g)| format!("equalizer=f={f}:t=o:w=1:g={g:.1}"))
        .collect()
}

/// How much louder (+) or quieter than usual the target is, in dB.
pub fn target_offset(sound: &Sound) -> f64 {
    sound.target_lufs - DEFAULT_TARGET_LUFS
}

/// The `af` value for one song, or an empty string for no filters.
/// `normalize` is whether loudness is evened out; streams have no tags, so
/// theirs is mpv's loudness filter.
pub fn chain(sound: &Sound, normalize: bool, stream: bool) -> String {
    let mut filters = Vec::new();
    if normalize && stream {
        filters.push(format!(
            "loudnorm=I={}:TP=-1.5:LRA=11",
            sound.target_lufs.round()
        ));
    }
    let mut boosted = false;
    if let Some(gains) = &sound.eq {
        filters.extend(eq_filters(gains));
        boosted = gains.iter().any(|g| *g >= FLAT_DB);
    }
    // A louder target can push a quiet file's peaks over the top.
    if boosted || (normalize && !stream && target_offset(sound) > 0.0) {
        filters.push(LIMITER.into());
    }
    if filters.is_empty() {
        String::new()
    } else {
        format!("lavfi=[{}]", filters.join(","))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_on_is_what_it_always_was() {
        let s = Sound::default();
        assert_eq!(chain(&s, false, false), "");
        assert_eq!(chain(&s, false, true), "");
        assert_eq!(chain(&s, true, false), "");
        assert_eq!(
            chain(&s, true, true),
            "lavfi=[loudnorm=I=-18:TP=-1.5:LRA=11]"
        );
        // A flat equalizer adds nothing either.
        let flat = Sound {
            eq: Some([0.0; 10]),
            ..Sound::default()
        };
        assert_eq!(chain(&flat, false, false), "");
    }

    #[test]
    fn a_band_changes_only_itself_and_only_a_boost_is_limited() {
        let with = |band: usize, gain: f64| {
            let mut gains = [0.0; 10];
            gains[band] = gain;
            let s = Sound {
                eq: Some(gains),
                ..Sound::default()
            };
            chain(&s, false, false)
        };
        assert_eq!(with(4, -6.0), "lavfi=[equalizer=f=500:t=o:w=1:g=-6.0]");
        assert_eq!(
            with(4, 6.0),
            format!("lavfi=[equalizer=f=500:t=o:w=1:g=6.0,{LIMITER}]")
        );
    }

    /// Runs the real filters over two tones: the one a boost isn't aimed at
    /// keeps its level, and even a full-scale boost stays under full volume.
    #[test]
    fn a_boost_leaves_the_rest_alone_and_never_clips() {
        if murmur_core::process::find_program("ffmpeg").is_none() {
            eprintln!("ffmpeg not installed; skipping");
            return;
        }
        let mut gains = [0.0; 10];
        gains[2] = 12.0; // 125 Hz
        let boosted = Sound {
            eq: Some(gains),
            ..Sound::default()
        };
        let chain = chain(&boosted, false, false);
        let graph = chain
            .strip_prefix("lavfi=[")
            .and_then(|c| c.strip_suffix(']'))
            .unwrap();
        // The amplitude of the 4 kHz tone and the highest sample, after `af`.
        let run = |low: f64, high: f64, af: &str| {
            let source =
                format!("aevalsrc={low}*sin(2*PI*125*t)+{high}*sin(2*PI*4000*t):s=48000:d=2");
            let out = std::process::Command::new("ffmpeg")
                .args(["-loglevel", "error", "-f", "lavfi", "-i", &source])
                .args(["-af", af, "-f", "f64le", "-"])
                .output()
                .unwrap();
            let samples: Vec<f64> = out
                .stdout
                .as_chunks::<8>()
                .0
                .iter()
                .map(|b| f64::from_le_bytes(*b))
                .collect();
            // The second second, once the filters have settled.
            let tail = &samples[48_000..];
            let (mut re, mut im, mut peak) = (0.0, 0.0, 0.0_f64);
            for (n, s) in tail.iter().enumerate() {
                let phase = std::f64::consts::TAU * 4000.0 * n as f64 / 48_000.0;
                re += s * phase.cos();
                im += s * phase.sin();
                peak = peak.max(s.abs());
            }
            (2.0 * re.hypot(im) / tail.len() as f64, peak)
        };
        // With room to spare: nothing but the boosted band moves.
        let (other, peak) = run(0.15, 0.2, graph);
        assert!((other - 0.2).abs() < 0.004, "{other}");
        assert!(peak > 0.6 && peak < 0.97, "{peak}");
        // Already near full volume: the limiter holds it.
        let (_, peak) = run(0.7, 0.2, graph);
        assert!(peak <= 0.98, "{peak}");
    }

    #[test]
    fn the_target_moves_streams_and_guards_loud_files() {
        let s = Sound {
            target_lufs: -12.0,
            ..Sound::default()
        };
        assert!(chain(&s, true, true).contains("loudnorm=I=-12:"));
        assert!(chain(&s, true, false).contains("alimiter"));
        assert_eq!(chain(&s, false, true), "");
    }
}
