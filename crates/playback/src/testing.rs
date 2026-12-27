//! Helpers shared by this crate's tests and integration tests.

use std::path::Path;

/// Writes a 16-bit stereo 44.1 kHz WAV file holding a 997 Hz tone.
pub fn write_wav(path: &Path, secs: f64, amplitude: f64) {
    let rate = 44_100u32;
    let frames = (secs * rate as f64) as u32;
    let data_len = frames * 4;
    let mut b = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&2u16.to_le_bytes()); // stereo
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * 4).to_le_bytes());
    b.extend_from_slice(&4u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..frames {
        let s = amplitude * (2.0 * std::f64::consts::PI * 997.0 * i as f64 / rate as f64).sin();
        let v = (s * i16::MAX as f64) as i16;
        b.extend_from_slice(&v.to_le_bytes());
        b.extend_from_slice(&v.to_le_bytes());
    }
    std::fs::write(path, b).unwrap();
}

/// Runs one command as the commands socket does.
pub async fn socket_command(
    p: &crate::Playback,
    path: &str,
    body: serde_json::Value,
) -> (axum::http::StatusCode, serde_json::Value) {
    crate::routes::command(p, path, body).await
}
