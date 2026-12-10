# Lamella

<img src="docs/img/logo/lamella-logo-horizontal.jpg" alt="Lamella" width="420">

**Bedienung:** Das [Handbuch im Wiki](https://github.com/dozwa/lamella/wiki) beschreibt jede Funktion mit Bildschirmfotos.

Lamella hieß bis Dezember 2026 „Open Review Tool“; Crates (`ort-core`, `ort-verify`), Dateiformate und der Eintrag im Schlüsselbund tragen weiter den alten Namen.

Open-Source-Werkzeug für das Screening in Scoping Reviews (JBI) und Systematic Reviews, als native Mac-App.
Kernideen: ein unveränderliches, signiertes Event-Log für alle Entscheidungen, ein Stufen-Workflow mit Pilot,
Verblindung, Klärung und Snapshots, eine Auswertung der Übereinstimmung mit Konfidenzintervallen und
Zusammenarbeit ohne Server über Austauschdateien.

> Status (20.11.2026): Mac-App mit Rust und Tauri 2. Der vollständige Ablauf eines Scoping Reviews wird nach
> `docs/umsetzungsplan.md` in Meilensteinen gebaut; fertig sind 0 (Fundament), 1 (Vorlage und Ablauf),
> 2 (Kriterien und Screening-Ansicht), 3 (Suche, Import, Dubletten), 4 (Volltext mit Markierungen und Kommentaren),
> 5 (Bericht, Teil 1), 6 (Zitationssuche, Bündeln, Quellenart), 7 (Formulare und Charting), 8 (Bericht,
> Teil 2 und Update, ohne das Rückschreiben nach Zotero), 9 (Vorlagen „Rapid Review“ und
> „State-of-the-Art-Review“), 10 (Systematic Review) und 11 (Umbrella Review und qualitative Evidenzsynthese
> nach JBI, mit Überschneidungsmatrix und Befunden).
> Enthalten: Identität mit Schlüssel im Schlüsselbund, Reviews mit Rollen, Review-Typ als Vorlage mit Stationen,
> Gates und Runden, Kriterien mit Kürzeln und Erläuterungen, Suchen mit Versionen und Peer-Review-Vermerk, Import
> von RIS, BibTeX und PubMed (nbib) mit Suchversion und Herkunft, exakte und unscharfe Dubletten, Stufen mit drei
> Auswahlregeln, verblindetes Screening in drei Spalten mit Filtern, Volltexte aus einem Ordner oder aus Zotero
> mit Prüfsumme und Vorschau in der App, Markierungen und Kommentare im Volltext, Pflichtgrund im Volltext, Konflikte und Konsens (auch als
> Dritt-Entscheid), Übereinstimmung, Export je Stufe als CSV und JSON, Pakete und Rückmeldungen, Bericht mit Flussdiagramm (SVG),
> ausgeschlossenen Volltexten mit Grund, Eingeschlossenen als RIS, Suchanhang und Methodentext zur Auswahl,
> Zitationssuche als weitere Runde mit eigenem Zweig im Diagramm, Bündeln von Einträgen zu Quellen mit Quellenart,
> Formulare mit Versionen, verblindetes Charting doppelt oder einfach mit Prüfung, Abgleich je Feld, Tabelle und
> Häufigkeiten als CSV und JSON, Registrierung des Protokolls mit Liste der Abweichungen, Checkliste PRISMA-ScR mit Stand
> je Punkt, Methodentext zum Charting, Tabelle der eingeschlossenen Quellen, Update als weitere Runden,
> Leitlinien zum Nachschlagen mit „?“ auf jedem Bildschirm, geführte Vorbereitung der Registrierung nach dem
> OSF-Formular, Deutsch und Englisch für Oberfläche, Meldungen, Vorlagen, Leitlinien und Bericht.
> Noch nicht enthalten: Rückschreiben nach Zotero, signierte und notarisierte App.

## So arbeitet ein Team

Es gibt keinen Server. Jede Person hat die App und eine eigene Kopie des Reviews; Entscheidungen reisen als Dateien
(per Mail, Teams, Cloud-Ordner oder USB-Stick).

1. **Mitmachen:** Jede Person speichert in der App ihre Identitätsdatei (`.ortid`) und schickt sie der Person, die
   das Review leitet.
2. **Anlegen und einrichten:** Die Leitung legt das Review mit Titel und Review-Typ an. Danach führt der
   Einrichtungsassistent Schritt für Schritt durch Ablauf (Stationen der Vorlage weglassen, umbenennen, Gates),
   Regeln, Team (Mitglieder über deren `.ortid`), Kriterien, Teilmengen je Station, Suche und Import (RIS, BibTeX
   oder PubMed, Dubletten) und Formulare und zeigt am Ende, was noch fehlt. Jeder Schritt speichert sofort; der
   Assistent lässt sich wieder öffnen, bis die Leitung die erste Stufe öffnet.
3. **Verteilen:** Für jedes Mitglied speichert die Leitung ein Paket (`.ortpkg`). Bei einer verblindeten Stufe
   enthält das Paket nur die eigenen Stimmen der Person. Was nicht in der Datei steht, kann niemand sehen; die
   Verblindung hängt also nicht an der Oberfläche.
4. **Screenen:** Das Mitglied liest das Paket ein, screent (Tasten `i`, `e`, `m`, Ausschlussgrund mit `1` bis `9`)
   und speichert eine Rückmeldung (`.ortvotes`) mit seinen signierten Entscheidungen.
5. **Zusammenführen:** Die Leitung liest die Rückmeldungen ein, entblindet, klärt Konflikte, schließt die Stufe mit
   Snapshot und verteilt neue Pakete.

**Gemeinsamer Ordner (optional):** Statt die Dateien von Hand weiterzugeben, verknüpft jedes Mitglied im Bereich
„Austausch“ denselben Ordner eines Sync-Dienstes oder Laufwerks (Nextcloud, Seafile, Laufwerk der Hochschule).
„Abgleichen“ liest ein, was für die eigene Person neu im Ordner liegt, und legt den eigenen Stand ab: die Leitung
je Mitglied ein Paket, jede Person ihre Rückmeldung. Beim Öffnen des Reviews geschieht das von selbst. Jede Datei
(`.ortx`) ist für genau eine Person verschlüsselt, der Ordner darf also dem ganzen Team gehören, ohne dass die
Verblindung leidet. Ein neues Mitglied liest einmal seine `.ortx`-Datei aus dem Ordner ein und ist damit im Review
und mit dem Ordner verknüpft. Die Review-Datei selbst gehört nicht in den Ordner.

**Identität sichern:** Der private Schlüssel liegt nur auf dem eigenen Rechner. Unter „Einstellungen“ speichert
„Identität sichern“ eine Sicherung (`.ortkey`), verschlüsselt mit einem selbst gewählten Passwort. Auf einem Rechner
ohne Identität stellt der Startbildschirm sie daraus wieder her. Gedacht ist das zum Sichern und zum Umzug:
Gearbeitet wird immer nur auf einem Rechner zur Zeit, denn zwei Rechner, die unter derselben Identität im selben
Review schreiben, erzeugen zwei Stände, von denen das Einlesen einen abweist. Die Reviews sind nicht Teil der
Sicherung; sie kommen über ein Paket der Leitung oder den gemeinsamen Ordner. Das Passwort lässt sich nicht
zurücksetzen.

**Rückzüge prüfen:** Im Bereich „Quellen“ gleicht die Leitung die DOIs der eingeschlossenen Quellen (auf Wunsch
aller Einträge) mit Crossref ab, das auch die Daten von Retraction Watch führt. An Crossref gehen nur die DOIs.
Rückzüge, Korrekturen und Expressions of Concern erscheinen als Liste; über Rückzüge und Expressions of Concern
entscheidet die Leitung mit Begründung (bleibt eingeschlossen, in der Synthese nicht berücksichtigt, betrifft die
Quelle nicht). Die Entscheidung ist ein Vermerk: Abgeschlossene Stufen und das Flussdiagramm ändern sich nicht,
der Methodentext nennt Prüfdatum, Zahlen und Umgang, und `rueckzuege.csv` listet alle Hinweise. Einträge ohne DOI
lassen sich nicht prüfen und werden ausgewiesen. In neuen Reviews der Vorlagen Scoping, Systematic, Umbrella und
Rapid Review steht die Prüfung als Station vor dem Bericht.

**Zeitstempel:** Die Signaturen im Log belegen, wer etwas entschieden hat; die Zeitangaben stammen von den
Rechnern des Teams. Trägt die Leitung in den Einstellungen einen Zeitstempeldienst nach RFC 3161 ein (etwa den der
eigenen Einrichtung oder ihres Forschungsnetzes; die App bringt keinen mit), lässt sie den Stand des Logs dort
stempeln: von selbst nach der Registrierung, nach dem Abschluss einer Stufe mit Gate und vor einem
Reproduktionspaket, dazu jederzeit per Knopf unter „Nachweis“. An den Dienst geht nur ein Hash über das letzte
Ereignis jeder Kette. Der Zeitstempel steht als Ereignis im Log; App und `ort-verify` prüfen die Signatur des
Dienstes und rechnen den Hash nach. Ob das Zertifikat des Dienstes zu einer vertrauenswürdigen Stelle führt, prüft
die App nicht: Jeder Zeitstempel lässt sich speichern und mit
`openssl ts -verify -digest <SHA-256 des Stands> -in zeitstempel.tst -token_in -CAfile <Wurzelzertifikat>` prüfen.
Je Review lässt sich das selbsttätige Stempeln abstellen.

Beim Einlesen prüft die App jede Datei: Prüfsumme und Ed25519-Signatur jedes Ereignisses, lückenlose Ketten, die
Rolle der Person, ob die Stufe noch offen ist, und Prüfsummen über Records und Zuweisungen. Eine veränderte Datei
wird ganz abgewiesen; fachlich unzulässige Einträge, z. B. Stimmen nach dem Abschluss, einzeln mit Grund.

**Grenze:** Wer das Review leitet, hat alle Daten auf dem eigenen Rechner. Screent diese Person selbst mit, blendet
nur die Oberfläche fremde Stimmen aus, solange die Stufe verblindet ist.

## Installieren

Bis es signierte Versionen gibt: die App aus dem CI-Artefakt `lamella-macos` laden oder selbst bauen
(siehe unten). macOS blockiert eine heruntergeladene, unsignierte App beim ersten Öffnen; freigeben unter
Systemeinstellungen → Datenschutz & Sicherheit → „Dennoch öffnen“. Eine selbst gebaute App startet ohne diesen Schritt.

Daten liegen unter `~/Library/Application Support/org.openreviewtool.desktop/`: `identity.json` (Name, öffentlicher
Schlüssel) und `reviews/<id>.ortreview` (eine SQLite-Datei je Review). Der private Schlüssel liegt im
macOS-Schlüsselbund unter „open-review-tool“. Zur Sicherung genügt eine Kopie dieses Ordners; für den Schlüssel
die Schlüsselbund-Sicherung von macOS.

## Aufbau

| Pfad | Inhalt |
| --- | --- |
| `crates/ort-core/` | Fachkern ohne Oberfläche: Event-Log (`event.rs`, `store.rs`), Register der Ereignistypen (`catalog.rs`), Projektionen, Vorlagen und Ablauf (`workflow.rs`), Kriterien (`criteria.rs`), Suchen (`search.rs`), Dubletten (`duplicates.rs`), Volltexte (`fulltext.rs`), Bericht (`report.rs`), Sprachen (`i18n.rs`, Kataloge in `i18n/`), Leitlinien (`guidance.rs`), Vorbereitung der Registrierung (`registration.rs`), Bündel und Quellenart (`sources.rs`), Übereinstimmung, Import, Fachlogik (`service.rs`), Austausch (`exchange.rs`), Reproduktionspaket und seine Prüfung (`publication.rs`), Begriffsverzeichnis (`thesaurus.rs`) und Standard-Thesauri (`vocab.rs`) |
| `crates/ort-core/guidance/`, `crates/ort-core/registration/` | Leitlinien je Vorlage als Zusammenfassung mit Verweis auf das Original; Felder des Registrierungsformulars von OSF |
| `crates/ort-core/templates/` | Mitgelieferte Vorlagen: „JBI Scoping Review“, „Systematic Review“, „Umbrella Review (JBI)“, „Qualitative Evidenzsynthese (JBI)“, „Rapid Review“, „State-of-the-Art-Review“ und „Freier Ablauf“ |
| `crates/ort-core/tests/` | Tests für Log, Projektionen, Referenzwerte, Import, Austausch, Vorlagen und Gates und den Ablauf mit vier Personen |
| `crates/ort-verify/` | Prüfwerkzeug für die Kommandozeile: prüft ein Reproduktionspaket oder eine Review-Datei ohne die App |
| `app/src-tauri/` | Tauri-Hülle: Befehle für die Oberfläche, Identität und Schlüsselbund |
| `app/src/` | Oberfläche mit React und TypeScript |
| `docs/` | Anforderungsanalyse mit Stufenmodell, JBI-Anforderungen und Umsetzungsplan |
| `.github/workflows/ci.yml` | Prüft jeden Push: Formatierung, Clippy, Tests, Typprüfung, Build der Mac-App |

Technik: Rust, SQLite (eingebunden über rusqlite), Ed25519, kanonisches JSON nach RFC 8785 für die Hashes,
Tauri 2 mit der WebView von macOS, React 18.

## Wie es geprüft ist

- **Kern:** 261 Tests, dazu 9 in der App (Lesen der Zotero-Antworten, Anfrage und Antwort der KI, Link der Rückmeldung, Kennung einer OSF-Registrierung, Antworten von Crossref). Die Prüfung der Zeitstempel läuft gegen echte Zeitstempel von fünf Diensten (RSA und ECDSA). Darunter die Referenzwerte der früheren SQL-Tests (Cohen's Kappa gegen scikit-learn,
  Fleiss' Kappa am Wikipedia-Beispiel, Krippendorffs Alpha am publizierten Beispiel mit 0,743, PABAK, Prozent,
  sechs `final_decision`-Szenarien, Maybe-Regel). Die Werte erzeugt `crates/ort-core/tests/fixtures/make_agreement_fixtures.py`.
- **Austausch:** veränderte Datei, nachträglich neu gehashte Datei ohne Signatur, Außenstehende, Lücken in einer
  Kette, doppeltes Einlesen, Paket für eine andere Person, untergeschobene Records, selbst vergebene Rollen.
- **Vorlagen und Gates:** Pilot unter 75 % sperrt Titel/Abstract, eine neue Runde oder ein Übersteuern mit
  Begründung öffnet es; `liberal` und `single_verified` gegen Handrechnung; die Prüfstichprobe lässt sich aus Seed
  und ID nachrechnen; Dritt-Entscheid wird auch beim Einlesen erzwungen; derselbe Durchlauf mit allen Vorlagen, ohne dass im Test ein Schlüssel einer Station steht.
- **Kriterien und Gründe:** Volltext-Ausschluss ohne Hauptgrund oder mit unbekanntem Kürzel wird in der App und
  beim Einlesen abgewiesen, ebenso ein solcher Konsens; eine Stufe prüft gegen ihre eigene Kriterienversion;
  Filter nach Konflikt, Person und Stimmenzahl sind verblindet auch bei der Leitung gesperrt.
- **Suche und Dubletten:** Ohne Suche und mit offenen Dublettenpaaren ist der Pilot gesperrt; derselbe Artikel
  mit und ohne DOI wird vorgeschlagen, Titel mit anderer Zahl nicht; eine entschiedene Dublette fehlt in neuen
  Stufen, offene Stufen bleiben; ein Import mit unbekannter Suchversion wird beim Einlesen abgewiesen; Treffer je
  Quelle und Dublettenzahl aus dem Log stimmen auf jedem Rechner mit den Tabellen überein; Dubletten, die vor
  dem Import woanders entfernt wurden, und Treffer je Zeile der Suche stehen im Bericht.
- **Volltexte:** Die Volltext-Stufe enthält nur beschaffte Einträge, ein Nachzügler läuft allein als zweite
  Runde; die Zahlen stehen an der Station. Eine ersetzte Datei fällt an der Prüfsumme auf, eine fehlende wird
  gemeldet; nichts außerhalb des verknüpften Ordners lässt sich zuordnen, auch nicht über ein eingelesenes
  Ereignis mit `../` im Pfad. Jede Person verknüpft den Ordner an ihrem eigenen Ort; im Log steht kein
  lokaler Pfad. Status darf setzen, wer Schreibrecht hat; Zotero verknüpft nur die Leitung.
- **Bericht:** Jede Ebene des Flussdiagramms wird nachgerechnet (Eingang gleich geprüft plus nicht zugeteilt
  plus nicht beschafft; geprüft gleich eingeschlossen plus ausgeschlossen plus offen; Ausschlüsse gleich Summe
  der Gründe), vor dem Volltext, während der verblindeten Stufe, im Konflikt und nach dem Abschluss, bei der
  Leitung und bei der Person mit Leserecht. Entscheidungen einer verblindeten Stufe stehen in keiner Zahl und
  in keiner Datei. Der RIS-Export wird vom eigenen Import wieder gelesen.
- **Zitationssuche und Bündel:** Nach einem Import mit der Herkunft „Zitationssuche“ bekommt die zweite Runde
  von Titel/Abstract und Volltext nur die neuen Einträge; eine dritte Runde ohne Neues wird abgewiesen. Der
  Zweig „andere Quellen“ steht im Diagramm, und es geht weiter auf. Zwei gebündelte Einträge zählen in
  Bericht, Diagramm und Quellen-CSV als eine Quelle; aufgelöst zählen sie wieder einzeln. Bündeln und
  Quellenart darf nur die Leitung, über die App und an ihr vorbei.
- **Ablauf:** Owner, zwei Reviewer und eine Person mit Leserecht mit getrennten Dateien, nur über Pakete und
  Rückmeldungen: verblindetes Screening, Paket ohne fremde Stimmen, Entblinden, Konflikte, Konsens, Revision,
  CSV, Abschluss mit Snapshot, abgewiesene Nachzügler, Folgestufe, Bericht, Prüfung aller Ketten.
- **Reproduktionspaket:** Das Paket eines abgeschlossenen Beispiel-Reviews enthält keinen Namen und kein
  Abstract, und die Prüfung bestätigt es mit denselben Zahlen wie der Bericht. Sie bemerkt einen veränderten
  oder fehlenden Eintrag, ein verändertes Votum, ein weggelassenes letztes Ereignis einer Kette, fehlende
  Zuweisungen, eine fehlende Bestätigung und einen fremden Schlüssel. Mit einer verblindeten Stufe entsteht
  kein Paket, und in ein Review lässt es sich nicht einlesen.
- **App:** Typprüfung, Clippy und unsignierter Build auf macOS in der CI.

Nicht automatisch geprüft: die Oberfläche selbst (Tauri bietet auf macOS keinen WebDriver), große Importe
(20.000 Einträge) und der Schlüsselbund in der CI.

## Lokal entwickeln

Voraussetzungen: Xcode Command Line Tools, Rust (z. B. `brew install rustup && rustup default stable`), Node 22.

```bash
cargo test -p ort-core                       # alle Kerntests
cargo test -p ort-core --test exchange       # eine Testdatei
cargo test -p ort-core gap_in_chain          # ein einzelner Test

cd app
npm install
npm run tauri dev                            # App mit Neuladen bei Änderungen
npm run tauri build -- --bundles app         # target/release/bundle/macos/Lamella.app
```

Beispiel-Reviews in verschiedenen Ständen legt die App selbst an (Startseite, „Beispiele anlegen …“): frisch
eingerichtet, Screening läuft, Volltext und Extraktion, abgeschlossen mit Bericht, dazu eines zum Zusammenarbeiten.
Dieselben Beispiele mit eigener Identität in einem leeren Datenordner, ohne den Schlüsselbund:

```bash
cargo run -p ort-core --example demo_data -- /tmp/ort-demo "Dein Name" [de|en]
cd app && ORT_DATA_DIR=/tmp/ort-demo ORT_KEY_STORE=file npm run tauri dev
```

Eine zweite Person auf demselben Mac, z. B. zum Ausprobieren des Austauschs:

```bash
ORT_DATA_DIR=/tmp/ort-zweite ORT_KEY_STORE=file npm run tauri dev
```

`ORT_KEY_STORE=file` legt den privaten Schlüssel als `identity.key` ins Datenverzeichnis statt in den Schlüsselbund.
Nur für Entwicklung und Tests.

## Reproduktionspaket und Prüfwerkzeug

Im Tab „Bericht“ erstellt die Leitung ein Reproduktionspaket: einen Ordner für OSF, Zenodo oder ein
Hochschul-Repositorium mit dem signierten Log (`reproduktionspaket.ortpub`), den Dateien des Berichts, einem
README und `metadata.json`. Namen, Abstracts und Rohdaten der Einträge fehlen. Das Paket ist pseudonym, nicht
anonym: Die Zeitpunkte der Entscheidungen stehen im Log. Wörtliche Stellen aus Markierungen und KI-Extraktion
bleiben enthalten. Beim Erstellen bestätigt die Leitung den Stand mit dem Ereignis
`ReproductionPackageExported` (Prüfsummen über die gekürzten Einträge und die Enden aller Ketten).

Nachprüfen kann das jede Person ohne die App:

```bash
cargo run -p ort-verify -- <Ordner, .ortpub oder .ortreview> [--owner-key "<Fingerabdruck>"] \
    [--member-key "<Fingerabdruck oder .ortid>"]… [--json] [--lang de|en]
```

Rückgabe 0 heißt in Ordnung, 1 nicht bestanden, 2 Aufruf oder Datei unbrauchbar. Ohne `--owner-key` zeigt die
Prüfung nur, dass der Stand in sich stimmt; der Fingerabdruck steht im Dialog, im README des Pakets und sollte
in der Veröffentlichung oder der Registrierung genannt sein.

Das Werkzeug prüft auch eine Review-Datei (`.ortreview`), etwa für Betreuende oder ein Audit im Team. Es liest
eine Kopie und ändert die Datei nie. Dort stehen die Einträge vollständig, also rechnet es die signierte
Prüfsumme jedes Imports nach; die Bestätigung der Leitung entfällt, weil die Datei ein Arbeitsstand ist. In der
Datei eines Mitglieds fehlen während einer verblindeten Stufe die Stimmen der anderen; die Prüfung nennt solche
Stufen. Namen gibt sie nie aus.

Jedes Mitglied signiert mit einem eigenen Schlüssel. Sein Fingerabdruck steht in der App unter „Mitglieder“,
im README und in `metadata.json` des Pakets und in der Ausgabe des Werkzeugs. Wer ihn an anderer Stelle nennt
(ORCID-Profil, Veröffentlichung), lässt sich mit `--member-key` prüfen, als Fingerabdruck oder als
Identitätsdatei: Die Prüfung schlägt fehl, wenn kein Mitglied des Reviews diesen Schlüssel hat. Die CI baut
das Werkzeug für macOS, Linux und Windows.

## Abweichungen vom Umsetzungsplan

- **Betrieb:** Mac-App mit Austauschdateien statt Team-Server (Entscheidung vom 18.11.2026, siehe Anforderungsanalyse).
- **Event-Log:** je Person eine Kette für Verwaltung und je Stufe eine für Stimmen, statt einer Kette je Review.
  Grund: Pakete lassen verblindete Stimmen als ganze Ketten weg, ohne Lücken zu reißen.
- **Dubletten:** Der Import erkennt exakt gleiche Einträge (DOI oder normalisierter Titel plus Jahr). Ähnliche
  Paare schlägt die App vor; jedes entscheidet die Leitung. Die Vorschläge sind berechnet und stehen nicht im
  Log, nur die Entscheidungen. Eine spätere Version mit anderem Abgleich kann deshalb neue Paare zeigen.
  Wer schon vor dem Import in einer anderen Anwendung (etwa Zotero) Dubletten entfernt hat, trägt Anwendung
  und Anzahl im Reiter „Import“ ein. Die App hat diese Einträge nie gesehen: Die Zahl ist eine Angabe der
  Leitung, zählt im Flussdiagramm zu den identifizierten und den entfernten Einträgen und ist im Methodentext
  so benannt.
- **Suche:** Ein Import ohne Suchversion bleibt möglich. Die Vorlage „JBI Scoping Review“ verlangt nur, dass
  mindestens eine Suche festgehalten ist, nicht dass jeder Import eine nennt.
- **Volltexte:** Die Dateien liegen nie in der App und nie im Paket. Wer einen Volltext lesen will, braucht
  den Ordner (oder die Zotero-Gruppenbibliothek) auf dem eigenen Rechner. Vorschläge für Zuordnungen sind
  berechnet und stehen nicht im Log. Die DOI in einer PDF findet die App nur, wenn die Metadaten
  unkomprimiert in der Datei stehen. Volltexte aus Zotero prüft „Dateien prüfen“ nicht mit; ihre Prüfsumme
  wird beim Öffnen geprüft.
- **Markierungen im Volltext:** Beim Volltext-Screening und beim Extrahieren lässt sich Text auswählen und in
  einer von sechs Farben markieren, mit Kommentar. Die PDF bleibt unverändert; eine Markierung ist ein Ereignis
  in der Kette der Stufe (Seite, Lage in Zehntausendsteln der Seite, Text, Farbe, Kommentar, Prüfsumme der
  Datei). Solange die Stufe verblindet ist, sieht jede Person nur die eigenen, danach alle; ändern und löschen
  lässt sich nur die eigene, solange die Stufe offen ist. Eine Markierung liegt auf einer Seite: Reicht die
  Auswahl über den Seitenwechsel, zählt der Teil auf der ersten. Wird dem Eintrag eine andere Datei zugeordnet,
  bleiben die alten Markierungen in der Liste und werden nicht mehr eingezeichnet. Im Reiter „Volltexte“ sind
  Markierungen nur zu sehen. Die Farben haben keine feste Bedeutung. Markieren setzt eine Textebene voraus;
  in gescannten PDFs ohne Texterkennung gibt es nichts auszuwählen. „Zitat kopieren“ legt den markierten Text
  in die Zwischenablage. Beim Extrahieren übernimmt „In „…“ übernehmen“ den Text in das zuletzt gewählte Text-
  oder Zitatfeld; der Wert merkt sich Seite und Markierung, „S. n ↗“ neben dem Feld springt dorthin. Auch die
  Belegstellen eines KI-Vorschlags springen in den Volltext; die Stelle wird ohne Leerraum, Trennstriche und Art
  der Anführungszeichen gesucht, ohne Fund zeigt der Leser die genannte Seite.
- **Rückmeldung:** „Fehler melden“ in der Seitenleiste öffnet auf jeder Seite einen Dialog für einen Fehler oder
  einen Wunsch, wahlweise per E-Mail oder über GitHub. Die App sendet nichts selbst: Sie öffnet einen Entwurf im
  Mailprogramm oder das ausgefüllte Formular für ein neues Issue im Browser (dort ist ein GitHub-Konto nötig);
  abgeschickt wird erst dort. Angehängt werden die offene Seite ohne Kennungen und die Versionen von App und
  macOS. Im Fokusmodus ist die Seitenleiste und damit der Knopf ausgeblendet.
- **Runden:** In einer Vorlage mit festen Runden legt eine Station nichts doppelt vor: Eine weitere Runde
  bekommt nur Einträge, die in keiner früheren waren (später beschaffte Volltexte, Treffer der Zitationssuche).
  Eine Runde über dieselben Einträge zu wiederholen geht damit nicht; der Pilot zieht als Stichprobe jedes Mal
  neu. Eine Station, die aus einer anderen schöpft, nimmt die Eingeschlossenen aller Runden; für einen Eintrag
  gilt die letzte Runde, in der er entschieden ist. Im freien Ablauf bleibt alles wie bisher.
- **Zitationssuche:** Sie wird wie jede Suche festgehalten (Herkunft „Zitationssuche“) und ihr Import läuft
  durch dieselben Stationen. Das Gate der Station verlangt eine solche Suche oder einen solchen Import und
  dass kein Eintrag ohne Runde ist. Wer keine Zitationssuche macht, übersteuert das Gate mit Begründung; das
  ist die dokumentierte Grenze. Ob eine weitere Suche noch Neues bringt, entscheidet das Team.
- **Andere Quellen im Diagramm:** PRISMA 2020 führt andere Wege als eigene Spalte bis zum Einschluss. Hier
  laufen diese Einträge durch dieselben Stufen wie alle anderen; das Diagramm zeigt sie deshalb als eigenen
  Kasten, der in den Fluss mündet, und nennt in jeder Ebene, wie viele der Geprüften daher stammen. Einträge
  ohne Angabe der Herkunft zählen zu Datenbanken und Registern.
- **Bündel und Quellenart:** Ein Bündel hat einen Haupteintrag; seine Quellenart gilt für die Quelle. Ein
  Eintrag gehört zu höchstens einem Bündel: Die App weist einen zweiten Versuch ab, beim Zusammenführen
  gewinnt das spätere Bündel, und ein Bündel mit weniger als zwei Einträgen ist aufgelöst. Gebündelt werden
  kann auch ein nicht eingeschlossener Eintrag; er zählt nicht mit. Die Quellenarten kommen aus der Vorlage,
  im freien Ablauf sind sie freier Text. Vorschläge für Bündel gibt es nicht; die Liste ist nach Erstautor
  sortiert. Der RIS-Export enthält weiter alle eingeschlossenen Einträge, die Quellen-CSV die Zuordnung.
  Reviews, die vor diesem Stand angelegt wurden, haben die Gates für Zitationssuche und Bündeln nicht, weil
  ihre Vorlage im Log steht.
- **Bericht:** Eine Ebene ist eine Screening-Station mit allen Runden, im freien Ablauf jede Stufe für
  sich. Stichproben wie der Pilot stehen im Methodentext, nicht im Diagramm. Einträge in einer verblindeten
  Stufe zählen als offen. Der Bericht ist berechnet und steht nicht im Log; der Methodentext ist ein Entwurf
  ohne Namen. Die PMID steht im RIS-Export im Feld `AN`.
- **Rollenprüfung beim Einlesen:** nach dem Stand nach dem Zusammenführen, nicht zum Zeitpunkt jedes Ereignisses.
- **Gates:** Das Ergebnis wird beim Schließen einer Stufe auf dem Rechner der Leitung berechnet und als
  `GateEvaluated` festgehalten. Schließen ist auch mit nicht erfülltem Gate möglich; gesperrt wird die nächste
  Station.
- **Protokoll und Abweichungen:** Die Liste ist eine Projektion. Als Abweichung zählt jede neue Version von
  Kriterien, Suchen und Ablauf seit dem ersten Eintrag der Registrierung im Review (nicht seit dem Datum der
  Registrierung), dazu jede Formularänderung nach der Bestätigung und jedes übersteuerte Gate. Ohne Registrierung
  fehlen die ersten drei. Eine wiederholte Suche (Update) steht ebenfalls in der Liste, weil sie eine neue
  Suchversion ist. Geänderte Regeln einer einzelnen Stufe stehen nicht darin.
- **Checkliste:** Die Punkte der PRISMA-ScR stehen in eigenen Worten in der App. Der Stand je Punkt sagt nur, ob
  das Review Material dafür hergibt; ob der Bericht den Punkt erfüllt, prüft das Team. Ein eigener Haken je Punkt
  wird nicht gespeichert. Die für 2026 angekündigte neue Fassung ist nicht eingearbeitet.
- **Update:** Es gibt keinen eigenen Knopf. Ein Update ist eine neue Suchversion, ein Import dazu und je Station
  eine weitere Runde, die nur das Neue bekommt. Die Charting-Station der JBI-Vorlage gilt erst wieder als fertig,
  wenn jede eingeschlossene Quelle in einer Runde liegt. Das Flussdiagramm zählt Update und erste Suche zusammen.
- **Charting:** Jeder Wert ist ein eigenes Ereignis, geschrieben beim Verlassen des Feldes. Eine Formular-Stufe
  arbeitet immer mit der neuesten Formularversion; ein Feld behält seinen Typ über alle Versionen. Beim Einlesen
  wird geprüft, ob ein Wert zum Feld passt, nicht ob beim Abschluss alle Pflichtfelder gefüllt waren; fehlende
  Pflichtfelder hält das Gate der Station auf. Ein Abschnitt kann wiederholbar sein (je Arm, Zeitpunkt,
  Endpunkt): Sein erstes Feld ist die Bezeichnung des Eintrags (Text, Pflicht), und abgeglichen wird über diese
  Bezeichnung ohne Groß- und Kleinschreibung, nicht über die Reihenfolge. Nennt nur eine Person einen Eintrag,
  ist das eine Abweichung; die Klärung kann ihn verwerfen. Einen Eintrag entfernen schreibt `null` in seine
  Felder, ein eigenes Ereignis gibt es dafür nicht. Die breite Tabelle fasst Einträge als „Bezeichnung: Wert |
  …“ zusammen, das Langformat (`tabelle-gruppen.csv`) hat je Eintrag eine Zeile. Tabelle,
  Häufigkeiten und Export gelten wahlweise je Stufe oder über alle Runden der Station mit demselben Formular; dann
  gilt je Quelle die späteste Runde, und die Spalten folgen der neuesten Formularversion. Reviews, die vor diesem Stand mit der
  JBI-Vorlage angelegt wurden, haben für die Charting-Stationen kein Gate im Log; das Charting geht dort trotzdem.
- **Bewertung:** Mitgeliefert sind nur Gerüste der Instrumente (RoB 2 und ROBINS-I je Ergebnis, ein leeres
  JBI-Gerüst, ein allgemeines Formular): Domänen, Urteilsstufen, kurze eigene Hinweise und die Adresse des
  Originals. Signalfragen und Entscheidungsregeln gibt die App wegen der Lizenzen (CC BY-NC-ND 4.0 bzw. nur
  für die Forschung) nicht wieder; das Team bewertet mit dem Original daneben. Ein Gesamturteil errechnet die
  App nicht, es ist ein eigenes Feld. Je Studiendesign läuft eine eigene Runde mit eigenem Formular.
- **Sprachen:** Die App spricht Deutsch und Englisch (britisch). Die Sprache ist eine Einstellung der Person
  (Auswahl in den Einstellungen, sonst die Sprache des Systems) und steht nie im Log. Übersetzt wird, was
  die App selbst sagt: Oberfläche, Fehlermeldungen, Texte der mitgelieferten Vorlagen, Leitlinien,
  Registrierungsformular, Bericht. Was Menschen schreiben (Kriterien, Suchstrings, Notizen, Formularfelder, Namen
  von Stufen), bleibt, wie es geschrieben wurde. Die mitgelieferten Vorlagen stehen immer in der deutschen Fassung
  im Log und werden erst bei der Anzeige übersetzt; zwei Personen können dasselbe Review in verschiedenen Sprachen
  öffnen. Bericht und Vorbereitung der Registrierung haben eine eigene Ausgabesprache, damit ein Team deutsch
  arbeiten und englisch berichten kann. Der deutsche Text im Quelltext ist der Schlüssel; eine weitere Sprache
  braucht `crates/ort-core/i18n/<code>.json`, `app/src/i18n/<code>.ts`, je einen Ordner unter `guidance/` und
  `registration/` und je einen Eintrag in den Sprachlisten (`i18n::LANGUAGES`, `LANGUAGES` in
  `app/src/i18n/index.ts`). Fehlt ein englischer Text, schlägt im Kern ein Test fehl und in der Oberfläche die
  Typprüfung. Nicht übersetzt sind Spaltenköpfe der CSV-Dateien (englische Schlüssel) und der Projekttext selbst
  (README, Doku, Kommentare bleiben deutsch). Eine Meldung zu einem fehlgeschlagenen Import steht in der Sprache
  in der Tabelle, die beim Import galt.
- **Einstellungen:** Zwei Ebenen, beide nur auf dem eigenen Rechner und nie im Log oder in einem Paket. Das
  Programm (Zahnrad unten in der Seitenleiste oder ⌘,) hält Sprache, Erscheinungsbild, Akzentfarbe,
  Entscheidungsfarben (auch eine Palette für Farbfehlsichtigkeit), Schriftgröße, Dichte, den Aufbau der
  Screening-Seite und die Ordner, in denen Dialoge für Exporte und Pakete beginnen; es liegt als `settings.json`
  im Datenordner der App. Ein Review (Bereich „Einstellungen“) hat eine Kennfarbe und kann Ausgabesprache,
  Ordner und Screening-Aufbau überschreiben; das liegt in der Review-Datei. Wo die Reviews liegen, wird gezeigt,
  lässt sich aber nicht ändern.
- **Tastenkürzel:** Die Tasten für Include, Maybe, Exclude, das Blättern in der Liste und den Fokusmodus lassen
  sich in den Einstellungen ändern, auch als Kombination (etwa ⌥M). Die Ziffern 1 bis 9 für den Ausschlussgrund
  und Esc sind fest. Beim Tippen in einem Feld gelten nur Kürzel mit ⌃ oder ⌘.
- **KI-Vorschlag:** Auf der Screening-Seite holt „KI-Vorschlag“ (anfangs Taste A) eine Einschätzung zum offenen
  Eintrag ein. Die App fragt eine selbst eingetragene API nach dem Muster von OpenAI (`chat/completions`), etwa
  ein lokales Ollama; Adresse, Modell und Prompt stehen in den Einstellungen, der API-Schlüssel im Schlüsselbund.
  Der Prompt entsteht aus Titel, Fragestellung und Kriterien des Reviews und dem Eintrag mit Jahr (auf
  Wunsch auch Autoren und Zeitschrift); die Vorlage dazu lässt sich ändern, auch je Review. Für abweichende APIs lassen
  sich Pfad, zusätzliche Felder der Anfrage und die Stelle des Antworttexts einstellen. Ein Dialog zeigt
  Entscheidung, Grund und Begründung; übernehmen gibt die eigene Stimme ab, ablehnen lässt den Eintrag offen.
  Jeder Vorschlag steht mit Modell, Prüfsumme des Prompts und Ausgang im Log, in der Kette der Stufe: Solange
  die Stufe verblindet ist, sieht ihn niemand sonst. Ein Vorschlag zählt nie als Stimme. Die Leitung kann
  KI-Vorschläge für das ganze Review abschalten (Bereich „Einstellungen“); das steht im Log und gilt bei
  allen, sobald sie das nächste Paket eingelesen haben. Der Methodentext nennt je Station, zu wie vielen
  Einträgen Vorschläge eingeholt wurden, von wie vielen Personen, mit welchen Modellen und mit welchem
  Ausgang, und führt die Nutzung unter den Limitationen. Noch nicht gebaut: Vorschläge zum Volltext im
  Screening und für viele Einträge auf einmal.
- **KI-Vorschlag zur Extraktion:** Bei der Eingabe im Formular holt „KI-Vorschlag aus dem Volltext“ Werte für
  die Felder des Formulars. Die App liest den Text des PDFs Seite für Seite (Textebene; Scans gehen nicht,
  sehr lange Texte werden bei 400.000 Zeichen gekürzt) und schickt ihn mit den Feldern des Formulars an
  dieselbe API wie beim Screening. Der Dialog zeigt je Feld den Wert mit Belegstelle und Seite; Werte, die
  nicht zum Feld passen, fallen weg. Eingetragen wird nur, was du je Feld übernimmst, und ein eigener Wert
  wird nur ersetzt, wenn du das Feld ankreuzt. Der Dialog lässt sich schließen und später wieder öffnen, um
  die Belegstellen erst im Volltext nachzulesen. Vorschlag und übernommene Felder stehen im Log, in der Kette
  der Stufe; ein übernommener Wert gilt als Angabe der Person und geht wie jede andere in den Abgleich. Der
  Methodentext nennt Modell, Zahl der Vorschläge und der übernommenen Werte. Die Vorlage des Prompts lässt
  sich wie beim Screening ändern, im Programm und je Review; Felder, Volltext und Antwortformat gehen immer mit.
- **KI-Auswertung:** Der Bericht misst die KI-Vorschläge an den Entscheidungen der Menschen, je Station und
  Modell. Im Screening gilt die finale Entscheidung der Stufe als Referenz: Sensitivität, Spezifität und Anteil
  falscher Ausschlüsse mit 95-%-Intervall nach Wilson, Cohen's Kappa und PABAK mit Bootstrap-Intervall (fester
  Seed). Bei der Extraktion zählt er je Feld, was vorgeschlagen, übernommen und danach geändert wurde. Die Zahlen
  stehen auch bei wenigen Fällen da; das Intervall zeigt die Unsicherheit. Der Methodentext übernimmt sie,
  `ki-auswertung.csv` enthält alle Kennzahlen. Verblindete Stufen zählen nicht.
