# Umsetzungsplan: vollständiger Workflow mit Vorlagen je Review-Typ

Stand 19.11.2026. Dieser Plan beschreibt, wie der Ablauf aus `review-workflow.md` gebaut wird, einschließlich der
Erweiterung um andere Review-Typen. Er verfeinert die Tabelle „Arbeitspakete“ dort und ersetzt den älteren
Phasenplan in `anforderungsanalyse.md`.

Grundlage ist der Code auf dem Zweig `native-app` (Kern rund 3.400 Zeilen, Oberfläche rund 1.700). Die Größen
unten (S, M, L) sind Schätzungen im Verhältnis zueinander, keine Termine.

## Ausgangslage im Code

| Bereich | Heute | Folge für den Plan |
| --- | --- | --- |
| Ereignistypen | 12 Typen als Zeichenketten. Wer was schreiben darf, steht in drei getrennten Listen (`event::is_blindable`, `MANAGEMENT_EVENTS` und `STAGE_WRITE_EVENTS` in `exchange.rs`). Payloads werden nicht geprüft | Rund 20 neue Typen kommen dazu. Vorher braucht es ein Register an einer Stelle |
| Einlesen | `exchange::authorize` kennt nur zwei Klassen: Verwaltung (Owner, Admin) und Stufen-Ereignisse. Unbekannte Typen werden abgewiesen | Eine ältere App weist Dateien einer neueren ab. Das Dateiformat braucht eine Versionsprüfung mit klarer Meldung |
| Stufen | `StageInstanceOpened` mit `kind`, `blind`, `min_reviewers`, `maybe_as`, Umfang (`all`, `sample`, `from_stage`). Die Oberfläche leitet `kind` aus dem Umfang ab | Stufen brauchen Station, Runde, Auswahlregel und Formular |
| Entscheidung | `StageState::final_decisions` kennt nur „einstimmig ab `min_reviewers`“ | Auswahlregeln als Erweiterung an genau dieser Stelle |
| Kriterien | Freitext, zwei Schlagwortlisten, Liste von Gründen als Text | Strukturierte Kriterien mit Kürzeln; alte Versionen müssen lesbar bleiben |
| Tabellen | `CREATE TABLE IF NOT EXISTS`, keine Migrationen. Records sind über `records_sha256` festgeschrieben | Neue Angaben zu einem Eintrag (Dublette, Volltext, Quellenart, Studie) werden Ereignisse, keine Spalten |
| Oberfläche | Eine Review-Seite mit sechs Reitern, Stufenseite, Screening-Seite | Umbau auf Stationen aus der Vorlage |

## Grundsatzentscheidungen

**1. Die Vorlage steht im Log.** Mitgelieferte Vorlagen liegen als JSON in `crates/ort-core/templates/` und werden
eingebettet. Beim Anlegen wird die gewählte Vorlage vollständig in `WorkflowVersionPublished` kopiert. Ein Review
hängt damit nie von der App-Version ab, und eine geänderte Vorlage ist eine neue Version mit Begründung. Reviews
ohne dieses Ereignis laufen als „freier Ablauf“ ohne Gates weiter wie bisher.

Eine Vorlage enthält:

| Teil | Inhalt | Beispiel JBI Scoping |
| --- | --- | --- |
| `review_type`, `terms` | Typ und Begriffe der Oberfläche und des Berichts | „Quellen“, „Charting“ |
| `criteria_schema` | Elemente, denen Kriterien zugeordnet werden | Population, Concept, Context, Quellenart |
| `stations` | Geordnete Liste mit Schlüssel, Art, Voreinstellungen und Gate | siehe `review-workflow.md` |
| `rules` | Auswahlregel, Mindeststimmen, Maybe-Regel, Klärungsregel; je Regel, ob sie änderbar ist | `unanimous`, 2, änderbar |
| `forms` | Startformulare | Charting-Grundfelder |
| `report` | Checkliste, Diagrammvariante, Textbausteine | PRISMA-ScR |

**2. Ein Register für Ereignistypen** (`catalog.rs`). Je Typ: Kette (`main` oder Stufe), verblindbar ja oder nein,
nötige Rolle, Prüffunktion für den Payload mit Zugriff auf Stufe und Kriterienversion. `Store::append`,
`exchange::authorize` und der Paketfilter lesen nur noch dieses Register. Neu ist eine dritte Klasse neben
Verwaltung und Stufen-Ereignissen: Ereignisse in `main`, die auch Reviewer schreiben dürfen (Volltextstatus).

**3. Stationsarten statt fester Phasen.** Es gibt vier Arten; jede Vorlage setzt ihren Ablauf daraus zusammen.

| Art | Arbeitet auf | Stufeninstanz | Stationen |
| --- | --- | --- | --- |
| `setup` | Review | nein | Protokoll, Suche, Import und Dubletten, Volltexte beschaffen, Quellen bündeln |
| `screening` | Einträge, Stimmen ein/aus/vielleicht | ja | Pilot, Titel/Abstract, Volltext, Prüfung der Ausschlüsse |
| `form` | Quellen oder Studien, Formular mit Feldern | ja | Charting-Pilot, Charting, Bewertung |
| `report` | Projektionen | nein | Auswertung und Bericht |

Bewertung und Charting sind dieselbe Art mit verschiedenen Formularen. Damit braucht der Systematic Review kein
eigenes Bewertungsmodul.

**4. Einheit über den Einträgen ohne neue Zuweisungstabelle.** `RecordsLinkedToStudy` nennt eine Studie, ihre
Einträge und einen Haupteintrag. Formular-Stufen weisen den Haupteintrag zu; die übrigen Einträge der Studie werden
daneben angezeigt. `stage_assignment` und ihre Prüfsumme bleiben unverändert.

**5. Zahlen.** Gleitkommazahlen bleiben in Payloads verboten. Gate-Werte stehen als Zähler und Nenner, Anteile
zusätzlich in Hundertstel Prozent. Dezimalwerte aus Quellen stehen als Text, geprüft gegen ein Muster.

**6. Formularwerte bleiben einzelne Ereignisse** (entschieden am 19.11.2026). Jeder Wert ist ein
`FormValueRecorded` mit Quelle, Feld, Gruppenindex, Wert und Formularversion, in der Kette der Stufe und damit
verblindbar. Es gilt der neueste Wert je Person, Quelle und Feld. `FormEntryCompleted` meldet einen Eintrag als
fertig; erst fertige Einträge gehen in den Abgleich. Es gibt keine Entwürfe außerhalb des Logs: geschrieben wird
beim Verlassen eines Feldes, nicht bei jedem Tastendruck. Die Typen heißen `Form…` statt `Charting…` wie im
Ereigniskatalog, weil die Bewertung sie später mitnutzt.

**7. Volltexte liegen außerhalb der App** (entschieden am 19.11.2026). Quelle ist ein verknüpfter Ordner oder
Zotero. Im Log stehen nur Prüfsumme, Herkunft und relativer Pfad oder Zotero-Schlüssel. Wo der Ordner auf dem
jeweiligen Rechner liegt, ist eine lokale Einstellung und steht nicht im Log; ein geteilter Cloud-Ordner
funktioniert damit für das ganze Team. Die App zeigt Volltexte an, verändert die Dateien aber nie.

## Neue Ereignisse

