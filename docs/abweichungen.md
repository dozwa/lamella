# Abweichungen vom Umsetzungsplan und offene Entscheidungen

Was anders gebaut wurde, als `umsetzungsplan.md` und `anforderungsanalyse.md` es vorsahen, und was noch zu entscheiden ist.

## Abweichungen

- **Betrieb:** Mac-App mit Austauschdateien statt Team-Server (Entscheidung vom 18.11.2026, siehe Anforderungsanalyse).
- **Event-Log:** je Person eine Kette für Verwaltung und je Stufe eine für Stimmen, statt einer Kette je Review.
  Grund: Pakete lassen verblindete Stimmen als ganze Ketten weg, ohne Lücken zu reißen.
- **Dubletten:** Der Import erkennt exakt gleiche Einträge (DOI oder normalisierter Titel plus Jahr). Ähnliche
  Paare schlägt die App vor; jedes entscheidet die Leitung. Die Vorschläge sind berechnet und stehen nicht im
  Log, nur die Entscheidungen und die Regeln (`DuplicateRulesSet`: Voreinstellung, Schwellen, Felder,
  Verfahrensversion). Der Abgleich folgt ASySD (Hair et al. 2023) über mehrere Felder mit Jaro-Winkler, ist
  aber eine eigene Umsetzung mit eigenen Regeln, gemessen an dessen fünf Datensätzen (`docs/pruefung.md`);
  „sicher“ heißt nur, dass die Leitung solche Paare gesammelt bestätigen kann, entfernt wird nie ohne ihre
  Entscheidung. Der exakte Abgleich beim Import legt seit Dezember 2026 nur zusammen, wenn nichts widerspricht
  (`import::same_work`); früher importierte Einträge behalten ihr `duplicate_of`, weil es in Prüfsummen und
  Paketen steht. Eine spätere Version mit
  anderem Abgleich kann neue Paare zeigen; die Verfahrensversion steht deshalb im Methodentext.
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
- **Literaturverwaltungen (#43):** Zotero wird über seine Schnittstelle gelesen, EndNote, Citavi und JabRef
  als Datei. Verknüpft die Leitung eine solche Bibliothek, stehen Programm und Dateiname im Log
  (`LibraryLinked`), und ein Volltext kann in der Bibliothek bleiben (Herkunft `library`: Programm, Pfad
  innerhalb der Bibliothek, Prüfsumme); jede Person liest ihn aus ihrer eigenen Kopie. Ob die Pfade bei
  EndNote und Citavi zwischen den Rechnern eines Teams gleich bleiben, ist ohne die Programme nicht geprüft;
  beide gelten deshalb wie JabRef als experimentell. Ein Gegenstück zu `ZoteroItemMapped` (Eintrag zugeordnet,
  noch ohne PDF) gibt es für sie nicht, und die Verknüpfung fürs Team lässt sich wie bei Zotero ersetzen,
  nicht lösen. Ein Export (`export`) bleibt lokal: Seine Dateien werden im Ordner zugeordnet oder dorthin
  kopiert. Mendeley hat keinen lesbaren lokalen Bestand mehr und bekommt keinen eigenen Weg. Gruppen und
  Kategorien einer Bibliothek werden nicht gelesen: Übernommen wird immer die ganze Bibliothek (bei Zotero
  die gewählte Collection). Die Verknüpfung steht nicht in den Einstellungen unter „Speicherorte“, sondern im
  Reiter „Volltexte“ und in der Einrichtung, für alle Programme im selben Dialog. Versionen bis 0.6.0 kennen
  `LibraryLinked` und die Herkunft `library` nicht und weisen solche Ereignisse ab.
- **Eine Stimme mit Prüfung (`single_verified`):** Die Stufe ist nie verblindet, weil die zweite Person die
  Ausschlüsse sehen muss. Wer was schon bewertet hat, weiß eine Person erst nach dem nächsten Paket.
- **Gründe:** Ausschlussgründe sind die Kürzel der Ausschlusskriterien. Beim Einlesen werden sie nur in Stufen
  mit Pflichtgrund geprüft, damit ältere Logs mit frei getippten Gründen einlesbar bleiben. Nennen zwei Personen
  verschiedene Hauptgründe für denselben Ausschluss, gilt der Eintrag als ausgeschlossen. Im Bericht zählt dann
  der Grund der Klärung, ohne Klärung der Grund, der in den Kriterien zuerst steht.
- **Begriffsverzeichnis:** Schlagwörter treffen nur ganze Wörter (`*` kürzt ab); „review“ trifft „reviews“ nicht
  mehr. Standard-Thesauri liegen als lokaler Index auf dem Rechner; ins Log kommen nur übernommene Begriffe. GEMET
  lädt die App nicht selbst herunter, weil die EEA keine feste Adresse nennt; die Datei wird gewählt.
- **Mitglieder und Rechte:** Wer Mitglied ist und mit welcher Rolle, rechnen Einlesen, Projektion und
  `ort-verify` seit Dezember 2026 auf dieselbe Weise aus (`projection::Membership`): Eine Rollenvergabe gilt
  nur, wenn ihre Autorin an dieser Stelle Leitung oder Admin war, der Schlüssel eines Mitglieds ändert sich
  nie, und die Rechte eines Ereignisses richten sich nach der Rolle an seiner Stelle. Weil die Stelle der
  Zeitstempel ist und Uhren abweichen, gilt eine Frist von 24 Stunden (`ROLE_GRACE_HOURS`). Restrisiko: Ein
  abgesetzter Admin kann ein neues Ereignis auf sein letztes vor der Absetzung zurückdatieren; das schließen
  erst kausale Verweise in den Ereignissen (Formatänderung). Ältere App-Versionen prüfen nach den alten,
  laxeren Regeln, bis sie aktualisiert sind. Ein Ereignis, das mehr als 24 Stunden in der Zukunft liegt
  (`exchange::FUTURE_HOURS`), wird nicht gespeichert; die Datei lässt sich später erneut einlesen.
- **KI über `http://`:** Der Schlüssel geht auch an eine unverschlüsselte Adresse, weil KI-Server im eigenen
  Netz oft nur http sprechen. Liegt die Adresse nicht im eigenen Netz (localhost, `.local`, Name ohne Punkt,
  private Adressbereiche), warnen die Einstellungen (entschieden am 17.12.2026). Dieselbe Versionsnummer zweimal
  zu veröffentlichen verhindert `scripts/release.py`, das ein vorhandenes Tag ablehnt; der Updater prüft es
  nicht eigens.
- **Reihenfolge über Personen hinweg:** nach Zeitstempel; falsch gehende Uhren können die Reihenfolge von Konsens
  oder Rollenwechseln verschieben.
- **Lernmodule:** Ein Übungsreview ist ein gewöhnliches Review; dass es eines ist, welche Schritte ohne Spur
  im Log getan sind und die Referenzentscheidungen stehen nur auf dem Rechner (Kennzeichnung im `meta` der
  Review-Datei, Referenz im Programm). Es gibt dafür kein Ereignis, und ein Paket verrät es nicht: Das
  eingeladene Mitglied erkennt die App an Vorlage und DOI-Präfix der erfundenen Einträge. Damit ist der
  Übungsmodus (#12) umgesetzt; verteilbare Übungsreviews mit eigener Referenz sind nicht geplant. Das Modul
  zu zweit kürzt die JBI-Vorlage (Version 2 des Ablaufs mit Begründung im Log). Der Schlüssel des Übungspartners liegt
  unverschlüsselt im Datenordner (`uebungen/.partner-<id>`): Er signiert nur erfundene Stimmen in einem
  Übungsreview und wird mit ihm gelöscht.
- **Gestrichen (18.12.2026):** die direkte Suche in PubMed und OpenAlex aus der App heraus (#5) und das
  Rückschreiben nach Zotero (#22), weil beides nicht zielführend ist. Gesucht wird in den Datenbanken selbst;
  die Suche wird mit ihrer Zeichenkette festgehalten und die Treffer als Datei eingelesen. Zotero liest die
  App nur.

## Offene Entscheidungen

- Signieren und Notarisieren für macOS laufen (Signierprobe vom 10.12.2026, `veroeffentlichen.md`); Updates
  zwischen veröffentlichten Versionen installieren sich aus der App heraus (erprobt bis 18.12.2026 auf macOS,
  Windows und Linux)
- Windows wird mit jedem Release gebaut und bekommt keine Signatur von Microsoft (SmartScreen warnt; entschieden
  am 12.12.2026). Linux wird seit 0.5.6 ebenfalls gebaut (AppImage und .deb, x64); auf einem
  Linux-Rechner mit Update erprobt (18.12.2026)
- Ob eine Stufe geschlossen ist, beurteilt jeder Rechner nach den Ereignissen, die er hat: Eine Stimme, die
  vor dem Schließen abgegeben und erst danach eingelesen wird, kann abgewiesen werden. Offen ist, was der Stand
  beim Schließen festhält (Prüfung vom 16.12.2026; am 17.12.2026 entschieden, es so zu lassen: Nähme die App
  solche Stimmen an, stimmte das beim Schließen festgehaltene Ergebnis des Tors nicht mehr, und ältere Versionen
  wiesen sie weiter ab)
- Zeitstempel und Bestätigung des Reproduktionspakets nennen auch die Kettenenden verblindeter Stufen; wer die
  Ketten nicht hat, kann sie nicht prüfen (`n_unchecked`). Offen ist, ob verblindete Ketten in die Prüfsumme
  gehören; eine Änderung bräche bestehende Bestätigungen (am 17.12.2026 entschieden, es so zu lassen; ungeprüfte
  Ketten werden genannt)
- Peters et al. 2022 und Pollock et al. 2023 (JBI) auswerten
