#!/usr/bin/env bash
# APK scaffold (NOT verified). Requires Node + Android SDK + network.
set -euo pipefail
bash "$(dirname "$0")/build-web.sh"
echo "Next (needs network + Android SDK):"
echo "  npm i -g @capacitor/cli @capacitor/core @capacitor/android"
echo "  npx cap init Relax com.relax.app --web-dir=dist"
echo "  npx cap add android"
echo "  npx cap copy android"
echo "  npx cap open android   # or: cd android && ./gradlew assembleDebug"
echo "Alternative: PWA -> Bubblewrap 'npx @bubblewrap/cli init'. See docs/BUILDS.md."
