//! Discord Rich Presence over Discord's local IPC transport (named pipe on Windows,
//! Unix domain socket elsewhere). Zero external crates: the wire format is a tiny
//! little-endian frame header (op, length) + UTF-8 JSON payload.
//!
//! Honest behavior: if Discord is not running, or no Discord application Client ID is
//! configured, updates fail cleanly with a readable status and never affect playback.

use std::io::{self, Read, Write};

pub const OP_HANDSHAKE: u32 = 0;
pub const OP_FRAME: u32 = 1;
pub const OP_CLOSE: u32 = 2;

/// Activity type 2 = "Listening to ..." in Discord's activity model.
pub const ACTIVITY_LISTENING: u8 = 2;

const MAX_FRAME_BYTES: usize = 1024 * 1024;

trait ReadWrite: Read + Write + Send {}
impl<T: Read + Write + Send> ReadWrite for T {}

#[derive(Clone, Debug, Default)]
pub struct Activity {
    pub kind: u8,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
    pub buttons: Vec<(String, String)>,
}

fn clip_chars(s: &str, max: usize) -> String {
    let cleaned: String = s.chars().map(|c| if c == '\n' || c == '\r' || c == '\t' { ' ' } else { c }).collect();
    let trimmed = cleaned.trim();
    if trimmed.chars().count() <= max { trimmed.to_string() } else { trimmed.chars().take(max).collect() }
}

impl Activity {
    pub fn to_json(&self) -> String {
        let mut title = if self.title.trim().is_empty() { "Unknown title".to_string() } else { clip_chars(&self.title, 128) };
        if title.chars().count() < 2 { title.push(' '); }
        let artist = clip_chars(&self.artist, 96);
        let album = clip_chars(&self.album, 96);
        let mut state = if artist.is_empty() {
            if album.is_empty() { "Relax".to_string() } else { clip_chars(&album, 128) }
        } else if album.is_empty() || album.eq_ignore_ascii_case(&artist) {
            clip_chars(&artist, 128)
        } else {
            clip_chars(&format!("{artist} — {album}"), 128)
        };
        if state.chars().count() < 2 { state.push(' '); }
        let mut parts: Vec<String> = Vec::new();
        parts.push(crate::json::kn("type", self.kind as i64));
        parts.push(crate::json::kv("details", &title));
        parts.push(crate::json::kv("state", &state));
        parts.push(crate::json::kb("instance", false));
        if let Some(start) = self.start_ms {
            if start > 0 {
                match self.end_ms {
                    Some(end) if end > start => parts.push(format!("\"timestamps\":{{{},{}}}", crate::json::kn("start", start), crate::json::kn("end", end))),
                    _ => parts.push(format!("\"timestamps\":{{{}}}", crate::json::kn("start", start))),
                }
            }
        }
        let buttons: Vec<String> = self.buttons.iter()
            .filter(|(label, url)| !label.trim().is_empty() && (url.starts_with("https://") || url.starts_with("http://")) && url.len() <= 512)
            .take(2)
            .map(|(label, url)| format!("{{{},{}}}", crate::json::kv("label", &clip_chars(label, 32)), crate::json::kv("url", url)))
            .collect();
        if !buttons.is_empty() {
            parts.push(format!("\"buttons\":[{}]", buttons.join(",")));
        }
        format!("{{{}}}", parts.join(","))
    }
}

pub struct DiscordRpc {
    conn: Option<(Box<dyn ReadWrite>, String)>, // (stream, client_id)
    last_sent: String,
    last_error: String,
    nonce: u64,
}

impl DiscordRpc {
    pub fn new() -> Self {
        DiscordRpc { conn: None, last_sent: String::new(), last_error: String::new(), nonce: 0 }
    }

    pub fn connected(&self) -> bool { self.conn.is_some() }

    pub fn last_error(&self) -> &str { &self.last_error }

    fn disconnect(&mut self) {
        self.conn = None;
        self.last_sent.clear();
    }

