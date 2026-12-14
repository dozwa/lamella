#!/usr/bin/env bash
# Legt den committeten Stand von site/html auf den Branch `website`, von dem ihn der Server holt.
# Der Workflow website.yml ruft es auf; von Hand geht es ebenso, aus einem Klon mit Schreibrecht.
set -euo pipefail
cd "$(dirname "$0")/.."
python3 scripts/website.py check
tree=$(git rev-parse HEAD:site/html)
parent=()
if git fetch -q origin website 2>/dev/null; then
  if [ "$(git rev-parse 'FETCH_HEAD^{tree}')" = "$tree" ]; then
    echo "Der Branch website hat diesen Stand schon."
    exit 0
  fi
  parent=(-p "$(git rev-parse FETCH_HEAD)")
fi
commit=$(git commit-tree "$tree" ${parent[@]+"${parent[@]}"} -m "Landingpage aus $(git rev-parse --short HEAD)")
git push origin "$commit:refs/heads/website"
