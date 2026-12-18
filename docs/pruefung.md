# Wie Lamella geprüft ist

- **Kern:** 333 Tests, dazu 30 in der App (Lesen der Zotero-Antworten, Anfrage und Antwort der KI, Link der Rückmeldung, Kennung einer OSF-Registrierung, Antworten von Crossref). Die Prüfung der Zeitstempel läuft gegen echte Zeitstempel von fünf Diensten (RSA und ECDSA). Darunter die Referenzwerte der früheren SQL-Tests (Cohen's Kappa gegen scikit-learn,
  Fleiss' Kappa am Wikipedia-Beispiel, Krippendorffs Alpha am publizierten Beispiel mit 0,743, PABAK, Prozent,
  sechs `final_decision`-Szenarien, Maybe-Regel). Die Werte erzeugt `crates/ort-core/tests/fixtures/make_agreement_fixtures.py`.
- **Austausch:** veränderte Datei, nachträglich neu gehashte Datei ohne Signatur, Außenstehende, Lücken in einer
  Kette, doppeltes Einlesen, Paket für eine andere Person, untergeschobene Records, selbst vergebene Rollen;
  eine Datei mit eigenem „Review angelegt“ macht niemanden zur Leitung, ein Admin tauscht keinen Schlüssel,
  Ereignisse eines später abgesetzten Admins nimmt auch ein neues Mitglied an, ein Ereignis aus der Zukunft
  oder vor dem vorigen derselben Kette wird abgewiesen, eine Rückgabe benennt niemanden um; ein
  Reproduktionspaket mit zweitem Anlegen fällt durch. Erweiterte Prüfmenge bei Pflichtgrund, die verblindete
  Stufe in der Liste der Leitung und keine Folgestufe aus einer verblindeten Stufe.
- **Vorlagen und Gates:** Pilot unter 75 % sperrt Titel/Abstract, eine neue Runde oder ein Übersteuern mit
  Begründung öffnet es; `liberal` und `single_verified` gegen Handrechnung; die Prüfstichprobe lässt sich aus Seed
  und ID nachrechnen; Dritt-Entscheid wird auch beim Einlesen erzwungen; derselbe Durchlauf mit allen Vorlagen, ohne dass im Test ein Schlüssel einer Station steht.
- **Kriterien und Gründe:** Volltext-Ausschluss ohne Hauptgrund oder mit unbekanntem Kürzel wird in der App und
  beim Einlesen abgewiesen, ebenso ein solcher Konsens; eine Stufe prüft gegen ihre eigene Kriterienversion;
  Filter nach Konflikt, Person und Stimmenzahl sind verblindet auch bei der Leitung gesperrt.
- **Suche und Dubletten:** Ohne Suche und mit offenen Dublettenpaaren ist der Pilot gesperrt; derselbe Artikel
  mit und ohne DOI wird vorgeschlagen, Titel mit anderer Zahl nicht; ein Paar ist nur sicher, wenn ein weiteres
  Feld bestätigt und nichts widerspricht (andere erste Seite oder einseitiges Erratum machen es zu „prüfen“);
  Jaro-Winkler trifft die Lehrbuchwerte; Band, Heft und erste Seite werden aus RIS, MEDLINE und BibTeX gelesen;
  die Regeln legt nur die Leitung fest, sie reisen mit dem Paket, und falsche Schwellen weist der Katalog ab;
  gesammelt bestätigen lassen sich nur sichere Paare als Dublette, und der Methodentext zählt sie getrennt; eine entschiedene Dublette fehlt in neuen
  Stufen, offene Stufen bleiben, und ihr Einschluss gilt für den Eintrag, der bleibt (Folgestufe und Bericht); ein Import mit unbekannter Suchversion wird beim Einlesen abgewiesen; Treffer je
  Quelle und Dublettenzahl aus dem Log stimmen auf jedem Rechner mit den Tabellen überein; Dubletten, die vor
  dem Import woanders entfernt wurden, und Treffer je Zeile der Suche stehen im Bericht.