    /// Connect to the first available Discord IPC endpoint and perform the handshake.
    fn connect(&mut self, client_id: &str) -> Result<(), String> {
        let mut last_err = String::new();
        for path in ipc_paths() {
            let mut stream = match open_stream(&path) {
                Ok(s) => s,
                Err(_) => continue,
            };
            let payload = format!("{{\"v\":1,{}}}", crate::json::kv("client_id", client_id));
            if let Err(e) = write_frame(&mut *stream, OP_HANDSHAKE, &payload) {
                last_err = format!("could not write Discord handshake: {e}");
                continue;
            }
            match read_frame(&mut *stream) {
                Ok((op, resp)) => {
                    if op == OP_CLOSE || resp.contains("\"evt\":\"ERROR\"") || resp.contains("\"evt\": \"ERROR\"") || resp.contains("\"code\":") {
                        let msg = crate::json::json_str(&resp, "message").unwrap_or_else(|| "Discord rejected the handshake".into());
                        last_err = format!("Discord handshake failed: {msg}");
                        continue;
                    }
                    self.conn = Some((stream, client_id.to_string()));
                    self.last_sent.clear();
                    self.last_error.clear();
                    return Ok(());
                }
                Err(e) => {
                    last_err = format!("Discord did not answer the handshake: {e}");
                    continue;
                }
            }
        }
        self.last_error = if last_err.is_empty() {
            "Discord desktop app is not running (no discord-ipc endpoint found)".to_string()
        } else {
            last_err
        };
        Err(self.last_error.clone())
    }

    fn send_set_activity(&mut self, activity_json: &str) -> Result<(), String> {
        self.nonce += 1;
        let payload = format!(
            "{{{},\"args\":{{\"pid\":{},\"activity\":{}}},\"nonce\":\"relax-{}\"}}",
            crate::json::kv("cmd", "SET_ACTIVITY"),
            std::process::id(),
            activity_json,
            self.nonce,
        );
        let write_res = match self.conn.as_mut() {
            Some((stream, _)) => write_frame(&mut **stream, OP_FRAME, &payload),
            None => return Err("not connected to Discord".to_string()),
        };
        if let Err(e) = write_res {
            self.disconnect();
            let msg = format!("Discord IPC write failed: {e}");
            self.last_error = msg.clone();
            return Err(msg);
        }
        let read_res = match self.conn.as_mut() {
            Some((stream, _)) => read_frame(&mut **stream),
            None => return Err("not connected to Discord".to_string()),
        };
        match read_res {
            Ok((op, resp)) => {
                if op == OP_CLOSE || resp.contains("\"evt\":\"ERROR\"") || resp.contains("\"evt\": \"ERROR\"") {
                    let msg = crate::json::json_str(&resp, "message").unwrap_or_else(|| "Discord rejected the activity".into());
                    self.disconnect();
                    return Err(format!("Discord rejected the activity: {msg}"));
                }
                Ok(())
            }
            Err(e) => {
                self.disconnect();
                Err(format!("Discord IPC read failed: {e}"))
            }
        }
    }

    /// Run an IPC operation on a worker thread with a bounded wait. Discord can hang on a stale
    /// pipe; moving the connection state into the worker means a stalled read can never wedge the
    /// HTTP server (the state is simply dropped on timeout and reconnects on the next update).
    fn run_bounded<F>(&mut self, f: F) -> Result<(), String>
    where
        F: FnOnce(&mut DiscordRpc) -> Result<(), String> + Send + 'static,
    {
        let mut owned = std::mem::replace(self, DiscordRpc::new());
        let (tx, rx) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new().name("discord-ipc".into()).spawn(move || {
            let res = f(&mut owned);
            let _ = tx.send((owned, res));
        });
        if spawned.is_err() {
            self.last_error = "Could not start the Discord IPC worker".to_string();
            return Err(self.last_error.clone());
        }
        match rx.recv_timeout(std::time::Duration::from_secs(4)) {
            Ok((owned, res)) => { *self = owned; res }
            Err(_) => {
                self.last_error = "Discord did not respond in time (is the Discord desktop app running?)".to_string();
                Err(self.last_error.clone())
            }
        }
    }

