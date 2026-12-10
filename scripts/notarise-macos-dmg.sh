#!/usr/bin/env bash
# Notarisiert das macOS-Image nach dem Build und heftet das Ticket an, auf einem GitHub-Runner.
# Der Bundler notarisiert die App darin, nicht das Image: Ohne diesen Schritt meldet Gatekeeper,
# das Image stamme von einem Entwickler, den Apple nicht geprüft hat.
#
#   scripts/notarise-macos-dmg.sh <Ordner mit den .dmg-Dateien>
#
# Liest die Secrets des Release: APPLE_ID, APPLE_PASSWORD (ein app-spezifisches Passwort) und
# APPLE_TEAM_ID. Ohne sie tut es nichts: Der Build ist dann ohnehin unsigniert.
set -euo pipefail

if [ -z "${APPLE_ID:-}" ] || [ -z "${APPLE_PASSWORD:-}" ] || [ -z "${APPLE_TEAM_ID:-}" ]; then
  echo "Keine Secrets für die Notarisierung: Das Image bleibt, wie es ist."
  exit 0
fi

shopt -s nullglob
images=("${1:?Ordner mit den .dmg-Dateien fehlt}"/*.dmg)
if [ ${#images[@]} -eq 0 ]; then
  echo "::error::kein Image in $1"
  exit 1
fi
for image in "${images[@]}"; do
  xcrun notarytool submit "$image" --apple-id "$APPLE_ID" --password "$APPLE_PASSWORD" --team-id "$APPLE_TEAM_ID" --wait --timeout 30m
  xcrun stapler staple "$image"
  spctl -a -vv -t open --context context:primary-signature "$image"
done
