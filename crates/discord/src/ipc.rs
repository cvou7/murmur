//! Talking to the Discord app on this PC over its local IPC channel: a named
//! pipe on Windows (`\\.\pipe\discord-ipc-0`) and a socket in the runtime
//! folder elsewhere. Everything stays on this machine; Discord's own app
//! sends the status on. Frames are a 4-byte opcode, a 4-byte length (both
//! little endian) and a JSON body.

use std::io::{self, Read, Write};
use std::path::PathBuf;

use serde_json::{json, Value};

const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
/// A reply is never this big; anything larger is not Discord talking.
const MAX_FRAME: usize = 64 * 1024;

pub trait Channel: Read + Write + Send {}
impl<T: Read + Write + Send> Channel for T {}

/// Where Discord might be listening, in the order to try. `dir` overrides the
/// places a socket is looked for (tests); it has no effect on Windows.
fn candidates(dir: Option<&PathBuf>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for n in 0..10 {
        #[cfg(windows)]
        {
            let _ = dir;
            out.push(PathBuf::from(format!(r"\\.\pipe\discord-ipc-{n}")));
        }
        #[cfg(not(windows))]
        {
            let mut dirs: Vec<PathBuf> = Vec::new();
            if let Some(d) = dir {
                dirs.push(d.clone());
            } else {
                for var in ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"] {
                    if let Ok(v) = std::env::var(var) {
                        dirs.push(PathBuf::from(v));
                    }
                }
                dirs.push(PathBuf::from("/tmp"));
                if let Ok(x) = std::env::var("XDG_RUNTIME_DIR") {
                    // Flatpak and snap installs keep it under their own folders.
                    dirs.push(PathBuf::from(&x).join("app/com.discordapp.Discord"));
                    dirs.push(PathBuf::from(&x).join("snap.discord"));
                }
            }
            for d in dirs {
                out.push(d.join(format!("discord-ipc-{n}")));
            }
        }
    }
    out
}

fn open(path: &PathBuf) -> io::Result<Box<dyn Channel>> {
    #[cfg(windows)]
    {
        let f = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)?;
        Ok(Box::new(f))
    }
    #[cfg(not(windows))]
    {
        let s = std::os::unix::net::UnixStream::connect(path)?;
        s.set_read_timeout(Some(std::time::Duration::from_secs(5)))?;
        s.set_write_timeout(Some(std::time::Duration::from_secs(5)))?;
        Ok(Box::new(s))
    }
}

pub fn write_frame(w: &mut dyn Write, op: u32, body: &Value) -> io::Result<()> {
    let bytes = body.to_string().into_bytes();
    let mut out = Vec::with_capacity(8 + bytes.len());
    out.extend_from_slice(&op.to_le_bytes());
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&bytes);
    w.write_all(&out)?;
    w.flush()
}

pub fn read_frame(r: &mut dyn Read) -> io::Result<(u32, Value)> {
    let mut head = [0u8; 8];
    r.read_exact(&mut head)?;
    let op = u32::from_le_bytes(head[0..4].try_into().unwrap());
    let len = u32::from_le_bytes(head[4..8].try_into().unwrap()) as usize;
    if len > MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "an oversized reply",
        ));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)?;
    let v = serde_json::from_slice(&body)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    Ok((op, v))
}

pub struct Connection {
    chan: Box<dyn Channel>,
    nonce: u64,
}

impl Connection {
    /// Connects to the first Discord that answers and says who we are.
    pub fn open(client_id: &str, dir: Option<&PathBuf>) -> Result<Connection, String> {
        let mut last = "Discord isn't running (or isn't installed).".to_string();
        for path in candidates(dir) {
            let Ok(mut chan) = open(&path) else { continue };
            match handshake(&mut *chan, client_id) {
                Ok(()) => return Ok(Connection { chan, nonce: 0 }),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    /// Shows the activity, or clears the status with `None`.
    pub fn set_activity(&mut self, activity: Option<&Value>) -> Result<(), String> {
        self.nonce += 1;
        let body = json!({
            "cmd": "SET_ACTIVITY",
            "args": { "pid": std::process::id(), "activity": activity },
            "nonce": self.nonce.to_string(),
        });
        write_frame(&mut *self.chan, FRAME, &body).map_err(|e| e.to_string())?;
        let (op, reply) = read_frame(&mut *self.chan).map_err(|e| e.to_string())?;
        if op == CLOSE {
            return Err(reply["message"]
                .as_str()
                .unwrap_or("Discord closed the connection")
                .to_string());
        }
        if reply["evt"] == "ERROR" {
            return Err(reply["data"]["message"]
                .as_str()
                .unwrap_or("Discord refused the status")
                .to_string());
        }
        Ok(())
    }
}

fn handshake(chan: &mut dyn Channel, client_id: &str) -> Result<(), String> {
    write_frame(chan, HANDSHAKE, &json!({ "v": 1, "client_id": client_id }))
        .map_err(|e| e.to_string())?;
    let (op, reply) = read_frame(chan).map_err(|e| e.to_string())?;
    if op == CLOSE {
        let why = reply["message"]
            .as_str()
            .unwrap_or("Discord closed the connection");
        return Err(format!("Discord said: {why}"));
    }
    if reply["evt"] == "READY" {
        Ok(())
    } else {
        Err("Discord didn't answer as expected".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        let mut buf = Vec::new();
        write_frame(&mut buf, FRAME, &json!({ "a": 1 })).unwrap();
        assert_eq!(&buf[0..4], &1u32.to_le_bytes());
        let (op, v) = read_frame(&mut buf.as_slice()).unwrap();
        assert_eq!((op, v["a"].as_i64()), (FRAME, Some(1)));
    }

    #[test]
    fn oversized_frames_are_refused() {
        let mut buf = Vec::new();
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&(MAX_FRAME as u32 + 1).to_le_bytes());
        assert!(read_frame(&mut buf.as_slice()).is_err());
    }
}