- **Volltexte:** Die Volltext-Stufe enthält nur beschaffte Einträge, ein Nachzügler läuft allein als zweite
  Runde; die Zahlen stehen an der Station. Eine ersetzte Datei fällt an der Prüfsumme auf, eine fehlende wird
  gemeldet; nichts außerhalb des verknüpften Ordners lässt sich zuordnen, auch nicht über ein eingelesenes
  Ereignis mit `../` im Pfad. Jede Person verknüpft den Ordner an ihrem eigenen Ort; im Log steht kein
  lokaler Pfad. Status darf setzen, wer Schreibrecht hat; Zotero verknüpft nur die Leitung. Dateiverweise aus
  RIS (`L1`, `L4`, auch `internal-pdf://` und `file://`) und BibTeX (`file` in den Schreibweisen von JabRef,
  Zotero und Better BibTeX) werden gelesen und stehen nicht im Eintrag; aus einem Export werden nur Dateien im
  verknüpften Ordner vorgeschlagen, sonst nennt die App den Ordner, der passt; nichts davon steht im Log oder
  im Paket. Eine Datei mit Volltexten (`.ortfiles`) öffnet nur, wer genannt ist; keine PDF steht offen darin,
  eingelesen wird nur, was zu einer Prüfsumme im Log passt (eine neue Fassung erst nach dem neuen Paket), die
  Nachlieferung bringt nur Neues, eine abgeschnittene oder veränderte Datei wird abgewiesen, und wer nur lesen
  darf, verteilt nichts.