- **Fokusmodus:** Beim Screening und bei der Eingabe im Formular blendet „Fokus“ (anfangs Taste F) Seitenleiste, Liste
  und Nebensächliches aus und schaltet das Fenster in den Vollbildmodus; Esc beendet ihn.
- **Leitlinien:** Zu jeder Vorlage außer dem freien Ablauf liegt eine Zusammenfassung ihrer Leitlinie in der App
  (`crates/ort-core/guidance/<sprache>/`), in eigenen Worten, mit Quelle, Abrufdatum und Adresse je Abschnitt. Es ist keine
  wörtliche Kopie: Die Lizenzen der Originale erlauben das nicht durchgehend, und das JBI Manual ändert sich
  laufend. Maßgeblich bleibt das Original; der Verweis braucht Netz, die Zusammenfassung nicht. Das „?“ oben
  rechts zeigt die Einträge zur offenen Station oder zum offenen Bereich. Leitlinien für Systematic, Umbrella und
  qualitative Reviews kommen mit ihren Vorlagen (Meilensteine 10 und 11), weil sie vorher zu lesen sind.
- **Registrierung vorbereiten:** Die App führt durch die 65 Felder des Formulars „Generalized Systematic Review
  Registration“ von OSF (van den Akker et al. 2023) und schlägt vor, was das Review schon weiß: Titel, Team,
  Stationen und Regeln, Kriterien, Suchen, Formularfelder. Vorschläge sind eine Projektion; eigene Texte der
  Leitung stehen als `ProtocolDrafted` im Log, je Feld gilt der letzte. Die App reicht nichts ein: Die Texte
  werden kopiert oder als Markdown gespeichert. Feldnamen, Hinweise und Vorschläge erscheinen in der
  gewählten Ausgabesprache; eigene Texte bleiben, wie sie geschrieben wurden. Namen der Mitwirkenden kommen aus der lokalen Personentabelle und
  stehen nur dann im Log, wenn die Leitung sie in ein Feld schreibt.
