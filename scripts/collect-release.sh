#!/usr/bin/env bash
# Sammelt, was von einem Build ins Release gehört, unter den Namen, die es dort trägt.
#   scripts/collect-release.sh <Ziel> <aarch64|x64> <Version> <Ausgabeordner>
#
# Windows: der Installer (NSIS) als `Lamella_<Version>_x64-setup.exe`; ein Update lädt und startet ihn selbst,
# deshalb gehört seine Signatur daneben.
#
# Mac: Das Image heißt schon nach Version und Architektur. Das Archiv der App, das ein Update installiert, heißt bei
# beiden Architekturen gleich und bekommt deshalb Version und Architektur in den Namen; `latest-json.py` liest
# die Architektur daraus. Signaturen (`.sig`) gibt es nur mit dem Schlüssel für Updates.
set -euo pipefail

target="${1:?Ziel fehlt}"; arch="${2:?Architektur fehlt}"; version="${3:?Version fehlt}"; out="${4:?Ausgabeordner fehlt}"
root="$(cd "$(dirname "$0")/.." && pwd)"
bundle="$root/target/$target/release/bundle"
mkdir -p "$out"
shopt -s nullglob
if [[ "$target" == *windows* ]]; then
  installers=("$bundle"/nsis/*-setup.exe)
  if [ ${#installers[@]} -ne 1 ]; then
    echo "::error::genau einen Installer in $bundle/nsis erwartet, gefunden: ${#installers[@]}"
    exit 1
  fi
  cp "${installers[0]}" "$out/Lamella_${version}_${arch}-setup.exe"
  if [ -f "${installers[0]}.sig" ]; then
    cp "${installers[0]}.sig" "$out/Lamella_${version}_${arch}-setup.exe.sig"
  elif [ "$(python3 "$root/scripts/latest-json.py" key)" = yes ]; then
    echo "::error::Der Installer hat keine Signatur für Updates, obwohl tauri.updater.conf.json einen Schlüssel nennt."
    exit 1
  fi
  ls -l "$out"
  exit 0
fi
images=("$bundle"/dmg/*.dmg)
if [ ${#images[@]} -ne 1 ]; then
  echo "::error::genau ein Image in $bundle/dmg erwartet, gefunden: ${#images[@]}"
  exit 1
fi
cp "${images[0]}" "$out/Lamella_${version}_${arch}.dmg"
for file in "$bundle"/macos/*.app.tar.gz; do
  cp "$file" "$out/Lamella_${version}_${arch}.app.tar.gz"
  if [ -f "$file.sig" ]; then cp "$file.sig" "$out/Lamella_${version}_${arch}.app.tar.gz.sig"; fi
done
ls -l "$out"