- **Bibliotheken von Literaturverwaltungen (#43):** EndNote XML wird mit Anhängen gelesen; eine
  EndNote-Bibliothek (Tabelle `refs` oder `enl_refs`, eigene Sortierfolge, Papierkorb ausgelassen, gesperrte
  Datei mit Hinweis), ein Citavi-Projekt und sein Archiv, eine JabRef-Bibliothek mit ihren Ordnern; Einträge
  übernehmen, später neu lesen, Dateien in den Ordner kopieren und zuordnen; ohne Verknüpfung fürs Team nichts
  davon im Log oder Paket. Verknüpft die Leitung, stehen nur Programm und Dateiname im Log; Volltexte bleiben
  in der Bibliothek, eine zweite Person liest sie erst mit ihrer eigenen Kopie, eine andere Datei unter
  demselben Namen fällt an der Prüfsumme auf, ein Pfad aus der Bibliothek hinaus wird abgewiesen. Einträge
  aus einer Zotero-Antwort (Autoren, DOI und PMID aus „Extra“, Anhänge und Notizen ausgelassen) und ein
  Eintrag von Hand werden als Import angelegt, Dubletten erkannt, nur von der Leitung.
  Die EndNote- und Citavi-Dateien der Tests sind nach dem Schema fremder Quelltexte selbst gebaut. Zusätzlich
  von Hand gelesen (nicht im Repository): ein echter EndNote-20-Export (ASySD, 1233 Einträge), ein echtes
  Citavi-6-Projekt (CitaviR, 5 Einträge, ohne Dateianhänge) und JabRefs Testbibliothek mit 6 PDFs; ein
  Durchlauf über die Entwicklungsbrücke mit einer JabRef-Bibliothek (kopieren, und fürs Team verknüpft direkt
  aus der Bibliothek lesen). **Nicht geprüft:** das Übernehmen der Einträge gegen ein laufendes Zotero, eine echte
  EndNote-Bibliothek (`.enl`), ein echtes Citavi-Projekt mit Anhängen, ein echtes `.ctv6archive`, Citavi 7.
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
- **Lernmodule:** Beide Module werden über den Kern bis zum Ende gespielt, und jeder Schritt hakt sich in der
  vorgesehenen Reihenfolge ab („Schnelles Review allein“ mit 15, „Scoping Review zu zweit“ als Leitung mit
  23 Schritten). Im Modul zu zweit antwortet der Übungspartner nur über Dateien: Er öffnet das für ihn
  versiegelte Paket, weicht wie geplant ab (ein Konflikt im Pilot, vier bei Titel/Abstract, einer am
  Volltext), antwortet ein zweites Mal mit nichts Neuem und öffnet kein Paket für jemand anderen. Beim
  eingeladenen Mitglied beginnt das Modul mit dem Paket, das die Einträge bringt, nur einmal und nach dem
  Beenden nicht wieder; seine erzeugten Volltexte passen zur Prüfsumme der Leitung. Der Vergleich mit der
  Referenz zeigt nur eigene Stimmen, auch entblindet. Kennzeichnung, Merkzettel und Referenz stehen in
  keinem Ereignis, keinem Paket und keiner Rückmeldung; Kette und Bericht des fertigen Übungsreviews gehen
  auf. Texte beider Sprachen und die Verweise auf Leitlinie und Handbuch sind vollständig. Der Übungspartner
  füllt das Formular auch dann mit seinen Werten aus, wenn es in der Oberfläche veröffentlicht wurde (dort
  entstehen die Schlüssel der Felder aus den Beschriftungen).
  Von Hand in der App durchgespielt (Entwicklungsbrücke, Dezember 2026, deutsch): Modul 1 vom Anlegen bis
  zum geprüften Nachweis, 15 von 15 Schritten. Modul 2 allein mit dem Übungspartner, alle 23 Schritte: vier
  Pakete, vier Rückmeldungen, Pilot mit 83,3 % und erfülltem Gate, vier Konflikte bei Titel/Abstract, drei
  am Volltext mit Hauptgrund, Abgleich der Formulare (dabei fiel der Fehler mit den Feldschlüsseln auf),
  Bericht; danach „Lernmodul beenden“. Modul 2 zu zweit mit zwei Programmen nebeneinander bis zum Vergleich
  mit der Referenz des eingeladenen Mitglieds (Identitätsdatei, Paket, Rückmeldung, Entblinden, neues
  Paket); die Ansicht des Mitglieds einmal auf Englisch. Für die Bilder des Handbuchs
  noch einmal mit einem gesteuerten Browser, deutsch und englisch: Modul 1 bis zum Vergleich mit der Referenz
  (10 von 12, zwei absichtliche Abweichungen), Modul 2 allein bis zur Rückmeldung des Übungspartners (8 von
  23); dabei fiel auf, dass der umbrochene Knopf „Übungspartner antworten lassen …“ über seinen Rahmen lief.
  Ein Übungsreview gelöscht: Review und Übungsdateien liegen im Papierkorb, der Ordner des Übungspartners ist
  weg, und die Startseite bietet wieder „Beginnen …“ an. Nicht von Hand geprüft: der Rest des Wegs zu zweit
  (ab Titel/Abstract; die Schritte deckt der Test ab), ein nicht bestandener Pilot mit Übersteuern, Windows
  und Linux.
- **Reproduktionspaket:** Das Paket eines abgeschlossenen Beispiel-Reviews enthält keinen Namen und kein
  Abstract, und die Prüfung bestätigt es mit denselben Zahlen wie der Bericht. Sie bemerkt einen veränderten
  oder fehlenden Eintrag, ein verändertes Votum, ein weggelassenes letztes Ereignis einer Kette, fehlende
  Zuweisungen, eine fehlende Bestätigung und einen fremden Schlüssel. Mit einer verblindeten Stufe entsteht
  kein Paket, und in ein Review lässt es sich nicht einlesen.
- **Relevanzsortierung:** Gegen ASReview 3.1 (ELAS u4 und u5, scikit-learn 1.10) auf fünf Datensätzen aus SYNERGY+ 4.0
  (Appenzeller-Herzog 2019, Bos 2018, Hall 2011, Muthu 2020, Wolters 2018; je fünf Läufe mit denselben zwei
  Starteinträgen): Die TF-IDF-Merkmale stimmen überein (bei Muthu 2020 drei von 111.709 nicht, Wörter mit
  kombinierenden Zeichen trennt Rust anders als Python), die Werte nach denselben Entscheidungen haben eine
  Rangkorrelation von 1,0, und alle 25 Läufe sichten in derselben Reihenfolge (gleiches WSS@95 und Recall nach
  10 %), für u4 („klassisch“ Version 1) wie für u5 (Version 2). Lamella braucht dafür etwa die halbe Zeit. Im
  Mittel der 25 Läufe: WSS@95 0,569 mit u4, 0,596 mit u5 und 0,607 mit „semantisch“ (Vektoren von
  `mxbai-embed-large` über Ollama), Recall nach 10 % 0,64, 0,71 und 0,77; „semantisch“ ist je nach Datensatz
  deutlich besser oder etwas schlechter. „KI-Vorwissen“ mit Bewertungen von Mistral 7B (lokal über Ollama, 0,9–1,7
  s je Eintrag; AUC gegen die Einschlüsse 0,94, 0,81, 0,56, 0,85 und 0,81 bei Hall, Appenzeller-Herzog,
  Muthu, Wolters und Bos): Ohne Starteinträge (Suchtext = Titel des Reviews) kam der erste Einschluss im
  Mittel nach 7,6 statt 21,2 gesichteten Einträgen, bei gleichem WSS@95 (0,592 gegen 0,596) und Recall nach
  10 % (0,72 gegen 0,70). Als Spalte der SVM half die Bewertung nicht verlässlich: Gewicht 0,25 hob WSS@95 auf
  0,62 und senkte den Recall nach 10 % auf 0,67, Gewicht 1 senkte beides (0,55 und 0,66). Version 1 nutzt
  sie deshalb nur bis zum ersten Einschluss. Mit Qwen 3.5 4B (0,4–0,8 s je Eintrag, AUC 0,98, 0,90, 0,68,
  0,92 und 0,94, nichts unlesbar) hob die Spalte mit Gewicht 0,5 WSS@95 dagegen auf 0,688 und den Recall nach
  10 % auf 0,79. Version 2 nutzt die Spalte deshalb mit Gewicht 0,5, aber nur, solange die Bewertung die
  bisherigen Entscheidungen mit einer AUC von mindestens 0,70 trennt (ab zwei Ein- und zwei Ausschlüssen):
  WSS@95 0,681 und Recall 0,76 mit Qwen 4B, 0,630 und 0,73 mit Mistral (ohne Schwelle 0,588 und 0,72). Die
  Schwellen 0,75 und 0,80 und drei statt zwei Entscheidungen schnitten mit beiden Modellen schlechter ab; auf
  Hall und Appenzeller-Herzog lagen Qwen 3.5 9B und Qwen 3.8 27B mit und ohne Schwelle nahe bei klassisch
  (WSS@95 0,841–0,863 gegen 0,844). Wiederholen: `scripts/ranking-compare.py u4|u5` mit dem Beispiel
  `ranking_simulate`. Der Test fürs Aufhören rechnet gegen einen von Hand gerechneten Wert der
  hypergeometrischen Verteilung.
- **Dubletten gegen ASySD:** Die fünf gelabelten Datensätze von Hair et al. 2023 (OSF c9evs, CC BY 4.0;
  Diabetes 1.845, Neuroimaging 3.438, Cardiac 8.948, SRSR 53.001, Depression 79.880 Einträge) laufen durch die
  ganze Kette: exakter Abgleich wie beim Import, dann Vorschläge je Voreinstellung; gezählt wird je Eintrag wie
  bei ASySD. Der exakte Abgleich nach DOI allein entfernte 445 Studien zu Unrecht (Sammel-DOIs von
  Supplements, Cochrane-Updates), mit `import::same_work` noch 7. Mit „Standard“ und allen fünf Datensätzen:
  nur die sicheren Paare bestätigt Sensitivität 0,930, dazu jedes Paar zum Prüfen richtig entschieden 0,993
  (4.153 Paare zum Prüfen); Spezifität 0,9999 (15 von 114.033 Studien verloren, 7 schon beim Import, 8
  durch falsche sichere Paare, nach Augenschein meist Fehler im Goldstandard; Versionen eines Cochrane-Reviews
  aus verschiedenen Jahren sind nie sicher). Hair et al.
  berichten für ASySD 0,973 und 0,999. Laufzeit 25 ms bis 2,2 s. Wiederholen: Beispiel `dedup_benchmark`
  (Eingabe JSON aus den CSV der Datensätze; Autoren in RIS-Form gebracht). Nachgemessen am 17.12.2026 nach den Änderungen an `same_work`,
  `normalize_doi` und den Initialen (Regeln Version 2), alter und neuer Stand auf derselben Eingabe (eigene
  Umwandlung der CSV, deshalb nicht dieselben absoluten Zahlen wie oben): Mit „Standard“ gehen 5 statt 9
  Studien verloren, beim Import 2 statt 7; die Sensitivität ändert sich je Datensatz um höchstens 0,004, nur beim
  exakten Abgleich in Depression sinkt sie von 0,351 auf 0,344, weil diese Paare nun zum Prüfen kommen; zum Prüfen
  kommen 1 % mehr Paare (4.138 statt 4.068), die Ordnung nach Feldern wird besser (AUC 0,958–0,998). In
  Depression ist ein falsches sicheres Paar mehr (2 statt 1). Mit `--ris` laufen dieselben
  Einträge als RIS-Datei (ein `AU` je Autor, `SP`/`EP`) durch den echten Import der App: dieselben Zahlen in
  allen fünf Datensätzen und drei Voreinstellungen; der Import braucht 0,1 s (1.845 Einträge) bis 3,1 s
  (79.880). Ordnung der Paare zum Prüfen: nach `Candidate::evidence` (Felder dafür +1, dagegen −2) steht eine
  Dublette mit 94,6–99,8 % Wahrscheinlichkeit vor einem Nicht-Paar (AUC je Datensatz und Voreinstellung), nach
  der Titelähnlichkeit allein nur mit 32–96 %. Die Voreinstellungen sind an diesen Daten abgestimmt (Raster über
  120 Kombinationen mit `RASTER=` im Beispiel; sicher ab 95 % ist der Knick, in 4 von 5 Durchgängen einer
  Kreuzvalidierung ohne je einen Datensatz gewählt, Vorschläge ab 85 % in 3 von 5): vorsichtig 90/97/75,
  Standard 85/95/75, gründlich 75/95/65; Sensitivität mit geprüften Paaren 0,990, 0,993, 0,994 bei 3.106,
  4.153 und 6.434 Paaren zum Prüfen. Ergebnisse im Wiki,
  Seite „Messungen“.
- **App:** Typprüfung, Clippy und unsignierter Build auf macOS in der CI.

Ohne eigenen Test, nur gelesen (Fehlerdurchsicht vom 16.12.2026): das Anhängen zweier Befehle zugleich
(`Store::append`), das Lesen des PDF-Endes, die Entwicklungsbrücke (Origin und Host), die Plattformprüfung
des Updaters, der Schutz des Thesaurus-Auftrags, die CSP, die Wartezeit beim Beenden und die Release-Skripte;
die Korrekturen an der Oberfläche (gehaltene Taste, Wechsel von Eintrag und Stufe, Kommentar einer Markierung)
sind nur durch die Typprüfung gedeckt.

Nicht automatisch geprüft: die Oberfläche selbst (Tauri bietet auf macOS keinen WebDriver), große Importe
(20.000 Einträge) und der Schlüsselbund in der CI. Updates aus der App heraus sind zwischen veröffentlichten
Versionen von Hand erprobt, auf macOS, Windows und Linux (bis 18.12.2026).