- **Bestehende Registrierung einlesen:** „Aus OSF einlesen“ im Bereich Registrierung holt eine öffentliche
  Registrierung über die Schnittstelle von OSF (`api.osf.io`, ohne Konto; gesendet wird nur die Kennung) und
  verteilt ihre Texte auf die 65 Felder. Zugeordnet wird über den Namen des Feldes, bei gleichen Namen über die
  Seite; so passen auch ältere Fassungen des Formulars. Titel, Mitwirkende und Fachgebiete kommen aus den
  Angaben der Registrierung. Texte aus anderen Formularen (etwa „Open-Ended Registration“) bleiben ohne Feld und
  lassen sich in der Vorschau von Hand zuordnen. Übernommen wird erst nach der Vorschau, als ein
  `ProtocolDrafted`; eigene Texte bleiben, außer auf Wunsch. Auf Wunsch wird die Registrierung gleich mit Datum
  und Kennung eingetragen. Angehängte Dateien lädt die App nicht; private und gesperrte Registrierungen sind
  nicht lesbar. Kriterien, Suchen und Formular füllt das Einlesen nicht.
- **Rapid Review:** Die Vorlage folgt den Empfehlungen der Cochrane Rapid Reviews Methods Group (Garritty et al.,
  BMJ 2024) mit den vorhandenen Bausteinen. Die doppelt bewertete Stichprobe ist die Pilot-Station (Vorgabe 50
  Einträge, beim Öffnen änderbar; die Leitlinie nennt etwa 20 %). Gesperrt wird über Cohens Kappa ab 0,8, wie die
  Leitlinie als Beispiel nennt (bei mehr als zwei Personen das schwächste Paar); Maßzahl und Schwelle lassen sich
  in den Regeln des Ablaufs ändern. Danach gilt „eine Stimme mit Prüfung“, also
  strenger als reine Einzelbewertung: Eine zweite Person prüft die Ausschlüsse, alle oder eine Stichprobe. Einen
  eigenen Piloten am Volltext gibt es nicht. Das Verzerrungsrisiko wird in einer eigenen Station nach der
  Extraktion bewertet, mit Urteilen je Domäne. Eine Checkliste hat die Vorlage nicht; PRISMA 2020 gilt für
  vollständige systematische Reviews, die Abkürzungen stehen im Methodentext. Die Prüfung
  „mindestens zwei Datenbanken“ und der Peer-Review der Suche sind Hinweise in der Station, kein Gate.
