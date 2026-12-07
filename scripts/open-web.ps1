# Build web/PWA + open it. (Desktop auto-opens too.)
& "$PSScriptRoot\build-web.ps1"
Write-Host "Serving embedded app + opening browser..."
$env:RELAX_OPEN='1'; .\target\release\relax.exe