| Ereignis | Kette | Schreibt | Meilenstein |
| --- | --- | --- | --- |
| `WorkflowVersionPublished` | main | Leitung | 1 |
| `GateEvaluated`, `GateOverridden` | main | Leitung | 1 |
| `CriteriaVersionPublished` (Schema 2) | main | Leitung | 2 |
| `SearchVersionPublished`, `SearchPeerReviewed` | main | Leitung | 3 |
| `DuplicatesResolved` | main | Leitung | 3 |
| `FullTextStatusSet` | main | alle mit Schreibrecht | 4 |
| `ZoteroLibraryLinked`, `ZoteroItemMapped` | main | Leitung | 4 |
| `LibraryLinked` (EndNote, Citavi, JabRef; #43) | main | Leitung | 4 |
| `FullTextHighlightAdded`, `FullTextHighlightRemoved` | Stufe, verblindbar | alle mit Schreibrecht | 4 (zweiter Schritt) |
| `RecordsLinkedToStudy`, `SourceTypeSet` | main | Leitung | 6 |
| `FormVersionPublished` | main | Leitung | 7 |
| `FormValueRecorded`, `FormEntryCompleted` | Stufe, verblindbar | alle mit Schreibrecht | 7 |
| `FormConsensusRecorded` | main | alle mit Schreibrecht, erst nach dem Entblinden | 7 |
| `ProtocolRegistered` | main | Leitung | 8 |
| `ProtocolDrafted` | main | Leitung | nach 9 |
| `ThesaurusChanged` | main | Leitung | nach 9 (#14) |

Geänderte Payloads: `ReviewCreated` bekommt `review_type`. `StageInstanceOpened` bekommt `station`, `round`,
`decision_rule`, `verify`, `reason_required`, `form_id` und `form_version`. `VoteCast` und `ConsensusRecorded`
bekommen `primary_reason`. `RecordsImported` bekommt `search_version` und `origin`.

## Meilensteine

Jeder Meilenstein endet mit grünen Kerntests, einem erweiterten Ablauftest in `flow.rs` (nur über Pakete und
Rückmeldungen) und einem Durchlauf von Hand in der App.

Zuerst wird der Scoping Review vollständig gebaut (Meilensteine 0 bis 8, entschieden am 19.11.2026). Weitere
Review-Typen folgen danach als Erweiterung (9 bis 11). Damit die Erweiterung später keinen Umbau verlangt, bleiben
Vorlagenformat, Stationsarten und Begriffe von Anfang an unverdrahtet; mehr wird für andere Typen vorher nicht
gebaut.

```mermaid
flowchart LR
  subgraph Scoping Review
    M0[0 Fundament] --> M1[1 Vorlage und Ablauf]
    M1 --> M2[2 Kriterien und Screening]
    M1 --> M3[3 Suche, Import, Dubletten]
    M2 --> M4[4 Volltext]
    M3 --> M5[5 Bericht Teil 1]
    M4 --> M5
    M5 --> M6[6 Zitationssuche, Bündeln]
    M6 --> M7[7 Formulare und Charting]
    M7 --> M8[8 Bericht Teil 2 und Update]
  end
  subgraph Erweiterung
    M8 --> M9[9 Vorlagen ohne neue Bausteine]
    M8 --> M10[10 Systematic Review]
    M10 --> M11[11 Umbrella, qualitativ]
  end
```

### 0 Fundament (M)

Keine sichtbare Änderung; schafft die Voraussetzungen.

- `catalog.rs` mit den zwölf bestehenden Typen; die drei Listen entfallen. Payload-Prüfung beim Anhängen und beim
  Einlesen.
- Migrationen in `store.rs` über `PRAGMA user_version`.
- Dateiformat Version 2. `Bundle::from_json` meldet bei höherer Version: „Diese Datei stammt aus einer neueren
  Version der App.“
- Umwandlung alter Payloads beim Lesen (`schema_version`), zuerst für die Kriterien.
- Messung: Projektionen mit 20.000 Einträgen, zwei Stimmen je Eintrag. Alles wird bei jedem Aufruf neu berechnet;
  wenn das zu langsam ist, kommt ein Zwischenspeicher je Stufe, der an den Köpfen der Ketten hängt.

Prüfung: alle 47 Tests unverändert grün; ein Ereignis mit ungültigem Payload wird beim Einlesen einzeln abgewiesen.

### 1 Vorlage und Ablauf (L)

Stand 19.11.2026: umgesetzt. Festlegungen beim Bau:

- Die Klärungsregel steht wie die Auswahlregel in `StageInstanceOpened` (`conflict_rule`), damit jede Stufe für
  sich prüfbar bleibt. Die Vorlage liefert die Vorgabe und legt fest, ob sie änderbar ist.
- Eine Station mit Gate sperrt alle späteren Stationen. Schließen einer Stufe ist auch mit nicht erfülltem Gate
  möglich; das Ergebnis steht als `GateEvaluated` im Log. Übersteuern ist ein eigener Schritt (`GateOverridden`)
  und gilt für die Runde, in der es geschrieben wurde.
- Gates von `setup`-Stationen (`criteria_published`, `min_writers`, `records_imported`) werden laufend aus dem
  Stand berechnet und nicht als Ereignis festgehalten.
- `single_verified` schließt Verblindung aus. Die Prüfmenge ergibt sich aus SHA-256 über „Seed:Eintrags-ID“.
- Stationen, die erst spätere Meilensteine bringen, stehen schon in der Vorlage, haben aber noch kein Gate. Wenn
  sie eines bekommen, ist das für bestehende Reviews eine neue Vorlagenversion.
- `StageInstanceOpened` hat Schema-Version 2; eine App vom Stand Meilenstein 0 weist solche Stufen ab.

- Vorlagenformat, Vorlage „JBI Scoping Review“ und eine zweite, minimale Vorlage „Freier Ablauf“ (eine Stimme,
  keine Gates). Die zweite Vorlage beweist, dass nichts fest verdrahtet ist, und dient bestehenden Reviews.
- `workflow.rs`: Projektion der Stationen mit Zustand (gesperrt, offen, läuft, abgeschlossen), Runden und Gates.
- Gates beim Abschluss einer Stufe: `agreement_min` (Pilot, Prozent mit der Maybe-Regel der Stufe),
  `all_decided`, `no_open_conflicts`. `open_stage` prüft das Gate der Vorstation; Übersteuern braucht einen Text.
- Auswahlregeln in `final_decisions`: `unanimous`, `liberal`, `single_verified`. Bei `single_verified` verlangt
  die Stufe eine zweite Stimme für ausgeschlossene Einträge, für alle oder für eine Stichprobe. Ob ein Eintrag in
  die Stichprobe fällt, ergibt sich aus Seed und Eintrags-ID und ist damit nachrechenbar.
- Klärungsregel „Dritt-Entscheid“: `record_consensus` und das Einlesen weisen einen Konsens von Personen mit
  eigener Stimme zu diesem Eintrag ab.
- Oberfläche: Anlegen in drei Schritten mit Review-Typ (seit #15 Anlegen mit Titel und Typ, danach der
  Einrichtungsassistent), Übersichtsseite mit Checkliste und Kennzahlen,
  Stationsleiste aus der Vorlage. Begriffe kommen aus `terms`.

Prüfung: Pilot unter 75 % sperrt Titel/Abstract; Übersteuern öffnet. `liberal` und `single_verified` gegen
Handrechnung. Derselbe Ablauftest läuft mit beiden Vorlagen.

### 2 Kriterien und Screening-Ansicht (M)

Stand 19.11.2026: umgesetzt. Festlegungen beim Bau:

- Eine Stufe zeigt und prüft die Kriterienversion, mit der sie geöffnet wurde. Eine neue Version gilt ab der
  nächsten Stufe oder Runde.
- Der Pflichtgrund gilt für `exclude`. „Maybe“ braucht keinen Grund, auch wenn die Stufe es als Ausschluss wertet.
  Neben dem Hauptgrund (`primary_reason`) bleiben weitere Gründe (`reasons`) möglich.
- Nennen zwei Personen verschiedene Hauptgründe für denselben Ausschluss, bleibt die Entscheidung „ausgeschlossen“.
  Welcher Grund im Bericht zählt, entscheidet Meilenstein 5.
- Alte Kriterienversionen: Der Freitext wird ein Kriterium ohne Kürzel; jeder alte freie Ausschlussgrund wird ein
  Ausschlusskriterium, dessen Kürzel der alte Wortlaut ist. So passen die Gründe in Stimmen alter Stufen weiter.
- Gründe werden lokal immer gegen die Kürzel geprüft, beim Einlesen nur in Stufen mit Pflichtgrund. Alte Logs mit
  frei getippten Gründen bleiben damit einlesbar.
- `reason_required` ist ein Feld von `StageInstanceOpened` (weiter Schema-Version 2) und kommt aus der Station der
  Vorlage (`fulltext`). Im freien Ablauf lässt es sich je Stufe einschalten. Ohne Ausschlusskriterium mit Kürzel
  öffnet eine solche Stufe nicht.
- Der Schlagwort-Filter meint die Schlagwörter der Kriterien, gesucht in Titel und Abstract. Gesperrt sind
  verblindet die Filter nach Konflikt, nach einer anderen Person und nach der Zahl der Stimmen.
- Eine neue Kriterienversion braucht ab der zweiten eine Änderungsnotiz.

- Kriterien Schema 2: Liste aus Kürzel, Element, Art (ein/aus), Text, Erläuterung; dazu Erläuterungsdokument und
  Schlagwörter. Alte Versionen erscheinen als ein Kriterium ohne Kürzel.
- Gründe sind Kürzel. Bei `reason_required` (Volltext) verlangen `cast_vote`, `record_consensus` und das Einlesen
  genau einen Hauptgrund aus der Kriterienversion der Stufe.
- Screening-Seite in drei Spalten: Liste mit Filtern (Entscheidung, Zahl der Stimmen, Person, Schlagwort),
  Eintrag, Kriterien mit Erläuterung. Autoren und Zeitschrift standardmäßig ausgeblendet. Tastenkürzel je Grund.
  Filter nach Person und Konflikt sind gesperrt, solange `blind_active` gilt; die Sperre sitzt im Kern.

Prüfung: Volltext-Ausschluss ohne Hauptgrund wird lokal und beim Einlesen abgewiesen.

### 3 Suche, Import, Dubletten (M)

Stand 19.11.2026: umgesetzt. Festlegungen beim Bau:

- Eine Suche steht für eine Quelle und hat Versionen (`search_id`, `version`). Die Herkunft (`database`,
  `register`, `citation`, `other`) steht an der Suche und am Import; mit Suchversion übernimmt der Import Quelle
  und Herkunft von dort. Ein Import ohne Suchversion bleibt möglich und ist in der Oberfläche so gekennzeichnet.
  `RecordsImported` ist dafür Schema-Version 2; alte Importe haben eine leere Herkunft.
- Neben dem Trefferlimit hält die Suche die Trefferzahl fest, die die Quelle meldet. Die App zeigt sie neben der
  Zahl der importierten Einträge und markiert eine Abweichung.
- `SearchPeerReviewed` nennt keinen Namen: entweder ein Mitglied oder nur den Vermerk mit der Rolle der Person.
- Beim Einlesen wird ein Import oder ein Prüfvermerk abgewiesen, der eine unbekannte Suchversion nennt.
- Kandidaten für Dubletten sind eine Projektion und stehen nicht im Log; im Log stehen nur die Entscheidungen.
  Vorgeschlagen wird ein Paar bei gleichem normalisiertem Titel (Jahr höchstens eins auseinander, Erstautor nicht
  widersprüchlich), bei gleichem Erstautor und Titelähnlichkeit ab 85 % oder bei Titelähnlichkeit ab 95 % und
  gleichem Jahr. Zwei verschiedene DOIs oder PMIDs und Titel, die sich in einer Zahl unterscheiden, schließen ein
  Paar aus. Die Schwellen sind feste Werte im Code. Eine spätere App-Version mit anderem Abgleich kann neue
  Kandidaten zeigen.
- `DuplicatesResolved` trägt 1 bis 500 Paare, jeweils „Dublette“ mit dem Eintrag, der bleibt, oder „keine“. Je
  Paar gilt die letzte Entscheidung. Eine entschiedene Dublette fehlt in jeder neuen Stufe, auch in einer
  Folgestufe; offene und geschlossene Stufen und ihre Stimmen bleiben unverändert.
- Die JBI-Vorlage hat zwei neue Gates: `search_documented` an der Station „Suche“ und `no_unresolved_duplicates`
  an „Import und Dubletten“. Beide sperren den Pilot und lassen sich mit Begründung übersteuern. Reviews, die
  ihre Vorlage schon im Log haben, behalten sie ohne diese Gates.
- `import_summary` zählt Treffer je Quelle, exakte und entschiedene Dubletten allein aus dem Log; das ist die
  Grundlage für den Kopf des Flussdiagramms in Meilenstein 5.

- `SearchVersionPublished` mit Quelle, Plattform, Suchstring, Datum, Limits, Trefferlimit, Vorgänger. Der Import
  wählt eine Suchversion und eine Herkunft (Datenbank, Register, Zitationssuche, andere).
- PubMed-Format (nbib) in `import.rs`.
- Unscharfe Dubletten: Kandidaten aus normalisiertem Titel, Jahr und erstem Autor, als Projektion. Entscheidung je
  Paar als `DuplicatesResolved` (Dublette oder keine). Der exakte Abgleich beim Import bleibt. Offene Stufen
  ändern sich nicht; neue Stufen lassen beide Arten von Dubletten weg.
- Gate `no_unresolved_duplicates` vor dem Pilot.

Prüfung: Treffer je Quelle und Dublettenzahl aus dem Log stimmen mit den Importen überein.

### 4 Volltext (L)

Stand 20.11.2026: umgesetzt, auch das Markieren. Festlegungen beim Bau:

- Die lokale Schnittstelle von Zotero (`http://127.0.0.1:23119/api`, ab Zotero 7, in den Einstellungen
  einzuschalten) ist geprüft: Sie liefert Bibliotheken, Collections, Einträge mit Anhängen und über
  `/items/<Schlüssel>/file/view/url` den Pfad der Datei, lesend und ohne Anmeldung. Das reicht. Die Abfrage
  liegt in der App (`zotero.rs`), der Abgleich im Kern.
- `FullTextStatusSet` kennt `retrieved` (Herkunft `folder` mit relativem Pfad oder `zotero` mit dem Schlüssel
  des Anhangs, dazu Prüfsumme und Größe), `unavailable` (mit Grund) und `open` (nimmt beides zurück). Es gilt
  das letzte Ereignis je Eintrag. Schreiben darf, wer Schreibrecht hat.
- Der Ort des Ordners steht in der Tabelle `meta` der Review-Datei und nie im Log. Pfade im Log sind relativ,
  ohne `..`; das prüft das Register auch beim Einlesen.
- Vorschläge sind eine Projektion wie die Dublettenkandidaten: DOI in den Metadaten der PDF, DOI im Dateinamen,
  Titel im Dateinamen (ab 85 %), zuletzt Autor und Jahr, wenn beides nur auf einen Eintrag passt. Unsichere
  Vorschläge sind in der Oberfläche nicht angehakt.
- `ZoteroItemMapped` hält die Zuordnung zum Zotero-Eintrag fest, auch wenn dort keine PDF hängt; das braucht
  später das Rückschreiben. Eine eigene Bibliothek gilt nur auf dem Rechner, der sie verknüpft hat; für Teams
  ist die Gruppenbibliothek gedacht.
- „Braucht einen Volltext“ heißt: in der letzten Runde der Station eingeschlossen, aus der die Volltext-Station
  schöpft. Verblindete Stufen zählen nicht. Ohne solche Station (freier Ablauf) zählen die Eingeschlossenen
  aller Stufen.
- Die Volltext-Station trägt in der Vorlage `requires_fulltext`. Ihre Stufe bekommt nur beschaffte Einträge und
  keinen, der schon in einer früheren Runde war. Das Gate `all_fulltext_status` steht an „Volltexte beschaffen“.
- Vorschau mit pdf.js (`pdfjs-dist`, Legacy-Build für die WebView älterer macOS-Versionen): Seiten werden erst
  gerendert, wenn sie in die Nähe des sichtbaren Ausschnitts kommen. Die Bytes liefert `fulltext_read` nach
  Prüfung der Prüfsumme. „Extern öffnen“ ist der Rückfall.
- Markieren (20.11.2026): `FullTextHighlightAdded` nennt Eintrag, eine ID der Markierung, Prüfsumme der Datei,
  Seite, Rechtecke `[x, y, Breite, Höhe]` in Zehntausendsteln der Seite (ganze Zahlen, unabhängig vom Zoom),
  Text, Farbe und Kommentar. Ein zweites Ereignis mit derselben ID von derselben Person ändert Farbe oder
  Kommentar; `FullTextHighlightRemoved` nimmt die Markierung zurück. Beide liegen in der Kette der Stufe und
  sind in Screening- und in Formular-Stufen erlaubt. Markierungen zu einer früheren Datei gelten als veraltet.
  Nicht gebaut: Markierungen über einen Seitenwechsel, Flächen ohne Text (Abbildungen, gescannte Seiten),
  Antworten auf Kommentare anderer, Übernahme des Zitats in ein Formularfeld.

- **Ordner:** Die Leitung verknüpft einen Ordner. Die App schlägt Zuordnungen vor (DOI im Dateinamen oder in den
  PDF-Metadaten, sonst Titelähnlichkeit); jede Zuordnung wird bestätigt. Auch einzelne Dateien lassen sich
  zuordnen.
- **Zotero:** `ZoteroLibraryLinked` verknüpft eine Bibliothek oder Collection über die lokale Schnittstelle von
  Zotero. `ZoteroItemMapped` ordnet Einträge über DOI oder Titel einem Zotero-Eintrag zu; dessen PDF-Anhang ist
  der Volltext. Nur lesend. Welche Zotero-Version die lokale Schnittstelle in welchem Umfang bietet, ist vor dem
  Bau zu prüfen.
- `FullTextStatusSet`: beschafft (Herkunft Ordner oder Zotero, Prüfsumme, relativer Pfad oder Zotero-Schlüssel)
  oder nicht beschaffbar (mit Grund). Weicht die Datei später von der Prüfsumme ab, meldet die App das.
- **Vorschau in der App:** Lesen mit Blättern, Zoom und Suche, neben den Entscheidungsknöpfen. Kein Bearbeiten,
  keine Formulare, kein Speichern in die Datei. Die Bytes liefert ein Rust-Befehl nach Prüfung von Pfad und
  Prüfsumme; die WebView greift nicht selbst auf Dateien zu.
- **Markieren, zweiter Schritt:** Markierungen als Ereignisse (`FullTextHighlightAdded` mit Seite, Position, Text
  und Farbe), in der Kette der Stufe und damit verblindbar. Die PDF-Datei bleibt unverändert. Dieser Schritt
  kommt erst, wenn Lesen stabil läuft, und kann hinter Meilenstein 5 rücken.
- Volltext-Stufe: Umfang `from_stage`, eingeschränkt auf beschaffte Einträge. Gate `all_fulltext_status` davor.
  Nachzügler nach einem Übersteuern laufen als weitere Runde.

Prüfung: Die Stufe enthält nur beschaffte Einträge; nicht beschaffte erscheinen in den Zahlen. Eine vertauschte
Datei wird an der Prüfsumme erkannt. Markierungen einer anderen Person fehlen im Paket, solange die Stufe
verblindet ist.

### 5 Bericht, Teil 1 (M)

Stand 19.11.2026: umgesetzt. Festlegungen beim Bau:

- Der Bericht ist eine Projektion (`report.rs`) und schreibt nichts ins Log.
- Eine Ebene des Diagramms ist eine Screening-Station mit allen Runden; für einen Eintrag gilt die letzte Runde,
  in der er zugeteilt war. Im freien Ablauf ist jede Stufe eine Ebene. Stichproben (Pilot) sind keine Ebene.
  Die Volltext-Ebene erscheint, sobald Titel/Abstract läuft, und zeigt dann, was auf die Beschaffung wartet.
- Nachträglich als Dublette entfernte Einträge zählen in keiner Ebene, nur im Kasten der Dubletten.
- Einträge in einer verblindeten Stufe zählen als offen, auch bei der Leitung.
- `Flow::check` rechnet jede Ebene nach; geht etwas nicht auf, zeigt die App das über dem Diagramm.
- Hauptgrund eines Ausschlusses: der Grund der Klärung, sonst der gemeinsame Grund der Stimmen, sonst der Grund,
  der in den Kriterien zuerst steht. Der Methodentext sagt das.
- Dateien: Diagramm (SVG), ausgeschlossene und nicht beschaffbare Volltexte (CSV), Eingeschlossene (RIS),
  Suchanhang und Methodentext (Markdown). Der Methodentext nennt je Station Regel, Personenzahl, Runden,
  Übereinstimmung mit Intervall und Klärung, dazu übersteuerte Gates und Limitationen (eine Stimme, eine Stimme
  mit Prüfung, unverblindet).
- Beides mit Meilenstein 6 erledigt: der Zweig „andere Quellen“ im Diagramm und dass eine Stufe, die aus einer
  Station mit mehreren Runden schöpft, alle Runden nimmt.

- `report.rs`: Zahlen des Flussdiagramms je Quelle und Station, Gründe je Stufe getrennt. Diagramm als SVG aus
  dem Kern, damit es testbar ist.
- Exporte: ausgeschlossene Volltexte mit Grund, Eingeschlossene als RIS, Suchanhang, Methodentext zur Auswahl
  (Regel, Personenzahl, Pilot mit Runden, Übereinstimmung, Klärung, Limitation bei abgekürzter Auswahl).

Prüfung: Jede Ebene des Diagramms geht rechnerisch auf, geprüft am Ablauftest.

**Zwischenziel:** Ein Scoping Review lässt sich von der Suche bis zum Volltext vollständig im Tool führen und
belegen. Hier lohnt ein echter Durchlauf, bevor das Charting beginnt.

### 6 Zitationssuche, Bündeln, Quellenart (S)

Stand 19.11.2026: umgesetzt. Festlegungen beim Bau:

- Die Zitationssuche ist eine Suche mit der Herkunft „Zitationssuche“ und kein eigenes Ereignis. Das Gate der
  Station verlangt eine solche Suche oder einen solchen Import und dass kein Eintrag ohne Runde ist. Ohne
  Zitationssuche übersteuert die Leitung mit Begründung.
- Stationen mit festen Runden legen nichts doppelt vor: Eine weitere Runde bekommt nur, was in keiner früheren
  war. Das gilt für jede Screening-Station einer Vorlage außer Stichproben, nicht nur für den Volltext.
- Eine Station, die aus einer anderen schöpft, nimmt die Eingeschlossenen aller Runden der Eingangsstation
  (bisher für Meilenstein 7 vorgemerkt, mit dem zweiten Durchlauf schon hier nötig).
- Zweig „andere Quellen“: eigener Kasten, der in den Fluss mündet, und je Ebene die Zahl der Geprüften aus
  anderen Quellen. Keine eigene Spalte bis zum Einschluss wie in PRISMA 2020, weil die Einträge hier dieselben
  Stufen durchlaufen.
- `RecordsLinkedToStudy`: Bündel mit ID, Bezeichnung, Einträgen und Haupteintrag; eine leere Liste löst auf.
  Ein Eintrag gehört zu höchstens einem Bündel, das spätere Ereignis gewinnt.
- `SourceTypeSet`: Quellenart für einen oder mehrere Einträge. Die Auswahl steht in der Vorlage
  (`source_types`); für eine Quelle gilt die Art des Haupteintrags. Das Gate der Station „Quellen bündeln“
  verlangt eine Quellenart für jede eingeschlossene Quelle.
- Der Bericht zählt am Ende Quellen und nennt die Einträge darin; neue Datei „eingeschlossene-quellen.csv“.
- Nicht gebaut: Vorschläge für Bündel, Offenlegen der Überschneidung bei eingeschlossenen Evidenzsynthesen.

- Import mit Herkunft „Zitationssuche“; nur neue Einträge durchlaufen die Stationen als weitere Runde. Zweig
  „andere Quellen“ im Diagramm.
- `RecordsLinkedToStudy` und `SourceTypeSet` mit einer Ansicht zum Bündeln. Zählung in Bericht und Charting je
  Studie.

Prüfung: Gebündelte Einträge zählen als eine Quelle; der zweite Durchlauf legt nichts doppelt vor.

### 7 Formulare und Charting (L)

Stand 19.11.2026: umgesetzt. Festlegungen beim Bau:

- Fünftes Ereignis `FormConfirmed` (main, Leitung): Die Bestätigung des Formulars ist das Gate des Pilots und
  steht ausdrücklich im Log. Nach der Bestätigung braucht jede neue Version eine Begründung; die Version trägt
  dann das Merkmal „nach der Bestätigung“. Die Liste der Abweichungen selbst folgt mit Meilenstein 8.
- Eine Formular-Stufe weist den Haupteintrag jeder eingeschlossenen Quelle zu und arbeitet mit der neuesten
  Formularversion; `form_version` in `StageInstanceOpened` hält nur fest, welche beim Öffnen galt. Jeder Wert
  nennt seine Version. Ein Feld behält seinen Typ; entfernte Felder verschwinden aus Tabelle und Eingabe.
- Werte: Text, ganze Zahl, Liste von Texten oder leer. Dezimalwerte sind Text mit geprüftem Muster. Verglichen
  wird in einheitlicher Form (ohne Rand, Listen sortiert).
- Doppelt (`unanimous`): Ab der Mindestzahl fertiger Personen wird je Feld verglichen. Einfach mit Prüfung
  (`single_verified`): Wer zuerst abschließt, extrahiert; eine zweite Person korrigiert über geklärte Werte und
  schließt als Prüfung ab. Die Stufe ist dann nie verblindet.
- Stand einer Quelle: offen, wartet auf Prüfung, Abweichung, Pflichtfeld leer, abgeglichen. „Nachzutragen“ ist
  eine fertige Quelle, der ein Pflichtfeld der geltenden Version fehlt.
- Gates: `form_confirmed` (Pilot), `all_extracted` und `no_open_differences` (Charting).
- Pilot: Stichprobe je Quellenart (`sample_size` der Vorlage zählt je Quellenart, Voreinstellung 2), mit Seed
  nachrechenbar. Die Zeit je Quelle misst die Oberfläche und meldet sie mit dem ersten Abschluss.
- Die Vorlage bringt ein Startformular mit (`forms`); die Leitung veröffentlicht daraus das erste Formular.
- Beim Einlesen wird geprüft: Rolle, Stufe offen, bei geklärten Werten entblindet, Wert passt zum Feld der
  genannten Version, Stimmen nicht in Formular-Stufen und umgekehrt.
- Wiederholbare Gruppen, Tabelle über alle Runden einer Station und Zitat aus der Markierung im Volltext kamen
  im Dezember 2026 dazu (Stufen 1 und 2, siehe Meilenstein 10).

- `FormVersionPublished`: Felder mit Schlüssel, Name, Beschreibung, Typ (Text, Ganzzahl, Dezimal, Auswahl,
  Mehrfachauswahl, Zitat), Pflicht, Gruppe, Analyseplan. Zweck `charting` oder `appraisal`.
- Formular-Stufe mit Verblindung wie beim Screening. Modus doppelt oder einfach mit Prüfung. Werte als
  `FormValueRecorded`, Abschluss je Eintrag als `FormEntryCompleted`.
- Abgleich nach dem Entblinden je Feld; Auflösung als `FormConsensusRecorded`.
- Pilot je Quellenart mit Zeit je Eintrag; Gate ist die Bestätigung des Formulars durch die Leitung.
- Formularänderung nach dem Pilot: Begründung Pflicht; Projektion „nachzutragen“ für fertige Einträge, denen
  neue Pflichtfelder fehlen.
- Oberfläche: Formular-Editor, Tabelle (Zeilen Quellen, Spalten Felder, Status), Eingabe neben der
  Volltext-Vorschau aus Meilenstein 4.
- Export der Tabelle und Häufigkeiten je Auswahlfeld.

Prüfung: Zwei Personen extrahieren verblindet, Abweichungen erscheinen erst nach dem Entblinden; ein nach dem
Pilot ergänztes Feld erzeugt „nachzutragen“ und einen Eintrag in der Abweichungsliste.

### 8 Bericht, Teil 2 und Update (M)

Stand 19.11.2026: umgesetzt bis auf das Rückschreiben nach Zotero, das am 18.12.2026 gestrichen wurde (#22). Festlegungen beim Bau:

- `ProtocolRegistered` (main, Leitung): Tag, Register oder Ort, Kennung, Anmerkung. Der erste Eintrag ist der
  Bezugspunkt der Abweichungsliste; ein weiterer berichtigt nur die Angaben.
- Abweichungen (`protocol.rs`, Projektion): neue Versionen von Kriterien, Suchen und Ablauf (jeweils ab
  Version 2) nach dem Bezugspunkt; unabhängig davon Formularversionen nach der Bestätigung und übersteuerte
  Gates. Jede Zeile trägt die Begründung aus dem Ereignis. Die erste Version einer Suche, die erst nach der
  Registrierung festgehalten wird, zählt nicht.
- Checkliste: Die Vorlage nennt sie in `report.checklist`; die App kennt PRISMA-ScR mit 22 Punkten in eigenen
  Worten. Stand je Punkt: liegt vor, fehlt noch, selbst schreiben, freiwillig. Berechnet, nicht gespeichert.
- Methodentext: je Formular-Station ein Abschnitt (Vorgehen, erhobene Angaben, Zahlen je Runde, geklärte
  Felder), die Registrierung im ersten Absatz, wiederholte Suchen bei „Suche und Dubletten“, Abweichungen bei
  den Limitationen.
- Tabelle der eingeschlossenen Quellen (`tabelle-quellen.csv`): je Quelle eine Zeile mit den gültigen Werten
  der letzten Formular-Station, die alle Quellen bearbeitet; für eine Quelle gilt ihre späteste Runde. Quellen
  in einer verblindeten Stufe stehen ohne Werte darin.
- Update: kein neues Ereignis. Neue Suchversion, Import, weitere Runden. Neu ist die Gate-Prüfung
  `all_sources_assigned` für Formular-Stationen; sie gilt sofort und hält die Charting-Station offen, solange
  eine eingeschlossene Quelle in keiner Runde liegt.
- Gestrichen am 18.12.2026: Rückschreiben nach Zotero. Die lokale Schnittstelle von Zotero ist nur lesend;
  Lamella liest Zotero und schreibt nicht hinein.

- `ProtocolRegistered` und Liste der Abweichungen (alles danach Versionierte).
- Checkliste PRISMA-ScR mit Status je Punkt; Methodentext zum Charting; Tabelle der eingeschlossenen Quellen.
- Update: neue Suchversion mit Vorgänger, neuer Import, weitere Runden.
- ~~Rückschreiben nach Zotero (Tags, Collections) als eigenes Paket danach.~~ Gestrichen am 18.12.2026.

**Ziel:** Der Scoping Review ist vollständig. Vor der Erweiterung steht ein echter Review von Anfang bis Ende.

## Leitlinien und Registrierung (nach Meilenstein 9)

Stand 19.11.2026: umgesetzt. Festlegungen beim Bau:

- Leitlinien liegen je Vorlage als Zusammenfassung in eigenen Worten im Kern (`guidance/*.json`), mit Quelle,
  Abrufdatum und Adresse je Abschnitt. Keine wörtliche Kopie. Ein Eintrag nennt Stationen und Bereiche; ein Test
  prüft, dass jede Station mit Stufen einen Eintrag hat.
- Das „?“ steht oben rechts auf jedem Bildschirm eines Reviews und zeigt die Einträge zur offenen Station, sonst
  zum offenen Bereich. Der Bereich „Leitlinie“ zeigt alles, auch die Leitlinien der anderen Vorlagen.
- Registrierung vorbereiten: Formular „Generalized Systematic Review Registration“ von OSF mit 65 Feldern auf
  sechs Seiten. Vorschläge aus dem Review sind eine Projektion; eigene Texte stehen als `ProtocolDrafted` im Log.
  Export als Markdown mit den Feldnamen des Registers. Die App reicht nichts ein.
- Offen: Leitlinien für Systematic, Umbrella und qualitative Reviews (mit 10 und 11); weitere Formulare
  (PROSPERO, JBI-Protokollvorlage); Vorschläge auf Englisch.

## Mehrsprachigkeit (nach Meilenstein 9)

Stand 19.11.2026: umgesetzt für Deutsch und Englisch. Festlegungen beim Bau:

- Die Sprache ist eine Einstellung der Person und steht nie im Log. Inhalte bleiben, wie sie geschrieben wurden.
- Der deutsche Text im Quelltext ist der Schlüssel; je Sprache ein Katalog im Kern und einer in der Oberfläche,
  Leitlinien und Registrierungsformular als eigene Dateien je Sprache.
- Mitgelieferte Vorlagen stehen deutsch im Log und werden bei der Anzeige übersetzt.
- Bericht und Vorbereitung der Registrierung haben eine eigene Ausgabesprache.
- Offen: Mehrzahlformen im Kern für Sprachen mit mehr als zwei Formen (der Kern bildet ganze Sätze je Fall für
  Einzahl und Mehrzahl); Übersetzung von README und Doku.

## KI-Vorschlag im Screening (nach Meilenstein 9)

Stand 19.11.2026: umgesetzt für das Screening. Festlegungen beim Bau:

- Die KI schlägt vor, ein Mensch entscheidet. Ein Vorschlag ist nie eine Stimme und zählt in keiner Auswertung.
- Die App spricht mit einer selbst eingetragenen API nach dem Muster von OpenAI. Adresse, Modell und Prompt
  sind Einstellungen dieses Rechners (der Prompt lässt sich je Review überschreiben); der API-Schlüssel liegt
  im Schlüsselbund. Der Kern baut den Prompt und liest die Antwort, gesendet wird in der App.
- Im Log stehen zwei Ereignisse in der Kette der Stufe: `AiSuggestionReceived` (Modell, Prüfsumme des Prompts,
  vorgeschlagene Entscheidung, Grund, Begründung) beim Eintreffen der Antwort und `AiSuggestionResolved`
  (übernommen oder abgelehnt). Während der Verblindung gehen sie an niemanden sonst.
- Der Prompt selbst steht nicht im Log, nur seine Prüfsumme.
- Die Leitung kann KI-Vorschläge für das Review abschalten (`AiPolicySet`, Verwaltungskette). Die App
  verweigert sie dann. Ein Vorschlag, der auf einem anderen Rechner noch vor dem Eintreffen der Abschaltung
  entstand, wird beim Einlesen nicht abgewiesen, weil sonst die Stimmen derselben Kette verloren gingen;
  der Bericht nennt ihn.
- Der Methodentext nennt je Station den Umfang der KI-Nutzung (Einträge, Personen, Modelle, Ausgang) und
  führt sie unter den Limitationen. Verblindete Stufen bleiben außen vor.
- Offen: Vorschläge zum Volltext im Screening, Vorschläge für viele Einträge auf einmal, ein vom Team
  geteilter Prompt.

## KI-Vorschlag zur Extraktion (nach Meilenstein 9)

Stand 20.11.2026: umgesetzt für Formular-Stufen. Festlegungen beim Bau:

- Die KI schlägt Werte für die Felder des Formulars vor, gelesen aus dem Volltext. Ein Vorschlag ist kein
  Wert: Er zählt in keinem Abgleich, und eingetragen wird nur, was die Person je Feld übernimmt. Ein
  übernommener Wert ist ein gewöhnliches `FormValueRecorded` und gilt als Angabe der Person.
- Den Text liest die Oberfläche mit pdf.js Seite für Seite aus dem PDF (Textebene, keine Texterkennung).
  Der Kern setzt vor jede Seite eine Marke, kürzt bei 400.000 Zeichen und meldet das; ein PDF ohne lesbaren
  Text wird abgewiesen. An die API gehen Titel und Fragestellung des Reviews, die Felder des Formulars und
  der Text des Volltexts. Zugang, Modell und Schlüssel sind dieselben wie beim Screening.
- Die Antwort wird gegen die Felder gelesen: Auswahlwerte müssen in der Auswahl stehen, Zahlen Zahlen sein.
  Was nicht passt, steht nicht im Vorschlag. Zu jedem Wert nennt die KI Belegstelle und Seite.
- Im Log stehen zwei Ereignisse in der Kette der Stufe: `AiExtractionReceived` (Modell, Prüfsumme des
  Prompts, Prüfsumme der Datei, Formularversion, je Feld Wert, Belegstelle, Seite) und
  `AiExtractionResolved` (welche Felder übernommen wurden; leer heißt verworfen). Während der Verblindung
  gehen sie an niemanden sonst. Beim Einlesen müssen die vorgeschlagenen Werte zum Formular passen.
- Die Abschaltung durch die Leitung (`AiPolicySet`) gilt auch hier. Beim Prüfen („einfach mit Prüfung“)
  gibt es keinen Vorschlag.
- Der Methodentext nennt je Formular-Station Modell, Zahl der Vorschläge, der vorgeschlagenen und der
  übernommenen Werte und führt die Nutzung unter den Limitationen.
- Der Prompt entsteht aus einer Vorlage mit den Platzhaltern `{{review}}`, `{{questions}}`, `{{source}}`,
  `{{fields}}`, `{{fulltext}}` und `{{format}}`. Eine eigene Vorlage steht in den Einstellungen dieses
  Rechners und lässt sich je Review überschreiben; fehlen Felder, Volltext oder Antwortformat, kommen sie
  ans Ende.
- Offen: gescannte PDFs. Die Belegstelle springt seit dem Ausbau der Extraktion in den Volltext.

## Extraktion ausbauen (nach Meilenstein 9)

Stand 09.12.2026, Stufen 1 bis 4 umgesetzt. Geplant in vier Stufen: Volltext und Feld verbinden mit Tabelle über alle
Runden, wiederholbare Gruppen, Bewertung des Verzerrungsrisikos, Vorlage Systematic Review.

- Stufe 1: `FormValueRecorded` trägt optional `source` (`{page, highlight?}`), die Stelle im Volltext. Eine
  Markierung lässt sich in das zuletzt gewählte Text- oder Zitatfeld übernehmen; ein übernommener KI-Wert merkt
  sich die Seite der Belegstelle. Ein Wert ohne Stelle gilt als eigene Angabe. Das Reproduktionspaket zählt Werte
  mit Stelle als wörtliche Stellen. Tabelle, Häufigkeiten und Export gibt es wahlweise über alle Runden der
  Station mit demselben Formular (späteste Runde je Quelle, Zuordnung über den Schlüssel des Feldes); die Tabelle
  im Bericht ordnet ebenso zu, so verschieben Runden mit älteren Formularversionen keine Spalten mehr.
- Stufe 2: Wiederholbare Abschnitte (`Field.repeat`, ein ganzer Abschnitt, Felder zusammenhängend, erstes Feld
  Bezeichnung als Pflicht-Text, über alle Versionen gleich). Eigene Werte tragen `group_index` 1 bis 50, die
  Nummer ist nur die eigene Zählung. Abgleich über die gefaltete Bezeichnung (`thesaurus::label_key`); eine
  doppelte Bezeichnung bei einer Person hält die Quelle als unvollständig auf. `FormConsensusRecorded` nennt bei
  wiederholbaren Feldern `instance` (Bezeichnung); ein geklärter Wert `null` auf der Bezeichnung verwirft den
  Eintrag, ein geklärter Wert auf einer neuen Bezeichnung ergänzt einen. Entfernen ist kein Ereignis, sondern
  `null` in jedes Feld des Eintrags. Ausgabe: breite Tabelle mit „Bezeichnung: Wert | …“, Langformat
  (`form_file` `long`, Berichtsdatei `tabelle-gruppen.csv`, fehlt ohne wiederholbaren Abschnitt), JSON mit
  Listen. Der KI-Vorschlag nennt Einträge unter `groups`; übernommen wird in den eigenen Eintrag gleicher
  Bezeichnung, sonst in einen neuen, und die Bezeichnung kommt mit, sobald ein Feld des Eintrags gewählt ist.
  Spec-Versionen: `FormVersionPublished`, `FormConsensusRecorded`, `AiExtractionReceived`, `AiExtractionResolved`
  auf 2 (ältere Ereignisse gelten unverändert).
- Stufe 3: Bewertung. Lizenzen geprüft: RoB 2 und ROBINS-I stehen unter CC BY-NC-ND 4.0, die JBI-Checklisten
  sind nur für die Forschung freigegeben. Entscheidung: Die App liefert nur Gerüste (`instruments/*.json`:
  allgemein, RoB 2 und ROBINS-I je Ergebnis wiederholbar, JBI als leeres Gerüst) mit Domänen, Urteilsstufen,
  kurzen eigenen Hinweisen und Quelle mit Adresse; Signalfragen und Entscheidungsregeln stehen nur im
  Original. Ein Feld kann ein Urteil sein (`judgement`: `domain` oder `overall`, nur bei Auswahl, Stufen von
  gering nach hoch, `unrated` für unklar/keine Angabe; ein Gesamturteil je Formular bzw. je Eintrag). Eine
  Station mit `form: appraisal` arbeitet mit Bewertungsformularen; mehrere nebeneinander, je Runde eines,
  und `OpenStage.source_types` (im Ereignis `source_types`) gibt einer Runde nur Quellen bestimmter
  Quellenarten. Der Bericht trennt Charting (Tabelle der Quellen) von Bewertung: Methodentext mit
  Instrumenten je Quellenart, Regeln je Runde, Domänen und Verteilung der Urteile; Dateien `bewertung.csv`
  (je Quelle, Eintrag und Domäne eine Zeile), `bewertung-ampel.svg` und `bewertung-domaenen.svg` (feste
  Farben mit Zeichen + − × ! ?, PNG über die Oberfläche). PRISMA-ScR-Punkte 12 und 16 gelten mit einer
  Bewertungsstation als belegt. Der Rapid Review hat die Station `appraisal` nach der Extraktion; das
  Startformular der Extraktion hat keinen Abschnitt zum Verzerrungsrisiko mehr.
- Stufe 4: Vorlage `systematic_review` (nach `jbi_scoping` angeboten): Cochrane Handbook ohne
  Meta-Analyse, alles doppelt und verblindet, Pilot ab 80 %, Pflichtgrund im Volltext, Zitationssuche,
  Bündeln von Berichten zu Studien mit Studiendesign als Quellenart, Extraktion mit wiederholbaren Armen
  und Endpunkten, Bewertung mit den Gerüsten aus Stufe 3. Bericht nach PRISMA 2020: Checkliste mit 27
  Punkten in eigenen Worten (Synthese, Effektmaße und Vertrauen in die Evidenz schreibt das Team) und
  Flussdiagramm im Stil `prisma_2020` (Berichte ab dem Volltext, am Ende Studien und ihre Berichte).
  Leitlinie nach Cochrane Handbook und PRISMA 2020 in eigenen Worten, deutsch und englisch.

## Suche, Dubletten und Diagramm: Nachträge (nach Meilenstein 9)

Stand 20.11.2026: umgesetzt. Festlegungen beim Bau:

- **Dubletten aus anderen Anwendungen:** Die Leitung vermerkt im Reiter „Import“ Anwendung, Anzahl und eine
  Notiz (`ExternalDuplicatesRecorded`, Hauptkette; ein späterer Vermerk mit derselben Kennung ersetzt, die
  Anzahl 0 nimmt zurück). Die Einträge hat die App nie gesehen. Im Bericht gilt: identifiziert = importiert
  plus vorher entfernt; das Diagramm nennt die Zahl je Anwendung, der Methodentext sagt, dass sie eine Angabe
  der Leitung ist. `Flow::check` rechnet mit.
- **Treffer je Zeile der Suche:** Eine Suchversion kann ihre Zeilen festhalten (Bezeichnung wie „#3“,
  Teilstring, Trefferzahl; Feld `lines` in `SearchVersionPublished`, höchstens 200). Das Endergebnis der
  ganzen Suche bleibt das Feld „Treffer gesamt“. Beides steht im Reiter „Suche“ und im Suchanhang. Zeilen
  nachtragen heißt wie jede Änderung: neue Version mit Notiz.
- **Diagramm als PNG:** Die Oberfläche zeichnet das SVG des Kerns in vierfacher Größe auf weißen Grund; die
  App prüft nur, dass es ein PNG ist, und schreibt die Datei.

## Begriffsverzeichnis: Thesaurus und Glossar (nach Meilenstein 9, #14)

Stand 08.12.2026: umgesetzt in vier Stufen (Verzeichnis, Suche im Text, Tab „Begriffe“, Hervorhebung mit
Definition in Titel, Abstract und Volltext, auch auf der Formular-Seite; Glossar als Berichtsdatei und Absatz
im Methodentext, `{{glossary}}` in beiden KI-Vorlagen, ODER-Block als Suchzeile, Begriffe in den Beispielen;
Standard-Thesauri MeSH, AGROVOC, GEMET und beliebige SKOS-Dateien). Festlegungen:

- **Ein Verzeichnis je Review im Log** (`ThesaurusChanged`, Hauptkette, Leitung): je Ereignis geänderte Begriffe
  ganz und entfernte per ID, höchstens 500; größere Änderungen teilt der Dienst. Die Projektion wendet alle
  Ereignisse in Log-Reihenfolge an, die Versionsnummer dient nur der Anzeige. Oberbegriffe, die es nicht gibt
  oder die einen Kreis schließen, übergeht sie; beim Einlesen wird nichts davon abgewiesen.
- **Nicht je Stufe fest:** Hervorhebung und Zähler nutzen immer den neuesten Stand. Eine Änderung ist keine
  neue Kriterienversion und keine Abweichung vom Protokoll.
- **Rolle aus den Kriterien:** Nennt ein Schlagwort einen Begriff beim Namen oder Synonym, zählen dessen
  Synonyme und alle Unterbegriffe mit; das nähere Schlagwort gewinnt, bei gleichem Abstand Ausschluss vor
  Einschluss. Begriffe ohne Schlagwort sind neutral (nur Glossar). Schlagwörter ohne Eintrag wirken wie bisher.
- **Suche:** ganze Wörter, ohne Groß- und Kleinschreibung und Akzente, Ligaturen gefaltet, Mehrwortbegriffe
  über Leerraum, Bindestrich, Schrägstrich und Apostroph, `*` am Ende kürzt ab, längster Treffer gewinnt.
  Eine Umsetzung im Kern (`thesaurus::Matcher`, Baum über Wörtern); die Oberfläche bekommt Stellen in
  UTF-16. Folge für alte Reviews: „review“ trifft „reviews“ nicht mehr.
- **Volltext:** Die Seite schickt ihren Text (Stücke der Textebene von pdf.js, Zeilenenden als Umbruch) an den
  Kern, der auch über Trennstriche am Zeilenende sucht; die Treffer werden über die Textebene zu Rechtecken
  einer eigenen Ebene unter den Markierungen. Die PDF bleibt unverändert, nichts davon steht im Log. Ein Klick
  zeigt die Definition, wenn an der Stelle keine Markierung liegt. Der Schalter „Schlagwörter und Begriffe
  hervorheben“ gilt für alle drei Orte.
- **Schlagwörter als Liste:** Der Kriterien-Editor schickt Listen statt Kommatext, weil Namen wie
  „Pain, Postoperative“ ein Komma enthalten.
- **Standard-Thesauri:** Ein Katalog in der App (`vocab::catalog`). MeSH lädt die App als Deskriptor-XML der
  NLM (`desc<Jahr>.gz`, erst die nächste, dann die laufende Fassung), AGROVOC als Core-Datei der FAO
  (N-Triples im ZIP, Fassung = Datum des Downloads). Für GEMET nennt die EEA keine feste Adresse (ihre Dienste
  waren beim Bau zudem gestört); die SKOS-Datei wird heruntergeladen und gewählt. Jede andere SKOS-Datei
  (RDF/XML, Turtle, N-Triples, N-Quads, TriG, auch gepackt) liest derselbe Leser, mit SKOS-XL und Definitionen
  als Knoten mit `rdf:value`. Gelesen wird in einen SQLite-Index je Thesaurus im Datenordner, nur in den
  gewählten Sprachen; er steht nie im Log. Übernommen werden Begriffe mit oder ohne Unterbegriffe (höchstens
  5.000 auf einmal, Warnung ab 500): Name in der gewählten Sprache, alle anderen Bezeichnungen als Synonyme,
  Definition (sonst Scope Note), Oberbegriffe innerhalb der Auswahl oder schon übernommene. Ein Begriff mit
  derselben Kennung oder demselben Namen wird ergänzt; eigene Namen und Definitionen bleiben. Die Quelle
  (Thesaurus, Kennung, Fassung, URI) steht am Begriff, Glossar und Methodentext nennen sie.

## KI-Auswertung (nach Meilenstein 9, #2)

Stand 09.12.2026 umgesetzt (`ai_eval.rs`). Referenz ist die finale Entscheidung der Stufe, nicht die Stimme
der Person, die den Vorschlag sah. Je Station und Modell: Sensitivität, Spezifität und Anteil falscher
Ausschlüsse mit Wilson-Intervall, Cohen's Kappa und PABAK mit Bootstrap-Intervall (fester Seed). Kennzahlen
stehen immer da, auch bei wenigen Fällen; das Intervall zeigt die Unsicherheit. Extraktion je Feld:
vorgeschlagen, übernommen, danach geändert. Ausgabe im Bericht (Gruppe „KI-Auswertung“), im Methodentext und
als `ki-auswertung.csv`; nie für eine verblindete Stufe.

## Was-wäre-wenn-Analyse der Auswahlregeln (#10)

Stand 09.12.2026 umgesetzt, als reine Projektion (`sensitivity.rs`) ohne neues Ereignis.

- Je Screening-Station (ohne Stichproben wie den Pilot, je Eintrag die letzte Runde) für Einträge mit finaler
  Entscheidung und mindestens zwei Stimmen: was vier Lesarten derselben Stimmen entschieden hätten. Liberal (ein
  Einschluss genügt), alle müssen einschließen (jeder Konflikt ein Ausschluss), nur die erste Stimme, nur die
  zweite Stimme. Je Lesart: zusätzlich eingeschlossen, zusätzlich ausgeschlossen.
- Konfliktlösung: Zahl der uneinigen Stimmen, entschieden zum Einschluss oder Ausschluss, nach Weg (Diskussion,
  dritte Person, Leitung, Regel der Stufe).
- Ausgabe: Gruppe im Bericht, `sensitivitaet.csv` mit einer Zeile je Eintrag, Absatz je Station im Methodentext.
  Nie für eine verblindete Stufe.
- Entschieden zur Frage der Folgestufen: Es wird nichts fortgeschrieben. Ein Eintrag, der unter einer anderen
  Regel weitergekommen wäre, hat dort keine Stimmen. Belastbar ist nur die andere Richtung, und die steht da:
  wie viele der Einträge, die eine Lesart ausgeschlossen hätte, am Ende des Reviews eingeschlossen sind.
- Entschieden zur Schätzung übersehener Einträge: Die App leitet keine ab. Die Stimmen sagen nichts über
  Einträge, die alle ausgeschlossen haben; der Methodentext sagt das ausdrücklich.
- „Erste“ und „zweite“ Stimme folgen der Reihenfolge der Stimmen je Eintrag, nicht einer festen Person.

## Gemeinsamer Ordner (#7)

Stand 09.12.2026 umgesetzt (`sealed.rs`, `shared.rs`), ohne neues Ereignis; `merge` und `authorize` sind unverändert.

- Jedes Mitglied verknüpft optional denselben Ordner mit dem Review (`ProjectSettings.shared_dir`, nur auf diesem
  Rechner). Ein Abgleich liest erst, was für die eigene Person neu im Ordner liegt, und legt dann den eigenen Stand
  ab: wer leitet, je Mitglied ein Paket; jede Person ihre Rückmeldung an alle, die leiten. Er läuft beim Öffnen des
  Reviews und per Knopf „Abgleichen“.
- Entschieden zur Verblindung: Verschlüsselung je Empfänger, keine Unterordner mit Rechten. Jede Datei ist eine
  „Sealed Box“ (X25519 mit Einmalschlüssel des Absenders, XSalsa20-Poly1305, Bibliothek `crypto_box`) für genau eine
  Person. Ihr Schlüssel wird aus dem Ed25519-Schlüssel abgeleitet, den das Log schon kennt; die Identitätsdatei
  bleibt, wie sie ist. Die Bibliothek rät allgemein davon ab, einen Schlüssel für Signatur und Schlüsseltausch zu
  nutzen; hier ist es eine bewusste Abwägung, damit niemand eine neue Identitätsdatei verteilen muss. Wer eine Datei
  geschrieben hat, belegt wie bisher die Signatur jedes Ereignisses, nicht die Verschlüsselung.
- Entschieden zu den Dateinamen: eine Datei je Absender, Empfängerin und Art,
  `<Review>.<von>.<an>.<pkg|votes>.ortx`, nur mit pseudonymen IDs. Auch der lesbare Umschlag nennt keinen Namen.
- Entschieden zu halb geschriebenen Dateien: Geschrieben wird unter anderem Namen und dann umbenannt. Beim Lesen
  fällt eine unvollständige Datei an der Verschlüsselung sicher auf; sie wird als „noch nicht lesbar“ gemeldet und
  beim nächsten Abgleich wieder versucht.
- Entschieden zum Aufräumen: Es gibt nichts aufzuräumen. Jede Datei wird durch den neuesten Stand ersetzt, und nur,
  wenn er sich geändert hat. Eigene Dateien an Personen, die sie nicht mehr bekommen, entfernt der Abgleich; fremde
  Dateien fasst er nie an.
- Ein neues Mitglied liest seine `.ortx`-Datei über „Datei einlesen“ ein; der Ordner ist damit verknüpft. Den
  öffentlichen Schlüssel der Person braucht die Leitung vorher wie bisher über die `.ortid`.
- Grenzen: Die Umgebung des Ordners (wer hat wann was abgelegt, Größe der Dateien) bleibt für alle im Ordner
  sichtbar. Ein Mitglied, das den Ordner nicht verknüpft, tauscht weiter von Hand aus; beides lässt sich mischen.

## Sicherung der Identität

Stand 09.12.2026 umgesetzt (`backup.rs`), ohne Ereignis und ohne Änderung am Log.

- „Identität sichern“ in den Einstellungen schreibt eine Datei `.ortkey` mit ID, Name, öffentlichem Schlüssel und
  dem privaten Schlüssel, verschlüsselt mit einem Passwort (Argon2id mit 64 MiB und drei Durchläufen, dann
  XSalsa20-Poly1305). Der lesbare Teil ist an die Verschlüsselung gebunden: Wer dort ID oder Schlüssel austauscht,
  bekommt die Datei nicht mehr auf. Das Passwort wird nirgends gespeichert.
- Der Startbildschirm eines Rechners ohne Identität bietet „aus einer Sicherung wiederherstellen“. Eine vorhandene
  Identität wird nie ersetzt.
- Entschieden zum Zweck: sichern und umziehen, nicht gleichzeitig auf mehreren Rechnern arbeiten. Die Ketten je
  Person und Review sind fortlaufend nummeriert; zwei Rechner, die gleichzeitig schreiben, erzeugen eine Gabelung,
  die das Einlesen abweist. Die App erklärt das beim Sichern und beim Wiederherstellen, erkennt es aber nicht
  vorab. Eigene Ketten je Gerät wären eine Änderung am Format des Logs und sind nicht geplant.
- Entschieden zum Umfang: nur die Identität. Die Review-Dateien kommen über ein Paket der Leitung oder den
  gemeinsamen Ordner. Offen bleibt damit: Die Review-Datei der Leitung ist ihr vollständiger Stand und liegt nur
  auf ihrem Rechner; eigene, noch nicht zurückgegebene Entscheidungen eines Mitglieds gehen mit dem Rechner verloren.
- Der API-Schlüssel der KI ist nicht Teil der Sicherung.

## Zurückgezogene Studien erkennen (#8)

Stand 09.12.2026 umgesetzt (`retractions.rs`, in der App `crossref.rs` und `Retractions.tsx`).

- **Quelle:** Crossref, Feld `updated-by` eines Werks. Dort stehen die Hinweise der Verlage und die Daten von
  Retraction Watch. Abgefragt werden je Anfrage bis zu 40 DOIs; an Crossref gehen nur die DOIs, ohne Konto und
  ohne Kontaktangabe. Schlägt eine Anfrage fehl, gilt die ganze Prüfung nicht.
- **Umfang:** die Einträge der eingeschlossenen Quellen samt aller Einträge eines Bündels, auf Wunsch alle
  Einträge mit DOI.
- **Ohne DOI:** kein Abgleich über Titel und Jahr. Die Einträge werden gezählt und aufgelistet. DOIs, die
  Crossref nicht kennt (etwa von DataCite), gelten als geprüft und werden gezählt.
- **Ereignisse:** `RetractionCheckRecorded` hält je Prüfung fest, was gefragt war und was Crossref führte;
  `RetractionReviewed` die Entscheidung der Leitung über einen Hinweis (`kept`, `set_aside`, `mismatch`) mit
  Begründung. Beide stehen in der Hauptkette und sind der Leitung vorbehalten. Hinweise aus allen Prüfungen
  zählen zusammen; was eine Prüfung einmal fand, verschwindet nicht wieder.
- **Entscheidung:** ein Vermerk. Abgeschlossene Stufen, Entscheidungen und das Flussdiagramm ändern sich nicht.
  Eine Entscheidung verlangen Rückzug, Teilrückzug, Rücknahme, Entfernung und Expression of Concern; Korrekturen,
  Errata und Nachträge sind aufgeführt, sperren aber nichts.
- **Gate:** Weil die Berichtsstation die letzte ist und selbst kein Gate hat, steht die Prüfung als eigene
  Station „Rückzüge prüfen“ (Werkzeug `retractions`, Prüfung `no_unreviewed_retractions`) vor dem Bericht, in
  neuen Reviews der Vorlagen Scoping, Systematic, Umbrella und Rapid Review. Sie ist erfüllt, wenn jeder Eintrag
  der eingeschlossenen Quellen mit DOI von einer Prüfung erfasst und über jeden schwerwiegenden Hinweis
  entschieden ist. Kommt eine Quelle hinzu (Update), öffnet sie sich wieder. Bestehende Reviews bleiben, wie sie
  sind; die Gruppe im Bereich „Quellen“ steht ihnen trotzdem offen.
- **Bericht:** Abschnitt „Rückzüge und Korrekturen“ im Methodentext (Prüfdatum, Zahlen, Umgang je Hinweis) und
  die Datei `rueckzuege.csv`.
- Offen: eine regelmäßige Prüfung ohne Knopfdruck, andere Quellen als Crossref (PubMed, DataCite) und ein
  Hinweis schon beim Screening.

## Log-Stand mit unabhängigem Zeitstempel (#9)

Stand 09.12.2026 umgesetzt (`tsp.rs`, `timestamp.rs`, in der App `timestamp.rs` und `Timestamps.tsx`). Die offenen
Fragen des Issues sind so entschieden:

- **Verfahren:** nur RFC 3161. Eine Verankerung in der Bitcoin-Blockchain (OpenTimestamps) ist nicht umgesetzt:
  Die Bestätigung käme erst nach 10 bis 60 Minuten und wäre im Hochschulkontext schwerer zu vermitteln.
- **Dienst:** Die App bringt keinen mit. Die Leitung trägt die Adresse in den Einstellungen des Programms ein.
  Getestet ist die Prüfung mit echten Zeitstempeln von DFN, DigiCert, Sectigo, Microsoft und dem belgischen
  Staatsdienst. Im Log steht nur der Rechnername des Dienstes, nie die Adresse mit Pfad oder Zugangsdaten.
- **Was wird gestempelt:** der zusammengeführte Stand der Leitung. Der Hash ist die SHA-256-Prüfsumme über das
  letzte Ereignis jeder Kette (Person, Kette, Nummer, Hash), dieselbe Rechnung wie bei der Bestätigung des
  Reproduktionspakets. Ein Zeitstempel deckt nur, was die Leitung bis dahin eingelesen hat.
- **Wann:** von selbst nach `ProtocolRegistered` und nach jedem `GateEvaluated` (Abschluss einer Stufe mit Gate),
  dazu vor einem Reproduktionspaket, wenn seit dem letzten Zeitstempel etwas dazukam; je Review abschaltbar
  (Einstellung dieses Rechners). Der Bericht ist eine Projektion ohne Ereignis; an seine Stelle tritt das
  Reproduktionspaket. Dort steht der Zeitstempel vor der Bestätigung der Leitung, damit das Paket ihn enthält.
  Ohne Netz geht die Arbeit weiter: Der Meilenstein bleibt offen und wird beim Öffnen von „Nachweis“ oder beim
  nächsten Meilenstein nachgeholt. Dazu der Knopf „Jetzt stempeln“.
- **Ereignis:** `LogStateTimestamped` (Hauptkette, nur Leitung) mit Kettenköpfen, Prüfsumme, Name des Dienstes,
  Zeit und dem Zeitstempel selbst. Beim Festhalten prüft der Kern Signatur, Hash und die Zufallszahl der
  Anfrage. Das Register prüft beim Einlesen nur Form und Prüfsumme der Kettenköpfe, damit eine spätere Version
  der Prüfung keine Kette abreißen lässt; ob die Signatur stimmt, zeigen Projektion und Prüfwerkzeug.
- **Prüfung:** Signatur des Dienstes (RSA PKCS #1 v1.5, ECDSA P-256 und P-384; SHA-256, -384, -512), Bindung des
  Zertifikats an die Signatur (`signingCertificate`), Gültigkeit des Zertifikats zum Zeitpunkt, Hash über die
  Kettenköpfe und ob die genannten Ereignisse so im Log stehen. In der Datei eines Mitglieds fehlen verblindete
  Ketten; sie zählen als nicht nachgerechnet. `ort-verify` nennt Zeit, Dienst, Zertifikat und was belegt ist.
- **Grenze:** Die App prüft nicht, ob das Zertifikat zu einer vertrauenswürdigen Stelle führt und ob es
  widerrufen wurde; sie führt keine Liste solcher Stellen. Dafür lässt sich jeder Zeitstempel als Datei speichern
  und mit `openssl ts -verify` prüfen. Ein Zeitstempel belegt, dass Ereignisse spätestens zu einem Zeitpunkt
  vorlagen, nicht, in welcher Reihenfolge Ketten verschiedener Personen entstanden.
- Offen: OpenTimestamps als zweiter Weg, eine mitgelieferte Liste von Wurzelzertifikaten, Zeitstempel für den
  eigenen Stand eines Mitglieds.

## Prüfwerkzeug für Review-Dateien (#3)

Stand 09.12.2026 umgesetzt. Die beiden offenen Fragen des Issues sind so entschieden:

- **Was wird geprüft:** beides. Das Reproduktionspaket bleibt die Form zum Veröffentlichen (ohne Namen und
  Abstracts, mit Bestätigung der Leitung). Dazu prüft `ort-verify` jetzt auch eine `.ortreview`-Datei, für
  Betreuende oder ein Audit im Team. Es liest eine Kopie in einem eigenen Ordner, die Datei selbst bleibt
  unverändert, auch ihr Schema. Die Tabelle `person` wird nicht gelesen, Namen erscheinen nie in der Ausgabe.
- Bei der Review-Datei wird die signierte Prüfsumme jedes Imports über die vollen Einträge nachgerechnet. Die
  Bestätigung der Leitung entfällt, weil die Datei ein Arbeitsstand ist. Verblindete Stufen nennt die Prüfung;
  in der Datei eines Mitglieds fehlen dann die Stimmen der anderen als ganze Ketten.
- **Schlüssel der Mitglieder:** Die Prüfung listet jedes Mitglied mit ID, Rolle, Zahl der Ereignisse und
  Fingerabdruck des Schlüssels. Wer den eigenen Fingerabdruck außerhalb nennt (ORCID-Profil, Veröffentlichung,
  Registrierung), lässt sich mit `--member-key` prüfen, als Fingerabdruck oder Identitätsdatei. Der
  Fingerabdruck steht in der App unter „Mitglieder“, im README und in `metadata.json` des Pakets.
- Die CI baut das Werkzeug für macOS, Linux und Windows.
- Offen: ein Veröffentlichen der Binärdateien als Release (Signieren und Notarisieren für macOS seit
  10.12.2026 eingerichtet, #6) und ein
  unabhängiger Zeitstempel für den Stand (#9).

## Einrichtungsassistent (nach Meilenstein 9, #15)

Stand 09.12.2026 umgesetzt. Anlegen fragt nur Titel und Review-Typ; danach führt ein Assistent durch Ablauf,
Regeln, Team, Kriterien, Teilmengen, Suche und Import und Formulare und zeigt am Ende den Stand.

- Ablauf auf Basis der Vorlage: Stationen weglassen (nicht mit Stufen, nicht wenn eine spätere darauf aufbaut),
  umbenennen und ihr Gate ändern. Jede Änderung ist eine neue Version im Log (`Review::adjust_stations`).
- Teilmengen als Vorgabe je Station (`Station.subsets`, `Review::plan_subsets`): Beim Öffnen einer Runde, die
  keine Stichprobe ist, entstehen daraus die gewöhnlichen `SubsetsDefined` und `SubsetsAssigned`. Kein neues
  Ereignis.
- Jeder Schritt speichert sofort, wie die Bereiche des Reviews. Der Assistent lässt sich wieder öffnen, solange
  keine Stufe geöffnet ist (`Review::setup`, Projektion mit dem Stand je Schritt).
- Offen: eigene Abläufe als wiederverwendbare Vorlagendatei, neue Stationen aus Bausteinen.

## Erweiterung um weitere Review-Typen

### 9 Vorlagen ohne neue Bausteine (S)

Stand 19.11.2026: umgesetzt. Gelesen wurden die aktualisierten Empfehlungen der Cochrane Rapid Reviews Methods
Group (Garritty et al., BMJ 2024;384:e076335) und der Sechs-Schritte-Ansatz für State-of-the-Art-Reviews (Barry,
Merkebu, Varpio, Perspect Med Educ 2022). Festlegungen beim Bau:

- Beide Vorlagen sind je eine JSON-Datei und ein Eintrag in `BUILTIN`. Am Kern ändert sich sonst nichts; der
  Ablauftest (`walk`) läuft mit allen vier Vorlagen.
- Rapid Review: Kriterien nach PICO mit eigenem Element für Einschränkungen (Empfehlung 3), Begriff „Studien“.
  Pilot und doppelte Bewertung einer Stichprobe in einer Station (Empfehlungen 8 und 9), `unanimous` fest,
  verblindet, Gate zunächst 80 % Übereinstimmung, seit #4 Cohens Kappa ab 0,8, wie die Leitlinie als Beispiel
  nennt. Das Gate `agreement_min` kennt Prozent, Krippendorffs Alpha, Cohens und Fleiss’ Kappa und PABAK,
  wahlweise mit der unteren Grenze des 95-%-Bootstrap-Intervalls; Maßzahl und Schwelle stehen in der
  Regel-Tabelle. Danach `single_verified` in Titel/Abstract und Volltext; die Leitung kann beim Öffnen
  zwei unabhängige Stimmen wählen. Extraktion: Pilot doppelt, danach eine Person mit Prüfung (Empfehlungen 11 und
  12). Verzerrungsrisiko als Felder des Extraktionsformulars, geprüft von der zweiten Person (Empfehlung 16).
- Was die Leitlinie nennt und die Vorlage nur als Hinweis führt: mindestens zwei Datenbanken, PRESS, Pilot am
  Volltext. Nicht abgebildet: GRADE, Einbindung der Nutzenden.
- Keine Zitationssuche als Station (Empfehlung 7: ergänzende Suchen nur begründet). Damit spätere Importe nicht
  liegen bleiben, prüft die Station „Studien bündeln“ `all_records_assigned`.
- Keine Checkliste: PRISMA 2020 (seit Meilenstein 10 in der Vorlage Systematic Review) setzt einen vollständigen
  systematischen Review voraus; die Abkürzungen stehen im Methodentext.
- State of the Art: Elemente Thema und Feld, Zeitraum, Quellenart. Stationen in fester Reihenfolge, aber ohne
  Gate; eine Stimme, nicht verblindet. Formular „Auswertung“ mit Einordnung zum Zeitraum, Beitrag, Annahmen,
  Wendepunkt, Verhältnis zur eigenen Deutung.
- Die Limitation bei abgekürzter Auswahl und Extraktion stand schon im Methodentext (Meilensteine 5 und 8).

- „Rapid Review“ (Auswahlregel `liberal` oder `single_verified`, Limitation im Methodentext) und „State of the
  Art“ (eine Stimme, keine Gates). Voraussetzung: Leitlinie gelesen.

Prüfung: Ein Review je Vorlage läuft im Ablauftest ohne Änderung am Kern durch.

### 10 Systematic Review (L)

Stand 09.12.2026 umgesetzt (siehe „Extraktion ausbauen“), offen ist nur die Frage nach einem RevMan-Format. Die
Prüfung deckt `entries_of_repeatable_sections_match_by_their_label` ab: „12,50“ und „-0.250“ stehen nach Abgabe,
Einlesen und Paket zeichengleich in JSON und Langformat, auch bei der Person, die das Paket bekommt.

- Vorlage mit PICO, `unanimous` nicht abwählbar, Bewertung als Pflichtstation, PRISMA 2020, Begriff „Studien“.
- Bewertungsformulare mit Urteil und Begründung je Domäne. Lizenz der Instrumente (RoB 2, ROBINS-I) vor dem
  Mitliefern prüfen; notfalls nur die Struktur mitliefern.
- Wiederholbare Gruppen im Formular (Arm, Zeitpunkt, Endpunkt) mit Dezimalwerten als Text.
- Export im Langformat als CSV. Ob ein RevMan-Format sinnvoll ist, ist offen.

Prüfung: Dezimalwerte überstehen Abgabe, Paket, Einlesen und Export zeichengleich.

### 11 Umbrella und qualitative Reviews (M)

- Umbrella: Quellenart Review, Bewertung der Reviews, Matrix der sich überschneidenden Primärstudien.
- Qualitativ: Feldtyp Befund mit Belegzitat, passende Bewertungsformulare.

Stand 09.12.2026 umgesetzt. Festlegungen beim Bau:

- **Vorlagen:** „Umbrella Review (JBI)“ (`umbrella_review`, Begriff „Reviews“) und „Qualitative
  Evidenzsynthese (JBI)“ (`qualitative_review`, Begriff „Studien“, Kriterien nach PICo) nach dem JBI Manual:
  Auswahl, Bewertung und Extraktion doppelt und verblindet, Pilot mit 75 %, Extraktionspilot je Art. Das JBI
  Manual nennt für beide keine Berichtsleitlinie; die App wählt PRIOR (Gates et al. 2022, 27 Punkte) für das
  Umbrella Review und ENTREQ (Tong et al. 2012, 21 Punkte), beide als eigene Kurzfassung mit Status je Punkt.
- **Überschneidung:** Ein wiederholbarer Abschnitt, dessen Bezeichnungsfeld `overlap` trägt, hält die
  Primärstudien je Review (höchstens einer je Formular). Aus den abgeglichenen Einträgen der letzten
  Extraktionsstation entstehen Zitationsmatrix (`ueberschneidung.csv`), CCA je Paar als Dreieck
  (`ueberschneidung.svg`) und die CCA insgesamt nach Pieper et al. (2014) mit Stufe im Methodentext
  (`synthesis.rs`, nur Projektion). Gleich ist eine Studie, wenn ihre Bezeichnung nach Groß- und
  Kleinschreibung und Leerraum gleich ist; die Vorlage bittet um dieselbe Schreibweise.
- **Befunde:** Feldtyp `finding` mit Befund, Belegzitat, Seite und Glaubwürdigkeit nach JBI (eindeutig,
  glaubwürdig, nicht gestützt; im Wert als Schlüssel, in Ausgaben als U/C/NS). Abgleich, Export und
  KI-Extraktion wie bei anderen Feldern; eine Markierung im Volltext geht ins Belegzitat. Liste aller
  abgeglichenen Befunde in `befunde.csv` und Zählung je Stufe im Methodentext. Kategorien, synthetisierte
  Befunde und ConQual bleiben außerhalb der App.
- **Bewertung:** Gerüste für AMSTAR 2 und ROBIS (Reviews) und die JBI-Checkliste für qualitative Forschung,
  wie bei RoB 2 nur Struktur mit eigenen Kurzthemen; Wortlaut und Entscheidungsregeln stehen im Original.

## Quer durch alle Meilensteine

- **Austausch:** Jedes neue Ereignis bekommt in `exchange.rs`-Tests drei Fälle: richtige Rolle, falsche Rolle,
  geschlossene oder verblindete Stufe.
- **Oberfläche:** Regeln liegen im Kern; die Oberfläche zeigt nur an. Für die Vorschau im Browser wird
  `dev/mock.ts` je Meilenstein mitgezogen.
- **Sprache:** Alle Texte deutsch. Begriffe, die vom Review-Typ abhängen, kommen aus der Vorlage und stehen nicht
  im Code.
- **Doku:** README und CLAUDE.md je Meilenstein nachziehen, vor allem die Liste der Ereignisse und Ketten.

## Risiken

| Risiko | Gegenmaßnahme |
| --- | --- |
| Neue Ereignisse brechen den Austausch mit älteren App-Versionen | Versionsprüfung in Meilenstein 0; innerhalb eines Teams dieselbe Version verlangen und in der Datei vermerken |
| Projektionen werden mit einem Ereignis je Formularwert zu langsam | Messung in 0, Zwischenspeicher je Stufe als vorbereitete Option |
| Vorlagenformat erweist sich mit dem Systematic Review als zu eng | Zweite Vorlage schon in 1; vor 10 die Vorlage auf Papier gegen MECIR prüfen |
| Regeln werden erst nach dem Zusammenführen geprüft (bekannte Grenze) | Bleibt; Gates und Übersteuern stehen dafür ausdrücklich im Log |
| Die lokale Zotero-Schnittstelle bietet weniger als angenommen | Vor Meilenstein 4 prüfen; der Ordner-Weg hängt nicht davon ab und kommt zuerst |
| Die PDF-Vorschau in der WebView von macOS ist bei großen Dateien träge | Seiten einzeln laden; als Rückfall im Standardprogramm öffnen |
| Leitlinien außer JBI Kapitel 10 sind nicht ausgewertet | Lesen ist Eingangsbedingung für 9, 10 und 11 |
| Die Oberfläche hat keine automatischen Tests | Logik im Kern halten; Durchlauf von Hand je Meilenstein als fester Schritt |

## Entschieden und offen

Entschieden am 19.11.2026:

- Formularwerte sind einzelne Ereignisse im Log; keine Entwürfe daneben.
- Volltexte kommen aus einem Ordner oder aus Zotero; die App zeigt sie an, zum Lesen und in einem zweiten Schritt
  zum Markieren.
- Erst der Scoping Review vollständig, dann weitere Review-Typen.
- Bestehende Reviews bleiben im freien Ablauf.
- Markierungen im Volltext sind verblindbar und liegen in der Kette der Stufe.