- **Systematic Review:** Die Vorlage folgt dem Cochrane Handbook bis vor die Meta-Analyse: alles doppelt und
  verblindet, Pilot ab 80 % Übereinstimmung, Hauptgrund für jeden Ausschluss im Volltext, Berichte werden zu
  Studien gebündelt, Extraktion mit wiederholbaren Armen und Endpunkten, Bewertung des Verzerrungsrisikos als
  Pflichtstation. Effektmaße, Synthese und das Vertrauen in die Evidenz (GRADE) rechnet die App nicht; in der
  Checkliste nach PRISMA 2020 stehen diese Punkte als „selbst schreiben“. Das Flussdiagramm folgt PRISMA 2020
  ohne getrennte Spalte für Register und Webseiten: Andere Wege laufen als Zweig „andere Quellen“ durch dieselben
  Ebenen.
- **State-of-the-Art-Review:** Angelehnt an die sechs Schritte von Barry, Merkebu und Varpio (2022). Einen
  verbindlichen Standard gibt es nicht; die Vorlage gibt nur die Reihenfolge vor, sperrt nichts und verlangt eine
  Stimme je Eintrag. Die Begründung des Zeitraums und die Reflexion der eigenen Perspektive schreibt das Team
  selbst; der Methodentext nennt die Einzelbewertung als Limitation.
