# Lamella

<img src="docs/img/logo/lamella-logo-horizontal.jpg" alt="Lamella" width="420">

> **In English:** Lamella is an open-source desktop app (macOS, Windows and Linux) for scoping reviews (JBI),
> systematic reviews and related review types. It takes a team from the search through screening, full texts
> and extraction to the report with flow diagram and reproducibility package. A review needs no server: each
> person works in their own copy, decisions travel as signed files, and every decision is a signed event in
> an append-only log. What a person must not see during a blinded stage is not in their file. The interface,
> templates, guidance and report come in German and English, and so does the
> [user guide in the wiki](https://github.com/dozwa/lamella/wiki/User-guide); this README and the changelog are in German. Lamella is an **alpha**: an
> early version that has been tried on few reviews so far.

> **Alpha:** Lamella ist eine frühe Fassung und noch an wenigen Reviews erprobt. Die App nennt den Stand unten
> in der Seitenleiste. Fehler bitte über „Fehler melden“ in der App oder als
> [Issue](https://github.com/dozwa/lamella/issues) mitteilen. Was die Stufen bedeuten und woran der Wechsel zur
> Beta hängt, steht in [docs/reifegrad.md](docs/reifegrad.md).

Lamella ist ein Open-Source-Werkzeug für Scoping Reviews (JBI), Systematic Reviews und verwandte Review-Typen,
gebaut als native Mac-App. Es führt ein Team von der Suche über Screening, Volltexte und Extraktion bis zum
Bericht mit Flussdiagramm und Reproduktionspaket.

- **Kein Server:** Jede Person arbeitet in ihrer eigenen Kopie des Reviews. Entscheidungen reisen als signierte
  Dateien, von Hand oder über einen gemeinsamen Ordner.
- **Nachprüfbar:** Jede Entscheidung ist ein signiertes Ereignis in einem Log, das sich nur fortschreiben lässt.
- **Verblindet:** Was eine Person während einer verblindeten Stufe nicht sehen soll, steht nicht in ihrer Datei.
- **Zweisprachig:** Oberfläche, Vorlagen, Leitlinien und Bericht gibt es auf Deutsch und Englisch.

**Webseite mit Downloads:** [lamella.dorianzwanzig.de](https://lamella.dorianzwanzig.de/)
([English](https://lamella.dorianzwanzig.de/en/))

Wie man mit Lamella arbeitet, beschreibt das [Handbuch im Wiki](https://github.com/dozwa/lamella/wiki) mit
Bildschirmfotos. Am schnellsten lernt man die App mit den beiden Lernmodulen auf ihrer Startseite: einem
schnellen Review allein und einem Scoping Review zu zweit.

## Installieren

Die App liegt auf der [Releases-Seite](https://github.com/dozwa/lamella/releases). Die Seite
[Installieren und erster Start](https://github.com/dozwa/lamella/wiki/Installieren-und-erster-Start) erklärt
die Freigabe unter macOS, solange die App nicht signiert ist, und wo die Daten liegen. Was sich von Version zu
Version ändert, steht im [Changelog](CHANGELOG.md).

## Entwickeln

Voraussetzungen: Xcode Command Line Tools, Rust (z. B. `brew install rustup && rustup default stable`), Node 22.

```bash
cargo test -p ort-core                       # Tests des Kerns

cd app
npm install
npm run tauri dev                            # App mit Neuladen bei Änderungen
npm run tauri build -- --bundles app         # target/release/bundle/macos/Lamella Dev.app
```

Gearbeitet wird auf dem Branch `dev`; gebaut wird dabei die Dev-App „Lamella Dev“ mit eigenem Datenordner
und eigenem Eintrag im Schlüsselbund, damit sie die echten Reviews nie anrührt. Ein Merge nach `main` macht
eine Version ([Entwickeln](docs/entwickeln.md), [Veröffentlichen](docs/veroeffentlichen.md)).

Zum Ausprobieren ohne den Schlüsselbund, mit Beispiel-Reviews in einem eigenen Datenordner:

```bash
cargo run -p ort-core --example demo_data -- /tmp/ort-demo "Dein Name" [de|en]
cd app && ORT_DATA_DIR=/tmp/ort-demo ORT_KEY_STORE=file npm run tauri dev
```

| Pfad | Inhalt |
| --- | --- |
| `crates/ort-core/` | Fachkern ohne Oberfläche: Event-Log, Projektionen, Vorlagen, Bericht, Austausch |
| `crates/ort-verify/` | Prüfwerkzeug für die Kommandozeile |
| `app/src-tauri/` | Tauri-Hülle: Befehle für die Oberfläche, Schlüsselbund, Abrufe bei anderen Diensten |
| `app/src/` | Oberfläche mit React und TypeScript |
| `docs/` | Anforderungen, Umsetzungsplan, Regeln der Oberfläche |

Die Architektur beschreibt `CLAUDE.md`. Crates, Dateiformate und der Eintrag im Schlüsselbund heißen noch
nach dem früheren Namen „Open Review Tool“.

## Nachprüfen

`ort-verify` prüft ein Reproduktionspaket oder eine Review-Datei ohne die App:

```bash
cargo run -p ort-verify -- <Ordner, .ortpub oder .ortreview> [--owner-key "<Fingerabdruck>"]
```

Mehr dazu steht auf der Seite [Nachweis](https://github.com/dozwa/lamella/wiki/Nachweis).

## Weitere Dokumente

- [Entwickeln](docs/entwickeln.md) und [Veröffentlichen](docs/veroeffentlichen.md): Branches, Versionen, Signieren, Updates
- [Wie Lamella geprüft ist](docs/pruefung.md): was die Tests abdecken und was nicht
- [Abweichungen und offene Entscheidungen](docs/abweichungen.md): was anders gebaut wurde als geplant
- [Umsetzungsplan](docs/umsetzungsplan.md) und [Anforderungsanalyse](docs/anforderungsanalyse.md)
- [Datenschutzerklärung](docs/DATENSCHUTZ.md) ([English](docs/PRIVACY.md)) und
  [Nutzungsbedingungen](docs/NUTZUNGSBEDINGUNGEN.md) ([English](docs/TERMS.md)), beide Entwürfe und noch nicht
  rechtlich geprüft

## Lizenz

MIT, siehe `LICENSE`.
