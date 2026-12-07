// Tauri 2 app entry (desktop + Android).
// Desktop: launches the embedded Relax Rust server (sidecar binary `relax-server`) on
// 127.0.0.1:8787, waits until it accepts connections, then opens the window on it.
// The server child is killed when the app exits. Android: plain WebView over bundled assets
// (archive/radio playback works directly; server-backed features need the desktop/server build).
#[cfg(not(mobile))]
fn start_sidecar() -> Option<std::process::Child> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let mut found: Option<std::path::PathBuf> = None;
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("relax-server") {
                let p = e.path();
                let is_exe = p.extension().map(|x| x == "exe").unwrap_or(false);
                if is_exe || found.is_none() {
                    found = Some(p);
                    if is_exe { break; }
                }
            }
        }
    }
    let sidecar = found?;
    let child = std::process::Command::new(&sidecar)
        .env("RELAX_OPEN", "0")
        .env("PORT", "8787")
        .spawn()
        .ok()?;
    for _ in 0..100 {
        if std::net::TcpStream::connect(("127.0.0.1", 8787)).is_ok() { break; }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Some(child)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(not(mobile))]
    let mut sidecar = start_sidecar();
    let result = tauri::Builder::default()
        .run(tauri::generate_context!());
    #[cfg(not(mobile))]
    if let Some(child) = &mut sidecar {
        let _ = child.kill();
    }
    result.expect("error while running Relax");
}
