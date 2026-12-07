//! Relax Downloader — a tiny, fast, parallel file downloader (Rust + system curl for HTTPS).
//!
//! Usage:
//!   relax-downloader <url> [-o output] [--threads N] [--force]
//!
//! - Files >= 8 MiB with Range support download in parallel chunks (resumable: completed
//!   chunks in `<output>.parts/` are reused on rerun).
//! - Everything else downloads in one resumable stream (`curl -C -`).
//! - Live progress percentage is printed while downloading.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

fn curl_bin() -> &'static str { if cfg!(target_os = "windows") { "curl.exe" } else { "curl" } }

fn run_output(mut c: Command) -> Result<String, String> {
    match c.output() {
        Ok(o) => {
            let out = String::from_utf8_lossy(&o.stdout).to_string();
            let err = String::from_utf8_lossy(&o.stderr).to_string();
            if o.status.success() { Ok(out) } else { Err(format!("curl failed: {}", if err.is_empty() { out } else { err })) }
        }
        Err(e) => Err(format!("could not run curl (is curl installed?): {e}")),
    }
}

fn probe(url: &str) -> (Option<u64>, bool) {
    // returns (content-length, accepts-ranges)
    let mut c = Command::new(curl_bin());
    c.arg("-sIL").arg("--max-time").arg("20").arg(url);
    let out = match run_output(c) { Ok(s) => s, Err(_) => return (None, false) };
    let mut len: Option<u64> = None;
    let mut ranges = false;
    for line in out.lines() {
        let l = line.to_lowercase();
        if let Some(v) = l.strip_prefix("content-length:") { len = v.trim().parse().ok(); }
        if l.starts_with("accept-ranges:") && l.contains("bytes") { ranges = true; }
    }
    (len, ranges)
}

fn chunk_download(url: &str, dest: &Path, size: u64, threads: usize) -> Result<(), String> {
    let dir = PathBuf::from(format!("{}.parts", dest.to_string_lossy()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let chunk = (size + threads as u64 - 1) / threads as u64;
    let mut ranges: Vec<(u64, u64, PathBuf)> = Vec::new();
    let mut start = 0u64;
    let mut idx = 0usize;
    while start < size {
        let end = std::cmp::min(start + chunk - 1, size - 1);
        ranges.push((start, end, dir.join(format!("part{idx}"))));
        start = end + 1;
        idx += 1;
    }
    println!("Downloading {} ({:.1} MiB) in {} parallel chunks…", dest.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "file".into()), size as f64 / 1048576.0, ranges.len());
    let t0 = Instant::now();
    let mut handles = Vec::new();
    for (s, e, part) in &ranges {
        let want = e - s + 1;
        if let Ok(m) = std::fs::metadata(part) { if m.len() == want { continue; } } // resume: reuse finished chunks
        let url = url.to_string();
        let part = part.clone();
        let (s, e) = (*s, *e);
        handles.push(std::thread::spawn(move || {
            let mut c = Command::new(curl_bin());
            c.arg("-sfL").arg("--max-time").arg("1800").arg("-r").arg(format!("{s}-{e}")).arg("-o").arg(&part).arg(&url);
            match c.output() {
                Ok(o) if o.status.success() => {
                    let got = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
                    got == want
                }
                _ => false,
            }
        }));
    }
    loop {
        let mut done_bytes: u64 = 0;
        for (_, _, part) in &ranges { done_bytes += std::fs::metadata(part).map(|m| m.len()).unwrap_or(0); }
        let pct = if size > 0 { done_bytes * 100 / size } else { 100 };
        print!("\r{:.1} MiB / {:.1} MiB ({}%)  ", done_bytes as f64 / 1048576.0, size as f64 / 1048576.0, pct);
        let _ = std::io::stdout().flush();
        if handles.iter().all(|h| h.is_finished()) { break; }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    let mut ok = true;
    for h in handles { if !matches!(h.join(), Ok(true)) { ok = false; } }
    if !ok {
        eprintln!("\nSome chunks failed — rerun to resume (finished chunks are kept).");
        return Err("chunk download failed".into());
    }
    // Merge parts in order (streaming, constant memory).
    {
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
    if final_len != size {
        return Err(format!("size mismatch after merge: got {final_len}, expected {size}"));
    }
    println!("\nDone in {:.1}s — {} bytes saved to {}", t0.elapsed().as_secs_f64(), final_len, dest.display());
    Ok(())
}

fn single_download(url: &str, dest: &Path, resume: bool) -> Result<(), String> {
    println!("Downloading {} …", dest.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "file".into()));
    let mut c = Command::new(curl_bin());
    c.arg("-L").arg("--progress-bar");
    if resume && dest.exists() { c.arg("-C").arg("-"); }
    c.arg("-o").arg(dest).arg(url);
    c.stdin(Stdio::null());
    match c.status() {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("curl exited with {s}")),
        Err(e) => Err(format!("could not run curl (is curl installed?): {e}")),
    }
}

fn usage() {
    println!("Relax Downloader v{} — fast parallel downloads (Rust + curl)\n\nUsage:\n  relax-downloader <url> [-o output] [--threads N] [--force]\n\nOptions:\n  -o, --output <file>   Output file (default: name from URL)\n  -t, --threads <N>     Parallel chunks for large files (default 4)\n  --force               Overwrite output (disable resume)\n  -h, --help            This help\n  -v, --version         Version", env!("CARGO_PKG_VERSION"));
}

fn default_name(url: &str) -> String {
    let base = url.split('?').next().unwrap_or(url);
    let name = base.rsplit('/').next().unwrap_or("download.bin");
    let clean: String = name.chars().filter(|c| !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')).collect();
    if clean.trim().is_empty() { "download.bin".to_string() } else { clean }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut url: Option<String> = None;
    let mut out: Option<PathBuf> = None;
    let mut threads: usize = 4;
    let mut force = false;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => { usage(); return; }
            "-v" | "--version" => { println!("relax-downloader {}", env!("CARGO_PKG_VERSION")); return; }
            "-o" | "--output" => { i += 1; out = args.get(i).map(PathBuf::from); }
            "-t" | "--threads" => { i += 1; if let Some(v) = args.get(i).and_then(|s| s.parse::<usize>().ok()) { threads = v.max(1).min(16); } }
            "--force" => force = true,
            other if other.starts_with('-') => { eprintln!("Unknown option: {other}\n"); usage(); std::process::exit(2); }
            other => { if url.is_none() { url = Some(other.to_string()); } }
        }
        i += 1;
    }
    let url = match url { Some(u) => u, None => { usage(); std::process::exit(2); } };
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        eprintln!("Please give an http(s) URL to download.");
        std::process::exit(2);
    }
    let dest = out.unwrap_or_else(|| PathBuf::from(default_name(&url)));
    if dest.exists() && !force {
        println!("Resuming / reusing existing file: {} (pass --force to overwrite)", dest.display());
    }
    let (size, ranges_ok) = probe(&url);
    let result = match size {
        Some(sz) if sz >= 8_000_000 && ranges_ok && threads > 1 => chunk_download(&url, &dest, sz, threads),
        _ => single_download(&url, &dest, !force),
    };
    match result {
        Ok(()) => {}
        Err(e) => { eprintln!("Download failed: {e}"); std::process::exit(1); }
    }
}
