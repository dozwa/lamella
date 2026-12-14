#!/bin/sh
# Holt die Dateien der Landingpage vom Branch `website`, wenn es dort etwas Neues gibt.
# Läuft alle zehn Minuten (/etc/cron.d/lamella-site) als Benutzer `lamella-site`, der nur /srv/lamella-site/html und
# /srv/lamella-site/repo schreiben darf. Meldungen: journalctl -t lamella-site
set -eu
cd /srv/lamella-site
exec 9> repo/lock
flock -n 9 || exit 0

export HOME=/srv/lamella-site GIT_TERMINAL_PROMPT=0 GIT_CONFIG_NOSYSTEM=1
[ -d repo/git ] || git init -q --bare repo/git
git() { command git --git-dir=repo/git "$@"; }
timeout 120 git --git-dir=repo/git -c fetch.fsckObjects=true fetch -q --depth 1 https://github.com/dozwa/lamella.git refs/heads/website
new=$(git rev-parse FETCH_HEAD)
[ "$new" != "$(cat repo/stand 2> /dev/null || true)" ] || exit 0

# nur gewöhnliche Dateien (keine Verweise, nichts Ausführbares), zusammen höchstens 20 MB, und die Pflichtseiten sind da
if git ls-tree -r "$new" | grep -qv '^100644 blob '; then
  echo "FEHLER: ${new} enthält etwas anderes als gewöhnliche Dateien, nichts übernommen"; exit 1
fi
size=$(git ls-tree -rl "$new" | awk '{ n += $4 } END { print n + 0 }')
[ "$size" -le 20000000 ] || { echo "FEHLER: ${new} ist mit ${size} Byte zu groß, nichts übernommen"; exit 1; }
for page in index.html en/index.html impressum.html datenschutz.html en/imprint.html en/privacy.html style.css; do
  git cat-file -e "$new:$page" 2> /dev/null || { echo "FEHLER: ${new} fehlt ${page}, nichts übernommen"; exit 1; }
done

rm -rf repo/neu; mkdir repo/neu
git archive --output=repo/neu.tar "$new"
tar -xf repo/neu.tar -C repo/neu
rsync -rtc --delete --delay-updates --chmod=D755,F644 repo/neu/ html/
rm -rf repo/neu repo/neu.tar
echo "$new" > repo/stand
echo "Landingpage ist jetzt auf dem Stand ${new}"