    /// Publish (or update) the current listening activity. Reuses the connection; reconnects
    /// lazily when Discord was restarted. Bounded: never blocks the caller for more than ~4s.
    pub fn set_activity(&mut self, client_id: &str, activity: Option<&Activity>) -> Result<(), String> {
        let client_id = client_id.trim().to_string();
        if client_id.is_empty() {
            self.disconnect();
            self.last_error = "Discord Client ID is not set".to_string();
            return Err(self.last_error.clone());
        }
        let act = activity.cloned();
        self.run_bounded(move |me| me.set_activity_blocking(&client_id, act.as_ref()))
    }

    fn set_activity_blocking(&mut self, client_id: &str, activity: Option<&Activity>) -> Result<(), String> {
        if let Some(activity) = activity {
            let act_json = activity.to_json();
            let stale_client = matches!(&self.conn, Some((_, cid)) if cid != client_id);
            if stale_client { self.disconnect(); }
            if self.conn.is_none() { self.connect(client_id)?; }
            if self.last_sent == act_json { return Ok(()); }
            let res = self.send_set_activity(&act_json);
            match &res {
                Ok(()) => { self.last_sent = act_json; self.last_error.clear(); }
                Err(e) => self.last_error = e.clone(),
            }
            res
        } else {
            // Clear on the existing connection if there is one. No connection means nothing to clear.
            if self.conn.is_some() {
                let res = self.send_set_activity("null");
                if let Err(e) = &res { self.last_error = e.clone(); }
                res
            } else {
                self.last_sent.clear();
                Ok(())
            }
        }
    }

    /// Clear any published activity (used when the user turns Rich Presence off).
    pub fn clear(&mut self) {
        if self.conn.is_some() {
            let _ = self.run_bounded(|me| me.clear_blocking());
        }
        self.disconnect();
        self.last_error.clear();
    }

    fn clear_blocking(&mut self) -> Result<(), String> {
        if self.conn.is_some() {
            let res = self.send_set_activity("null");
            self.disconnect();
            return res;
        }
        self.last_sent.clear();
        Ok(())
    }

    pub fn status_json(&self, enabled: bool, client_id_set: bool) -> String {
        let detail = if !enabled {
            "Discord Rich Presence is off"
        } else if !client_id_set {
            "Add a Discord application Client ID to turn on Rich Presence"
        } else if self.conn.is_some() {
            "Connected to Discord"
        } else if !self.last_error.is_empty() {
            self.last_error.as_str()
        } else {
            "Waiting for the next playback update"
        };
        format!(
            "{{{},{},{},{}}}",
            crate::json::kb("enabled", enabled),
            crate::json::kb("client_id_set", client_id_set),
            crate::json::kb("connected", self.conn.is_some()),
            crate::json::kv("detail", detail),
        )
    }
}

/// Candidate IPC endpoints: discord-ipc-0 .. discord-ipc-9.
pub fn ipc_paths() -> Vec<String> {
    let mut out = Vec::new();
    #[cfg(windows)]
    {
        for i in 0..10 { out.push(format!(r"\\.\pipe\discord-ipc-{i}")); }
    }
    #[cfg(unix)]
    {
        let mut dirs: Vec<String> = Vec::new();
        if let Ok(x) = std::env::var("XDG_RUNTIME_DIR") { if !x.trim().is_empty() { dirs.push(x.clone()); } }
        for k in ["TMPDIR", "TMP", "TEMP"] {
            if let Ok(v) = std::env::var(k) { if !v.trim().is_empty() && !dirs.contains(&v) { dirs.push(v); } }
        }
        if !dirs.iter().any(|d| d == "/tmp") { dirs.push("/tmp".into()); }
        let base = dirs.clone();
        for d in base {
            for i in 0..10 { out.push(format!("{}/discord-ipc-{i}", d.trim_end_matches('/'))); }
            for sub in ["app/com.discordapp.Discord", "snap.discord", ".flatpak/com.discordapp.Discord/xdg-run"] {
                for i in 0..10 { out.push(format!("{}/{}/discord-ipc-{i}", d.trim_end_matches('/'), sub)); }
            }
        }
    }
    out
}

