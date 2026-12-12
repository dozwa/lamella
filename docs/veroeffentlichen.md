# Veröffentlichen: Signieren, Notarisieren, Updates

Wie eine Version entsteht, steht in `entwickeln.md`. Hier steht, was einmal einzurichten ist und wie es
geprüft wird.

## Stand

- **Eingerichtet:** Die acht Secrets sind seit dem 10.12.2026 hinterlegt, der öffentliche Schlüssel für
  Updates steht in `tauri.updater.conf.json`.
- **Vorbereitet, noch nie gelaufen:** der Release-Workflow und die Updates.
- **Geprüft:** Was `scripts/release.py` mit den beiden Branches tut, lief in einem Klon durch. Vor dem
  Hinterlegen lokal: Die .p12 lässt sich mit ihrem Passwort in einen Schlüsselbund importieren und enthält
  eine gültige Identität, Apple-ID, app-spezifisches Passwort und Team werden von `notarytool` angenommen,
  der Schlüssel für Updates signiert mit seinem Passwort. Die Signierprobe vom 10.12.2026 (Lauf
  48491833705, `0.4.0-dev`) baute für Apple Silicon und Intel: App und Image signiert (Developer ID, mit
  Zeitstempel), notarisiert, Ticket angeheftet, `spctl` sagt „accepted, Notarized Developer ID“; die
  Signatur des Updaters (`Lamella.app.tar.gz.sig`) entstand.
- **Nicht geprüft:** dass der Workflow nach `main` und `dev` pushen darf, dass die Signatur des Updaters
  zum eingebauten Schlüssel passt, ein Update zwischen zwei veröffentlichten Versionen.
- **Windows:** Der Release-Workflow und die Signierprobe bauen auch den Installer für Windows (x64, NSIS, pro
  Person installiert). Er ist nicht mit einem Zertifikat von Microsoft signiert (Authenticode); Windows warnt
  deshalb, wenn man ihn startet („Weitere Informationen“, dann „Trotzdem ausführen“). Die Signatur des Updaters
  (`Lamella_<Version>_x64-setup.exe.sig`) entsteht mit demselben Schlüssel wie beim Mac. Die Signierprobe vom
  11.12.2026 (Lauf 48796796383, `0.5.2-dev`) baute den Installer; seine Signatur für Updates passt zum
  eingebauten Schlüssel. Wichtig: Unter Git Bash kam das Passwort des Schlüssels verändert an, deshalb baut
  `scripts/build-release.ps1` in PowerShell. Eine Signatur von Microsoft bekommt der Installer nicht
  (Entscheidung vom 12.12.2026).
- **Linux:** Der Release-Workflow baut auf Ubuntu 22.04 ein AppImage und ein Paket (.deb) für x64, ohne
  Signatur des Systems. Das AppImage bekommt die Signatur des Updaters und ersetzt sich bei einem Update
  selbst; wer das Paket installiert hat, lädt die neue Version von Hand. Den privaten Schlüssel legt die App in
  den Schlüsselbund des Systems (Secret Service: GNOME-Schlüsselbund, KWallet); ohne ihn hilft
  `ORT_KEY_STORE=file`.

## Die Secrets

Im Repository unter Settings → Secrets and variables → Actions:

| Secret | Was es ist |
|---|---|
| `APPLE_CERTIFICATE` | Das Zertifikat „Developer ID Application“, als .p12 exportiert und Base64-kodiert (`base64 -i zertifikat.p12 \| pbcopy`) |
| `APPLE_CERTIFICATE_PASSWORD` | Das Passwort der .p12-Datei |
| `APPLE_SIGNING_IDENTITY` | Sein Name, etwa `Developer ID Application: Vorname Nachname (TEAMID)` |
| `APPLE_ID` | Die E-Mail-Adresse der Apple-ID |
| `APPLE_PASSWORD` | Ein app-spezifisches Passwort von account.apple.com |
| `APPLE_TEAM_ID` | Die Team-ID |
| `TAURI_SIGNING_PRIVATE_KEY` | Die private Hälfte des Schlüssels für Updates (Inhalt der Schlüsseldatei) |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Ihr Passwort |

