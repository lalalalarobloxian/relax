//! Real HTTPS via system `curl`. Zero-crate Rust std has NO TLS; we shell out to curl (present on Win/mac/Linux).
//! HONEST: real network calls; NOT verified offline; caller still needs provider keys + provider app + provider TOS.
//! No scraping. No fake responses. Errors returned, never swallowed.

use std::process::Command;

fn curl_bin() -> &'static str { if cfg!(target_os = "windows") { "curl.exe" } else { "curl" } }

pub fn curl_get(url: &str, headers: &[(String, String)]) -> Result<String, String> {
    curl_get_with_timeout(url, headers, 15)
}

pub fn curl_get_with_timeout(url: &str, headers: &[(String, String)], secs: u64) -> Result<String, String> {
    let secs_s = secs.to_string();
    let mut c = Command::new(curl_bin());
    c.arg("-sS").arg("--max-time").arg(&secs_s).arg("-X").arg("GET").arg(url);
    for (k, v) in headers { c.arg("-H").arg(format!("{k}: {v}")); }
    run(c)
}

/// Follow redirects (needed to resolve .pls/.m3u radio playlists). Text only; do NOT call on a raw audio stream.
pub fn curl_get_follow(url: &str) -> Result<String, String> {
    let mut c = Command::new(curl_bin());
    c.arg("-sSL").arg("--max-time").arg("12").arg(url);
    run(c)
}

/// Follow a URL with HEAD requests and return the final effective URL (after
/// redirects), verifying the server answered with a success status. Used to learn
/// the real file extension of creator-enabled original downloads.
pub fn curl_head_effective(url: &str, headers: &[(String, String)]) -> Result<String, String> {
    let mut c = Command::new(curl_bin());
    let sink = if cfg!(target_os = "windows") { "NUL" } else { "/dev/null" };
    c.arg("-sSIL").arg("--max-time").arg("20").arg("-o").arg(sink)
        .arg("-w").arg("\n%{http_code}\t%{url_effective}").arg(url);
    for (k, v) in headers { c.arg("-H").arg(format!("{k}: {v}")); }
    let out = run(c)?;
    let last = out.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("");
    let (code, effective) = last.split_once('\t').ok_or_else(|| format!("unexpected HEAD response: {}", last.chars().take(120).collect::<String>()))?;
    let code: u16 = code.trim().parse().unwrap_or(0);
    let effective = effective.trim();
    if (200..400).contains(&code) && !effective.is_empty() {
        Ok(effective.to_string())
    } else {
        Err(format!("download URL answered HTTP {code}"))
    }
}

/// Probe a URL with a 1-byte range request; returns the final HTTP status (200/206 = servable).
/// Used to skip Archive files whose node refuses playback (401/403) and try the next candidate.
pub fn curl_probe_range(url: &str) -> Result<u16, String> {
    let mut c = Command::new(curl_bin());
    c.arg("-sSL").arg("--max-time").arg("6").arg("-r").arg("0-0").arg("-w").arg("\n%{http_code}").arg(url);
    let out = run(c)?;
    out.split_whitespace().last().and_then(|t| t.parse::<u16>().ok()).ok_or_else(|| format!("no HTTP status in probe response: {}", out.chars().take(120).collect::<String>()))
}

/// Send a mail file via SMTP(S) using curl (owner config: RELAX_SMTP_URL/USER/PASS).
pub fn curl_send_smtp(url: &str, user: &str, pass: &str, from: &str, to: &str, file: &str) -> Result<String, String> {
    let mut c = Command::new(curl_bin());
    c.arg("--ssl-reqd").arg("--url").arg(url).arg("--user").arg(format!("{user}:{pass}"))
        .arg("--mail-from").arg(from).arg("--mail-rcpt").arg(to)
        .arg("--upload-file").arg(file).arg("--max-time").arg("30");
    run(c)
}

/// Download straight to a file on disk (curl streams it; no whole-file RAM use in this process).
pub fn curl_download_follow(url: &str, dest: &str) -> Result<(), String> {
    let mut c = Command::new(curl_bin());
    c.arg("-sfL").arg("--max-time").arg("600").arg("-o").arg(dest).arg(url);
    match c.output() {
        Ok(o) => {
            if o.status.success() { Ok(()) } else { let _ = std::fs::remove_file(dest); Err(format!("curl failed: {}", String::from_utf8_lossy(&o.stderr))) }
        }
        Err(e) => { let _ = std::fs::remove_file(dest); Err(format!("could not run curl (is curl installed?): {e}")) }
    }
}

fn curl_content_length(url: &str) -> Option<u64> {
    let mut c = Command::new(curl_bin());
    c.arg("-sIL").arg("--max-time").arg("20").arg(url);
    let out = run(c).ok()?;
    let mut len: Option<u64> = None;
    for line in out.lines() {
        let l = line.to_lowercase();
        if let Some(v) = l.strip_prefix("content-length:") { len = v.trim().parse().ok(); }
    }
    len
}