fn open_stream(path: &str) -> io::Result<Box<dyn ReadWrite>> {
    #[cfg(windows)]
    {
        let f = std::fs::OpenOptions::new().read(true).write(true).open(path)?;
        Ok(Box::new(f))
    }
    #[cfg(unix)]
    {
        use std::os::unix::net::UnixStream;
        let s = UnixStream::connect(path)?;
        let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(3)));
        let _ = s.set_write_timeout(Some(std::time::Duration::from_secs(3)));
        Ok(Box::new(s))
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = path;
        Err(io::Error::new(io::ErrorKind::Unsupported, "Discord IPC is unsupported on this platform"))
    }
}

pub fn write_frame(w: &mut dyn Write, op: u32, payload: &str) -> io::Result<()> {
    let mut buf = Vec::with_capacity(8 + payload.len());
    buf.extend_from_slice(&op.to_le_bytes());
    buf.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    buf.extend_from_slice(payload.as_bytes());
    w.write_all(&buf)?;
    w.flush()
}

pub fn read_frame(r: &mut dyn Read) -> io::Result<(u32, String)> {
    let mut h = [0u8; 8];
    r.read_exact(&mut h)?;
    let op = u32::from_le_bytes([h[0], h[1], h[2], h[3]]);
    let len = u32::from_le_bytes([h[4], h[5], h[6], h[7]]) as usize;
    if len > MAX_FRAME_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Discord frame too large"));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)?;
    Ok((op, String::from_utf8_lossy(&body).into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn frame_roundtrip() {
        let mut buf: Vec<u8> = Vec::new();
        write_frame(&mut buf, OP_FRAME, r#"{"cmd":"SET_ACTIVITY"}"#).unwrap();
        let mut cur = Cursor::new(buf);
        let (op, payload) = read_frame(&mut cur).unwrap();
        assert_eq!(op, OP_FRAME);
        assert_eq!(payload, r#"{"cmd":"SET_ACTIVITY"}"#);
    }

    #[test]
    fn activity_json_shape() {
        let a = Activity {
            kind: ACTIVITY_LISTENING,
            title: "Song \"Quoted\"\nline".into(),
            artist: "Artist".into(),
            album: "Album".into(),
            start_ms: Some(1_700_000_000_000),
            end_ms: Some(1_700_000_200_000),
            buttons: vec![
                ("Open song".into(), "https://music.youtube.com/watch?v=abc".into()),
                ("Bad".into(), "javascript:alert(1)".into()),
            ],
        };
        let j = a.to_json();
        assert!(j.contains("\"type\":2"));
        assert!(j.contains("\"details\":\"Song \\\"Quoted\\\" line\""));
        assert!(j.contains("\"state\":\"Artist — Album\""));
        assert!(j.contains("\"timestamps\":{\"start\":1700000000000,\"end\":1700000200000}"));
        assert!(j.contains("\"buttons\":[{\"label\":\"Open song\",\"url\":\"https://music.youtube.com/watch?v=abc\"}]"));
        assert!(!j.contains("javascript"));
    }

    #[test]
    fn activity_without_duration_has_no_end() {
        let a = Activity { kind: ACTIVITY_LISTENING, title: "T".into(), artist: "A".into(), start_ms: Some(1000), ..Default::default() };
        let j = a.to_json();
        assert!(j.contains("\"timestamps\":{\"start\":1000}"));
        assert!(!j.contains("\"end\""));
    }

    #[test]
    fn short_title_is_padded_for_discord() {
        let a = Activity { kind: ACTIVITY_LISTENING, title: "X".into(), artist: "Y".into(), ..Default::default() };
        let j = a.to_json();
        assert!(j.contains("\"details\":\"X \""), "details must be at least 2 chars: {j}");
        assert!(j.contains("\"state\":\"Y \""), "state must be at least 2 chars: {j}");
    }

    #[test]
    fn ipc_paths_present() {
        assert!(ipc_paths().len() >= 10);
    }
}