Die sechs `APPLE_…`-Secrets gehören zusammen (#6), die beiden `TAURI_…` zu den Updates (#18). Fehlt das
Zertifikat, wird unsigniert gebaut; fehlen nur Apple-ID, Passwort oder Team, wird signiert, aber nicht
notarisiert.

## Schlüssel für Updates anlegen

Einmal, selbst, damit die private Hälfte durch keine anderen Hände geht:

```bash
cd app && npx tauri signer generate -w ~/.tauri/lamella.key      # fragt nach einem Passwort
```

- **Die öffentliche Hälfte** (Inhalt von `~/.tauri/lamella.key.pub`, eine Zeile) kommt in `pubkey` in
  `app/src-tauri/tauri.updater.conf.json`, auf `dev` committet. Diese Datei wird nur über die Konfiguration
  einer Version gelegt, solange sie einen Schlüssel nennt; die Dev-App hat sie nie.
- **Die private Hälfte** und ihr Passwort werden die beiden Secrets oben. Steht ein öffentlicher Schlüssel
  in der Datei und fehlt das Secret, bricht der Build ab und sagt es.
- **Beides zusätzlich außerhalb von GitHub verwahren.** Gehen sie verloren, lassen sich installierte Apps
  nicht mehr aktualisieren: Alle müssten einmal von Hand eine Version installieren.

Die erste Version mit Schlüssel ist die erste, *von* der aus aktualisiert werden kann; wer eine ältere hat
(0.3.0), installiert sie einmal von Hand. Eine Version ohne Schlüssel sucht trotzdem und zeigt die neuere
Version, mit einem Knopf zur Releases-Seite.

## Signierprobe

```bash
git push origin dev:signing-trial
```

Der Workflow `Signierprobe` baut die veröffentlichte App für beide Architekturen genau wie ein Release,
macht aber kein Release, kein Tag und kein `latest.json`. Sein letzter Schritt zeigt, was macOS zur Signatur
sagt (`codesign`, `stapler`, `spctl`); die Dateien hängen fünf Tage am Lauf. Nach jeder Änderung an einem
Secret laufen lassen.

## Wie ein Update abläuft

1. **Eine Version wird mit Signaturen gebaut.** Mit dem Schlüssel schreibt `tauri build` die App als Archiv
   (`.app.tar.gz`) und eine Signatur (`.sig`) daneben. Der Workflow legt beides in den Entwurf, und der Job
   `latest.json` schreibt daraus die Datei, aus der Apps von der Version erfahren
   (`scripts/latest-json.py`): Version, Einträge des Changelogs, je Architektur die Datei auf GitHub mit
   Signatur, dazu die Zahlen aus `ort-verify --compatibility`.
2. **Das Veröffentlichen legt `latest.json` dorthin, wo Apps fragen.** `.github/workflows/updates.yml` läuft,
   wenn ein Release veröffentlicht wird (nicht bei einem Entwurf), und committet dessen `latest.json` auf den
   Branch `updates`, der sonst nichts enthält. Nur für eine Version, die neuer ist als die dort stehende.
3. **Die App fragt** bei jedem Start und auf Wunsch: ein Abruf der Adresse in `SERVER`
   (`app/src-tauri/src/update.rs`), also dieser Datei bei `raw.githubusercontent.com` (einige Minuten hinter
   einer Änderung). Nichts in der Anfrage sagt etwas über die App oder die Person.
4. **Die Person startet das Update** im Dialog. Der Updater nimmt die Antwort der Prüfung, lädt die Datei aus
   dem Release und installiert sie nur, wenn die Signatur zum eingebauten öffentlichen Schlüssel passt und
   genau die angekündigte Version nennt. Eine Datei von anderswo als den Releases dieses Projekts wird nicht
   geladen. Läuft noch eine KI-Anfrage, ein Abgleich oder eine Prüfung bei Crossref, wartet die App damit.

Der Dialog warnt, wenn die neue Version etwas schreibt, das ältere nicht mehr lesen: ein neuer Schritt in
`MIGRATIONS`, eine höhere `FORMAT_VERSION` der Austauschdateien oder ein neuer Ereignistyp
(`exchange::compatibility`). Im Team sollten dann alle zur selben Zeit aktualisieren.

**Ein Release zurücknehmen:** den Workflow `Updates` von Hand starten, mit dem Tag der Version, von der Apps
erfahren sollen, und `force`. Wer die neuere schon hat, erfährt nichts.

**Die Prüfung ohne Release ausprobieren:** `ORT_UPDATE_SERVER=http://127.0.0.1:<Port>/latest.json` lässt
Dev-App und Brücke einen Server auf diesem Rechner fragen (nur eine solche Adresse gilt). Sie zeigen den
Hinweis und können nicht installieren.

## Generalprobe

Das ganze Update, Laden und Installieren eingeschlossen, vor dem ersten echten Release:

```bash
scripts/update-rehearsal.sh build      # zwei Versionen (0.0.1, 0.0.2) mit einem Wegwerf-Schlüssel, in target/rehearsal
scripts/update-rehearsal.sh run        # liefert 0.0.2 auf diesem Rechner aus und startet 0.0.1
```

In der App einen Namen eingeben; der Hinweis auf 0.0.2 erscheint, „Installieren und neu starten“ lädt,
prüft, ersetzt die App und startet sie als 0.0.2. Die Probe benutzt einen eigenen Datenordner und keinen
Schlüsselbund; die echten Reviews bleiben unberührt. Nur macOS.

Auf den ersten signierten Versionen noch herauszufinden: macOS ersetzt die App nur dort, wo sie ersetzt
werden darf (nicht aus dem Image heraus, nicht in einem Ordner ohne Schreibrecht). Scheitert der Build einer
Architektur, läuft der Job `latest.json` nicht und der Entwurf hat keines: den Job erneut starten, bevor
veröffentlicht wird.

## Rechte des Workflows

Der Workflow committet und pusht als `github-actions[bot]` nach `main` und `dev`. Wird einer der Branches
einmal geschützt, braucht der Bot die Erlaubnis zu pushen, oder der Workflow ein eigenes Token.

Anleitungen von Tauri: https://v2.tauri.app/distribute/sign/macos/ und https://v2.tauri.app/plugin/updater/
