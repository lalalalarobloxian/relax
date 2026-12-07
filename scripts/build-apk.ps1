# APK scaffold (NOT verified in this offline build). Requires Node + Android SDK + network.
# Approach: package the web build (dist/) into an Android app.
$ErrorActionPreference = 'Stop'
& "$PSScriptRoot\build-web.ps1"
Write-Host "Next (needs network + Android SDK):"
Write-Host "  npm i -g @capacitor/cli @capacitor/core @capacitor/android"
Write-Host "  npx cap init Relax com.relax.app --web-dir=dist"
Write-Host "  npx cap add android"
Write-Host "  npx cap copy android"
Write-Host "  npx cap open android   # build APK in Android Studio, or: cd android && ./gradlew assembleDebug"
Write-Host "Alternative: PWA -> Bubblewrap 'npx @bubblewrap/cli init' -> build APK. See docs/BUILDS.md."
