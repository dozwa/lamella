#!/usr/bin/env bash
# Baut die veröffentlichte App („Lamella“) für ein Ziel, wie der Release-Workflow und die Signierprobe es tun.
# Aufruf im Ordner app/:  ../scripts/build-release.sh <aarch64-apple-darwin|x86_64-apple-darwin|x86_64-unknown-linux-gnu>
#
# Unter Linux entstehen AppImage und Paket (.deb), ohne Signatur des Systems. Auf dem Mac signiert und notarisiert wird, wo die Secrets als Umgebungsvariablen gesetzt sind (APPLE_…); ohne sie
# entsteht dieselbe App unsigniert. Den Installer für Windows baut scripts/build-release.ps1: Über Git Bash käme
# das Passwort des Schlüssels für Updates verändert bei Tauri an. Mit einem öffentlichen Schlüssel in tauri.updater.conf.json wird die App
# mit dem Updater gebaut und braucht dann TAURI_SIGNING_PRIVATE_KEY.
set -euo pipefail

target="${1:?Ziel fehlt}"
root="$(cd "$(dirname "$0")/.." && pwd)"

# Ein nicht gesetztes Secret kommt als leerer Wert an, und der Bundler versuchte, damit zu signieren.
if [ "$(uname)" = Darwin ]; then
  for name in APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD APPLE_SIGNING_IDENTITY APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID; do
    if [ -z "${!name:-}" ]; then
      echo "::warning::$name ist nicht gesetzt"
      unset "$name"
    fi
  done
  # Signieren braucht Zertifikat, Passwort und Namen zusammen; Notarisieren Apple-ID, Passwort und Team.
  if [ -z "${APPLE_CERTIFICATE:-}" ] || [ -z "${APPLE_SIGNING_IDENTITY:-}" ]; then
    unset APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD APPLE_SIGNING_IDENTITY APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID
    echo "::notice::Kein Developer-ID-Zertifikat: Die App wird unsigniert gebaut."
  fi
else
  unset APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD APPLE_SIGNING_IDENTITY APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID
fi

configs=(--config src-tauri/tauri.release.conf.json)
# Updates aus der App heraus: nur mit beiden Hälften des Schlüssels
if [ "$(python3 "$root/scripts/latest-json.py" key)" = yes ]; then
  if [ -z "${TAURI_SIGNING_PRIVATE_KEY:-}" ]; then
    echo "::error::app/src-tauri/tauri.updater.conf.json nennt einen öffentlichen Schlüssel für Updates, aber das Secret TAURI_SIGNING_PRIVATE_KEY ist nicht gesetzt. Eine ohne ihn gebaute Version ließe sich nicht als Update installieren."
    exit 1
  fi
  configs+=(--config src-tauri/tauri.updater.conf.json)
else
  echo "::notice::Kein Schlüssel für Updates in app/src-tauri/tauri.updater.conf.json: Diese Version kann sich nicht selbst aktualisieren (docs/veroeffentlichen.md)."
  unset TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PASSWORD
fi
npx tauri build --target "$target" "${configs[@]}"
