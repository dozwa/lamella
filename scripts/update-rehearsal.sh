#!/usr/bin/env bash
# Generalprobe eines Updates aus der App heraus, auf diesem Mac, vor einem echten Release.
#
#   scripts/update-rehearsal.sh build     baut zwei veröffentlichte Versionen mit einem Wegwerf-Schlüssel
#   scripts/update-rehearsal.sh run       liefert die neuere aus und startet die ältere
#
# `build` erzeugt ein Wegwerf-Schlüsselpaar, baut 0.0.1 und 0.0.2 als veröffentlichte App („Lamella“), damit
# signiert, behält 0.0.1 als installierte App und legt das Update-Archiv von 0.0.2 mit Signatur und einem
# latest.json daneben, wie ein Release sie hätte. `run` liefert diesen Ordner auf diesem Rechner aus und
# startet 0.0.1 mit ORT_UPDATE_SERVER dorthin, einem eigenen Datenordner und dem Schlüssel in einer Datei
# statt im Schlüsselbund. In der App: Namen eingeben, dann der Hinweis auf 0.0.2 → „Installieren und neu
# starten“ → der Fortschritt → die App startet als 0.0.2 neu (Einstellungen → Über Lamella).
#
# Alles liegt in target/rehearsal. Der Schlüssel wird mit weggeworfen; er ist nie der Schlüssel echter
# Releases. Nur diese beiden Builds nehmen ein Update über http an, und nur von 127.0.0.1
# (`files_are_ours` mit der Adresse der Probe); die Signatur wird geprüft wie bei jedem Release.
# Die App ist nicht mit einer Developer ID signiert. Die echten Reviews und der Schlüsselbund bleiben unberührt.
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
WORK="$ROOT/target/rehearsal"
PORT="${PORT:-8765}"
OLD=0.0.1
NEW=0.0.2

build() {
  rm -rf "$WORK"
  mkdir -p "$WORK/server" "$WORK/Applications" "$WORK/data" "$WORK/signatures"
  (cd "$ROOT/app" && npx tauri signer generate --ci -p probe -w "$WORK/key" >/dev/null)
  local pubkey
  pubkey=$(cat "$WORK/key.pub")
  for version in "$OLD" "$NEW"; do
    cat >"$WORK/conf-$version.json" <<EOF
{
  "version": "$version",
  "bundle": { "createUpdaterArtifacts": true },
  "plugins": { "updater": { "pubkey": "$pubkey", "requireSignedVersion": true, "dangerousInsecureTransportProtocol": true } }
}
EOF
    echo "== baue $version"
    (cd "$ROOT/app" && TAURI_SIGNING_PRIVATE_KEY="$(cat "$WORK/key")" TAURI_SIGNING_PRIVATE_KEY_PASSWORD=probe \
      npx tauri build --config src-tauri/tauri.release.conf.json --config "$WORK/conf-$version.json" --bundles app)
    local bundle="${CARGO_TARGET_DIR:-$ROOT/target}/release/bundle/macos"
    if [ "$version" = "$OLD" ]; then
      ditto "$bundle/Lamella.app" "$WORK/Applications/Lamella.app"
    else
      cp "$bundle/Lamella.app.tar.gz" "$WORK/server/Lamella_${NEW}_aarch64.app.tar.gz"
      cp "$bundle/Lamella.app.tar.gz.sig" "$WORK/signatures/Lamella_${NEW}_aarch64.app.tar.gz.sig"
      # derselbe Build für beide Architekturen: Die Probe läuft auf dem Mac, der gebaut hat
      cp "$bundle/Lamella.app.tar.gz" "$WORK/server/Lamella_${NEW}_x64.app.tar.gz"
      cp "$bundle/Lamella.app.tar.gz.sig" "$WORK/signatures/Lamella_${NEW}_x64.app.tar.gz.sig"
    fi
  done
  printf '### Neu\n\n- **Die Generalprobe** eines Updates aus der App heraus.\n' >"$WORK/notes.md"
  (cd "$ROOT" && cargo run --quiet -p ort-verify -- --compatibility >"$WORK/compatibility.json")
  python3 "$ROOT/scripts/latest-json.py" write --tag "v$NEW" --signatures "$WORK/signatures" --notes "$WORK/notes.md" --compatibility "$WORK/compatibility.json" --out "$WORK/server/latest.json"
  # die Dateien liegen auf diesem Rechner, nicht in einem Release auf GitHub
  sed -i '' "s#https://github.com/dozwa/lamella/releases/download/v$NEW/#http://127.0.0.1:$PORT/#" "$WORK/server/latest.json"
  echo "== fertig: scripts/update-rehearsal.sh run"
}

run() {
  [ -d "$WORK/Applications/Lamella.app" ] || { echo "zuerst: scripts/update-rehearsal.sh build" >&2; exit 1; }
  (cd "$WORK/server" && exec python3 -m http.server "$PORT" --bind 127.0.0.1) &
  local server=$!
  trap 'kill $server 2>/dev/null' EXIT
  echo "== liefere $WORK/server auf Port $PORT aus; starte $OLD"
  ORT_UPDATE_SERVER="http://127.0.0.1:$PORT/latest.json" ORT_DATA_DIR="$WORK/data" ORT_KEY_STORE=file \
    "$WORK/Applications/Lamella.app/Contents/MacOS/"*
  echo "== die App wurde beendet. Installiert ist jetzt: $(defaults read "$WORK/Applications/Lamella.app/Contents/Info" CFBundleShortVersionString)"
  # die nach dem Update neu gestartete App läuft von selbst weiter; in der App beenden, dann Enter
  read -r -p "Enter, wenn die neu gestartete App beendet ist. " || true
}

case "${1:-}" in
  build) build ;;
  run) run ;;
  *) sed -n '2,19p' "$0" | sed 's/^# \{0,1\}//'; exit 1 ;;
esac