- **Eine Stimme mit Prüfung (`single_verified`):** Die Stufe ist nie verblindet, weil die zweite Person die
  Ausschlüsse sehen muss. Wer was schon bewertet hat, weiß eine Person erst nach dem nächsten Paket.
- **Gründe:** Ausschlussgründe sind die Kürzel der Ausschlusskriterien. Beim Einlesen werden sie nur in Stufen
  mit Pflichtgrund geprüft, damit ältere Logs mit frei getippten Gründen einlesbar bleiben. Nennen zwei Personen
  verschiedene Hauptgründe für denselben Ausschluss, gilt der Eintrag als ausgeschlossen. Im Bericht zählt dann
  der Grund der Klärung, ohne Klärung der Grund, der in den Kriterien zuerst steht.
- **Begriffsverzeichnis:** Schlagwörter treffen nur ganze Wörter (`*` kürzt ab); „review“ trifft „reviews“ nicht
  mehr. Standard-Thesauri liegen als lokaler Index auf dem Rechner; ins Log kommen nur übernommene Begriffe. GEMET
  lädt die App nicht selbst herunter, weil die EEA keine feste Adresse nennt; die Datei wird gewählt.
- **Reihenfolge über Personen hinweg:** nach Zeitstempel; falsch gehende Uhren können die Reihenfolge von Konsens
  oder Rollenwechseln verschieben.

## Offene Entscheidungen

- Signieren und Notarisieren (Apple Developer ID)
- Windows und Linux (mit Tauri möglich)
- Peters et al. 2022 und Pollock et al. 2023 (JBI) auswerten

## Datenschutz und Nutzungsbedingungen

Lamella hat keinen Server; die Entwicklung erhält von der App keine Daten. Was die App auf Wunsch bei anderen
Diensten abruft (KI, Crossref, OSF, Zeitstempel, Thesauri), steht in der
[Datenschutzerklärung](docs/DATENSCHUTZ.md) ([English](docs/PRIVACY.md)), die Bedingungen der Nutzung in den
[Nutzungsbedingungen](docs/NUTZUNGSBEDINGUNGEN.md) ([English](docs/TERMS.md)). Beide sind Entwürfe und noch
nicht rechtlich geprüft. Die App verweist darauf unter Einstellungen → „Über Lamella“.

## Lizenz

MIT, siehe `LICENSE`.
