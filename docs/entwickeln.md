# Entwickeln: der Branch `dev` und der Branch `main`

| | `dev` | `main` |
|---|---|---|
| Enthält | die laufende Arbeit | die veröffentlichte Version |
| App | Lamella Dev | Lamella |
| Kennung | `org.openreviewtool.desktop.dev` | `org.openreviewtool.desktop` |
| Version | `0.4.0-dev` | `0.4.0` |
| Gebaut | bei jedem Push, als CI-Artefakte `lamella-dev-macos`, `lamella-dev-windows` (Installer) und `lamella-dev-linux` (AppImage und .deb) | wenn `dev` nach `main` gemergt wird |
| Zu finden | am CI-Lauf, mit Zugang zum Repository | auf der Releases-Seite |

Beide Apps lassen sich nebeneinander installieren. Jede hat ihren eigenen Datenordner
(`~/Library/Application Support/<Kennung>/`), also eigene Reviews, eigene Einstellungen und eine eigene
Identität, und ihren eigenen Eintrag im Schlüsselbund („open-review-tool“ und „open-review-tool-dev“). Die
Dev-App rührt die echten Reviews nie an. Signieren, Notarisieren und Updates stehen in `veroeffentlichen.md`.

**Die Dev-App ist der Standard.** `app/src-tauri/tauri.conf.json` beschreibt sie, also bauen `tauri dev`, ein
schlichtes `tauri build` und die CI alle die Dev-App. Nur der Release-Workflow und die Signierprobe legen
`app/src-tauri/tauri.release.conf.json` darüber, das Namen und Kennung der veröffentlichten App trägt.

**Auf `main` wird nichts direkt committet.** Der Branch bewegt sich nur, wenn ein erprobter Stand von `dev`
hineingemergt wird, und **jeder Merge nach `main` macht eine Version**: Nummer, Tag, App und die nächste
Dev-Version folgen von selbst.

## Tag für Tag: auf `dev`

**Bauen auf einem externen Laufwerk.** `scripts/build-extern.sh <Befehl …>` lässt einen Befehl mit
`CARGO_TARGET_DIR` auf dem Laufwerk aus `ORT_BUILD_VOLUME` laufen (Vorgabe „Samsung SSD EVO Plus“), in einem
eigenen Ordner je Lauf, und löscht den Ordner danach, auch nach einem Fehler oder Abbruch. Fertige Pakete landen
vorher in `build-output/<Lauf>/` (nicht im Repository). Jeder Lauf baut von vorn (`cargo test -p ort-core` etwa
anderthalb Minuten); ohne Laufwerk bricht das Skript ab. Etwa
`scripts/build-extern.sh cargo test -p ort-core` oder
`scripts/build-extern.sh npm --prefix app run tauri build -- --bundles app`.

```bash
git switch dev
cargo test -p ort-core && cargo test -p open-review-tool      # vor einem Commit
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings
(cd app && npm run typecheck)
git push                                                      # die CI prüft und baut die Dev-App
```

Jede Änderung, die jemand bei der Arbeit bemerkt, bekommt eine Zeile in `CHANGELOG.md` unter „Auf `dev`, in
keiner Version“, unter „### Neu“, „### Geändert“ oder „### Behoben“. Der Dialog für Updates zeigt diesen Text;
er ist für Nutzerinnen und Nutzer geschrieben, nicht für die Entwicklung.

Das Handbuch im Wiki beschreibt die veröffentlichte Version. Was nur auf `dev` gilt, wird dort erst
eingetragen, wenn die Version entsteht (siehe unten), oder bis dahin als „Auf `dev`, noch in keiner Version“
markiert.

Eine Review-Datei, die die Dev-App geöffnet hat, öffnet eine ältere veröffentlichte App nicht mehr, wenn
`dev` einen neuen Schritt in `MIGRATIONS` hat. Dateien deshalb nie aus dem Datenordner der Dev-App in den der
veröffentlichten App kopieren; über Pakete austauschen.

## Von `dev` nach `main`: eine Version machen

Nur aus einem Stand, der als Dev-App gebaut und ausprobiert wurde.

1. Einen Pull Request von `dev` nach `main` öffnen (`gh pr create --base main --head dev`). Die CI prüft ihn.
2. Mit **„Create a merge commit“** mergen (`gh pr merge --merge`). Nicht Squash und nicht Rebase: Der
   Release-Workflow weist das ab, weil die Branches dann nicht mehr wüssten, was sie teilen.