/// Download with parallel Range chunks when the server supports it (>= 8 MiB); single-stream otherwise.
/// Constant memory: chunks land on disk and are merged by streaming copy.
pub fn curl_download_parallel(url: &str, dest: &str, threads: usize) -> Result<(), String> {
    if threads > 1 {
        if let Some(sz) = curl_content_length(url) {
            if sz >= 8_000_000 {
                match download_chunks(url, dest, sz, threads) {
                    Ok(()) => return Ok(()),
                    Err(_) => { /* fall through to single-stream */ }
                }
            }
        }
    }
    curl_download_follow(url, dest)
}

fn download_chunks(url: &str, dest: &str, size: u64, threads: usize) -> Result<(), String> {
    let dir = format!("{dest}.parts");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let chunk = (size + threads as u64 - 1) / threads as u64;
    let mut ranges: Vec<(u64, u64, String)> = Vec::new();
    let mut start = 0u64;
    let mut idx = 0usize;
    while start < size {
        let end = std::cmp::min(start + chunk - 1, size - 1);
        ranges.push((start, end, format!("{dir}/part{idx}")));
        start = end + 1;
        idx += 1;
    }
    let mut handles = Vec::new();
    for (s, e, part) in &ranges {
        let want = e - s + 1;
        if let Ok(m) = std::fs::metadata(part) { if m.len() == want { continue; } }
        let url = url.to_string();
        let part = part.clone();
        let (s, e) = (*s, *e);
        handles.push(std::thread::spawn(move || {
            let mut c = Command::new(curl_bin());
            c.arg("-sfL").arg("--max-time").arg("600").arg("-r").arg(format!("{s}-{e}")).arg("-o").arg(&part).arg(&url);
            match c.output() {
                Ok(o) if o.status.success() => std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0) == want,
                _ => false,
            }
        }));
    }
    let mut ok = true;
    for h in handles { if !matches!(h.join(), Ok(true)) { ok = false; } }
    if !ok {
        let _ = std::fs::remove_dir_all(&dir);
        return Err("chunk download failed".into());
    }
    {
        use std::io::{Read as _, Write as _};
        let mut out = std::fs::File::create(dest).map_err(|e| e.to_string())?;
        let mut buf = [0u8; 65536];
        for (_, _, part) in &ranges {
            let mut f = std::fs::File::open(part).map_err(|e| e.to_string())?;
            loop {
                let n = f.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 { break; }
                out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            }
        }
    }
    let final_len = std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
    let _ = std::fs::remove_dir_all(&dir);
    if final_len != size { let _ = std::fs::remove_file(dest); return Err(format!("size mismatch: got {final_len}, expected {size}")); }
    Ok(())
}

pub fn curl_post(url: &str, headers: &[(String, String)], body: &str, content_type: &str) -> Result<String, String> {
    curl_post_with_timeout(url, headers, body, content_type, 15)
}

pub fn curl_post_with_timeout(url: &str, headers: &[(String, String)], body: &str, content_type: &str, secs: u64) -> Result<String, String> {
    let secs_s = secs.to_string();
    let mut c = Command::new(curl_bin());
    c.arg("-sS").arg("--max-time").arg(&secs_s).arg("-X").arg("POST").arg(url);
    for (k, v) in headers { c.arg("-H").arg(format!("{k}: {v}")); }
    c.arg("-H").arg(format!("Content-Type: {content_type}")).arg("--data").arg(body);
    run(c)
}

fn run(mut c: Command) -> Result<String, String> {
    match c.output() {
        Ok(o) => {
            // Move the captured bytes into the String when they are valid UTF-8
            // (the common case) instead of copying through a lossy Cow first.
            let out = String::from_utf8(o.stdout).unwrap_or_else(|e| String::from_utf8_lossy(&e.into_bytes()).into_owned());
            if o.status.success() {
                Ok(out)
            } else {
                let err = String::from_utf8_lossy(&o.stderr).into_owned();
                Err(format!("curl failed: {}", if err.is_empty() { out } else { err }))
            }
        }
        Err(e) => Err(format!("could not run curl (is curl installed?): {e}")),
    }
}

/// Standard base64 (for Spotify Basic auth). zero-dep.
pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { T[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[(n & 63) as usize] as char } else { '=' });
    }
    out
}

pub fn url_encode(s: &str) -> String {
    let mut o = String::new();
    for &b in s.as_bytes() { match b { b'A'..=b'Z'|b'a'..=b'z'|b'0'..=b'9'|b'-'|b'_'|b'.'|b'~' => o.push(b as char), _ => o.push_str(&format!("%{b:02X}")) } }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn base64_known() { assert_eq!(base64(b"hello"), "aGVsbG8="); assert_eq!(base64(b"hello world"), "aGVsbG8gd29ybGQ="); assert_eq!(base64(b""), ""); }
}
