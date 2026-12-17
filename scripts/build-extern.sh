#!/usr/bin/env bash
# Baut auf dem externen Laufwerk statt auf der internen Platte und räumt nach dem Lauf auf.
#
#   scripts/build-extern.sh cargo test -p ort-core
#   scripts/build-extern.sh cargo clippy --workspace --all-targets -- -D warnings
#   scripts/build-extern.sh npm --prefix app run tauri dev
#   scripts/build-extern.sh npm --prefix app run tauri build -- --bundles app
#
# Jeder Lauf bekommt einen eigenen Ordner `<Laufwerk>/lamella-build/<Zeit>-<Prozess>` als `CARGO_TARGET_DIR`;
# gleichzeitige Läufe (mehrere Sitzungen im selben Arbeitsbaum) stören sich so nicht. Ist der Befehl fertig,
# gelungen, fehlgeschlagen oder abgebrochen, wird der Ordner gelöscht. Was ein Lauf an fertigen Paketen baut
# (`…/release/bundle`, `…/debug/bundle`), kopiert das Skript vorher nach `build-output/<Lauf>/` im Repository.
# Jeder Lauf baut deshalb von vorn.
#
# Das Laufwerk nennt `ORT_BUILD_VOLUME` (Vorgabe: „Samsung SSD EVO Plus“). Fehlt es, bricht das Skript ab,
# statt auf die interne Platte auszuweichen.
set -euo pipefail

volume="${ORT_BUILD_VOLUME:-/Volumes/Samsung SSD EVO Plus}"
if [ ! -d "$volume" ] || [ ! -w "$volume" ]; then
  echo "Externes Laufwerk nicht gefunden oder nicht beschreibbar: $volume" >&2
  echo "Anschließen oder ORT_BUILD_VOLUME auf ein anderes Laufwerk setzen." >&2
  exit 2
fi
if [ $# -eq 0 ]; then
  echo "Aufruf: scripts/build-extern.sh <Befehl …>" >&2
  exit 2
fi

root=$(cd "$(dirname "$0")/.." && pwd)
name="$(date +%Y%m%d-%H%M%S)-$$"
run="$volume/lamella-build/$name"
mkdir -p "$run"

finish() {
  local status=$?
  trap - EXIT INT TERM
  # Fertige Pakete vor dem Löschen sichern; `ditto` behält Signaturen und Verweise in der App.
  while IFS= read -r bundle; do
    local relative="${bundle#"$run"/}"
    mkdir -p "$root/build-output/$name/$(dirname "$relative")"
    ditto "$bundle" "$root/build-output/$name/$relative"
    echo "== Pakete gesichert: build-output/$name/$relative" >&2
  done < <(find "$run" -type d -name bundle -path "*/release/bundle" -o -type d -name bundle -path "*/debug/bundle" 2>/dev/null)
  rm -rf "$run"
  rmdir "$volume/lamella-build" 2>/dev/null || true
  echo "== Build-Ordner gelöscht: $run" >&2
  exit "$status"
}
trap finish EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

echo "== Build-Ordner: $run" >&2
export CARGO_TARGET_DIR="$run"
"$@"