Der Merge startet `.github/workflows/release.yml`. Der Workflow erledigt den Rest:

- **Auf `main`:** Aus `0.4.0-dev` wird in jeder Datei `0.4.0`, die Einträge unter „Auf `dev`, in keiner
  Version“ wandern unter die Überschrift „0.4.0“ mit Datum, das wird als „Version 0.4.0“ committet und als
  `v0.4.0` getaggt.
- **Die App** Lamella wird für Apple Silicon gebaut (nicht für Intel-Macs: Dort kann im Projekt niemand
  testen), signiert und notarisiert, wenn die Secrets liegen, und in den **Entwurf** eines Release gelegt, mit
  den Einträgen des Changelogs als Text. Daneben entsteht der **Installer für Windows** (x64,
  `Lamella_<Version>_x64-setup.exe`). Er hat keine Signatur von Microsoft, SmartScreen warnt also beim ersten
  Start; die Signatur für Updates bekommt er wie die Mac-App, und `latest.json` nennt ihn als
  `windows-x86_64`. Für **Linux** (x64, gebaut auf Ubuntu 22.04) entstehen `Lamella_<Version>_x64.AppImage`
  mit Signatur für Updates (`linux-x86_64` in `latest.json`; nur ein AppImage ersetzt sich selbst) und
  `lamella_<Version>_amd64.deb` für Debian und Ubuntu.
- **Auf `dev`:** `main` wird zurückgemergt, und die Version wird `0.4.1-dev`.

**Bevor der Entwurf veröffentlicht wird:** die App aus dem Entwurf laden und starten, und das Handbuch im
Wiki auf den Stand dieser Version bringen (`../lamella-wiki`, gegen die Einträge des Changelogs prüfen).
Erst das Veröffentlichen sagt es den installierten Apps (`updates.yml`) und bringt Versionsnummer, Datum und
Downloads auf die Landingpage (`website.yml`, siehe `site/README.md`). Danach `git pull` auf `dev`: Der
Workflow hat dort Commits ergänzt.

Die Nummer ist die, die `dev` trägt. Für einen größeren Schritt vor dem Pull Request auf `dev` setzen:
`python3 scripts/set-version.py 0.5.0-dev` macht die nächste Version zu `0.5.0`.

`python3 scripts/release.py version` auf `main` und `python3 scripts/release.py dev` auf `dev` sind, was der
Workflow ausführt. Keines pusht; in einem Klon zeigen sie, was ein Merge täte.

## Was die beiden auseinanderhält

- **Der Standard ist die Dev-App.** Kein Befehl baut aus Versehen die veröffentlichte App.
- **Nur `main` veröffentlicht.** Der Release-Workflow läuft bei einem Push nach `main` und sonst nie; ein von
  Hand gepushtes Tag baut nichts. Eine Version, die schon getaggt ist, entsteht nicht zweimal.
- **Nur ein echter Merge veröffentlicht.** Ein Squash oder Rebase von `dev` wird abgewiesen; nichts wird
  getaggt oder gebaut.
- **Eine Version in allen Dateien.** `python3 scripts/set-version.py --check` sagt, welche Version die
  Dateien nennen und ob sie übereinstimmen; die CI prüft das bei jedem Push.
- **Die Dev-App sucht nicht nach Updates** und kann sich nicht selbst aktualisieren.
- **Nie nach `main` mergen, um etwas auszuprobieren.** Dafür gibt es die Dev-App und die Signierprobe.

## Eine veröffentlichte Version reparieren

Braucht jemand eine Korrektur und `dev` ist nicht reif, geht sie über einen kurzen Branch nach `main`, unter
der nächsten Nummer, die hier von Hand gesetzt wird:

```bash
git switch -c fix origin/main
# beheben, testen, committen (oder: git cherry-pick <Commit von dev>)
python3 scripts/set-version.py 0.4.1
# CHANGELOG.md: unter „## Versionen“ eine Überschrift „### 0.4.1 (Datum)“ mit der Korrektur
git commit -am "Version 0.4.1: <was repariert wurde>"
git push -u origin fix
gh pr create --base main --head fix && gh pr merge --merge
```

Der Workflow taggt `v0.4.1`, baut, mergt `main` nach `dev` und setzt `dev` auf `0.4.2-dev`. Haben beide
Branches dieselben Zeilen des Changelogs geändert, bleibt dieser letzte Schritt stehen und sagt es; die
Version entsteht trotzdem, und `main` wird dann von Hand nach `dev` gemergt.
