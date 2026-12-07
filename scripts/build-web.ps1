# Build web + PWA. The app is a single embedded SPA; this produces a static dist you can host.
$ErrorActionPreference = 'Stop'
cargo build --release
New-Item -ItemType Directory -Force -Path dist | Out-Null
# Extract embedded shell to a static folder for pure-web hosting (also served by the binary at /).
Copy-Item src\web\index.html dist\index.html
Copy-Item src\web\app.css dist\app.css
Copy-Item src\web\app.js dist\app.js
Copy-Item src\web\manifest.webmanifest dist\manifest.webmanifest
Copy-Item src\web\sw.js dist\sw.js
Write-Host "Web build ready in .\dist  (host anywhere; PWA installable). Also: cargo run --release serves it at /."
