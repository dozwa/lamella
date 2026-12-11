#!/usr/bin/env bash
# Baut die veröffentlichte App („Lamella“) für ein Ziel, wie der Release-Workflow und die Signierprobe es tun.
# Aufruf im Ordner app/:  ../scripts/build-release.sh <aarch64-apple-darwin|x86_64-apple-darwin|x86_64-pc-windows-msvc>
#
# Auf dem Mac wird signiert und notarisiert, wo die Secrets als Umgebungsvariablen gesetzt sind (APPLE_…); ohne
# sie entsteht dieselbe App unsigniert. Unter Windows entsteht der Installer (NSIS, aus tauri.windows.conf.json)
# ohne Signatur von Microsoft; SmartScreen warnt beim ersten Start. Mit einem öffentlichen Schlüssel in tauri.updater.conf.json wird die App
# mit dem Updater gebaut und braucht dann TAURI_SIGNING_PRIVATE_KEY.
set -euo pipefail

target="${1:?Ziel fehlt}"
root="$(cd "$(dirname "$0")/.." && pwd)"
# Unter Windows heißt Python meist nur `python`.
python="$(command -v python3 || command -v python)"

# Ein nicht gesetztes Secret kommt als leerer Wert an, und der Bundler versuchte, damit zu signieren.
for name in APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD APPLE_SIGNING_IDENTITY APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID; do
  if [ -z "${!name:-}" ]; then
    [[ "$target" == *windows* ]] || echo "::warning::$name ist nicht gesetzt"
    unset "$name"
  fi
done
# Signieren braucht Zertifikat, Passwort und Namen zusammen; Notarisieren Apple-ID, Passwort und Team.
if [[ "$target" != *windows* ]] && { [ -z "${APPLE_CERTIFICATE:-}" ] || [ -z "${APPLE_SIGNING_IDENTITY:-}" ]; }; then
  unset APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD APPLE_SIGNING_IDENTITY APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID
  echo "::notice::Kein Developer-ID-Zertifikat: Die App wird unsigniert gebaut."
fi

if [[ "$target" == *windows* ]]; then
  # Git Bash wandelt Werte, die wie Pfade aussehen, beim Start von Windows-Programmen um; das Passwort des
  # Schlüssels für Updates käme dann verändert bei Tauri an.
  export MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' MSYS2_ENV_CONV_EXCL='*'
  if [ -n "${TAURI_SIGNING_PRIVATE_KEY_PASSWORD:-}" ]; then
    if node -e 'process.exit(process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD.length === Number(process.argv[1]) ? 0 : 1)' "${#TAURI_SIGNING_PRIVATE_KEY_PASSWORD}"; then
      echo "Das Passwort des Schlüssels für Updates kommt unverändert an."
    else
      echo "::warning::Das Passwort des Schlüssels für Updates kommt verändert bei Node an."
    fi
  fi
  unset APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD APPLE_SIGNING_IDENTITY APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID
fi

configs=(--config src-tauri/tauri.release.conf.json)
# Updates aus der App heraus: nur mit beiden Hälften des Schlüssels
if [ "$("$python" "$root/scripts/latest-json.py" key)" = yes ]; then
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
