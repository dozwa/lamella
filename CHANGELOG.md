# Changelog

Was sich geändert hat, für alle, die mit Lamella arbeiten. Zwei Dinge stehen hier getrennt:

- **Auf `dev`, in keiner Version** ist, was der Branch `dev` über die letzte Version hinaus enthält. Das hat
  niemand, der die App nicht selbst baut.
- **Versionen** sind die Apps auf der [Releases-Seite](https://github.com/dozwa/lamella/releases). Eine
  Änderung ist erst in einer Version, wenn sie unter deren Überschrift steht. Der Branch `main` ist der Stand
  der letzten.

Wird `dev` nach `main` gemergt, entsteht eine Version, und alles aus dem ersten Abschnitt wandert unter eine
neue Überschrift mit Nummer und Datum; das erledigt der Release-Workflow (siehe `docs/entwickeln.md`). Der
Dialog für Updates zeigt den Abschnitt der neuen Version. Nummern wie #7 sind Issues auf GitHub.

## Auf `dev`, in keiner Version

- **Lernmodule:** Auf der Startseite stehen unter „Lernen“ zwei Lernmodule. Die App legt dafür ein
  Übungsreview mit erfundenen Einträgen und einen Ordner mit Übungsdateien an; du tust jeden Schritt selbst.
  Neben der Seite steht ein Panel mit den Schritten: Der nächste ist aufgeklappt, hakt sich von selbst ab,
  sobald er getan ist, und führt zur passenden Seite des Handbuchs und zur Leitlinie. Nach dem Screening zeigt
  „Mit der Referenz vergleichen“, wo deine Entscheidungen von der Lösung der Übung abweichen, mit Kriterium
  und Begründung. Der Vergleich und die Schritte stehen nur auf deinem Rechner, in keinem Bericht und in
  keinem Paket. Die Beispiel-Reviews gibt es weiter, darunter.
  - **„Schnelles Review allein“** (etwa 20 Minuten): eine Person, zwölf Einträge, von den Kriterien über
    Suche, Import, Screening, Volltexte und Auswertung bis zu Bericht und Nachweis.
  - **„Scoping Review zu zweit“** (Kern etwa 35 Minuten): 24 Einträge nach JBI mit Pilot, zwei unabhängigen
    Stimmen, Paketen und Rückmeldungen, Entblinden und Klärung der Konflikte; Volltexte, Charting und Bericht
    folgen als Vertiefung im selben Review. Du machst es mit einer echten zweiten Person an einem zweiten
    Rechner (als Leitung oder als eingeladenes Mitglied; beim Mitglied beginnt das Modul von selbst mit dem
    Paket der Leitung) oder allein: Dann spielt die App die zweite Person. Dieser Übungspartner liest das
    Paket, das du für ihn speicherst, entscheidet mit ein paar absichtlichen Abweichungen und legt seine
    Rückmeldung in den Übungsordner, die du wie jede andere einliest. Der Ablauf ist für die Übung gekürzt
    (ohne Zitationssuche, Bündeln, Charting-Pilot und Rückzugsprüfung); die Änderung steht mit ihrer
    Begründung im Log.
  - Zu jedem Modul gibt es eine Seite im Handbuch mit allen Schritten, den Übungsdateien und den Seiten zum
    Nachlesen.

## Versionen

### 0.6.3 (2026-12-17)

- **Sicherheit beim Einlesen:** Eine Datei von außen kann niemanden mehr zur Leitung machen, keinen Schlüssel
  eines Mitglieds austauschen und kein zweites „Review angelegt“ unterschieben. Eine Rollenvergabe gilt nur,
  wenn sie von jemandem stammt, der zu diesem Zeitpunkt Leitung oder Admin war; das prüfen das Einlesen, die
  Anzeige und das Prüfwerkzeug `ort-verify` jetzt auf dieselbe Weise. Ereignisse mit einem Zeitstempel, der
  mehr als 24 Stunden in der Zukunft oder vor dem vorigen Ereignis derselben Person liegt, werden abgewiesen.
  Alle im Team sollten auf diese Version aktualisieren: Ältere Versionen prüfen weiter nach den alten Regeln.
- **Verblindung:** Während eine Stufe verblindet ist, verrät die Liste der Leitung nicht mehr, zu welchen
  Einträgen andere schon gestimmt haben, und aus einer verblindeten Stufe lässt sich keine Folgestufe öffnen.
- **Einlesen:** Ein Paket mit einer erweiterten Prüfmenge oder einem KI-Vorschlag wird in Stufen mit
  Pflichtgrund nicht mehr abgewiesen. Eine Rückgabe kann die Namen anderer Mitglieder nicht mehr ändern.
- **Import:** DOIs werden auch aus Angaben wie „doi: 10.…“ oder einer Adresse mit Zusätzen richtig gelesen.
  Zwei verschiedene Arbeiten mit gleichem Titel in nicht lateinischer Schrift oder von anderen Autoren gelten
  beim Import nicht mehr als dieselbe. Dateien in UTF-16 oder Windows-1252 (ältere EndNote- und Citavi-Exporte)
  werden mit richtigen Umlauten gelesen.
- **Dubletten:** Autoren in der Schreibweise „Müller AB“ werden richtig verglichen. Ist einer der beiden
  Einträge schon einer Stufe zugeteilt, schlägt die App vor, diesen zu behalten. Wird eine Dublette erst nach
  dem Screening erkannt und der andere Eintrag behalten, gilt die Entscheidung für ihn: Ein Einschluss geht nicht
  mehr verloren, weder in der nächsten Stufe noch beim Volltext oder im Bericht. Der Methodentext nennt das
  Verfahren der Vorschläge jetzt als Version 2. Im Expertenmodus lassen sich die Schwellen wieder eintippen; die
  Grenzen gelten erst, wenn das Feld verlassen oder Enter gedrückt wird.
- **Bericht:** Wird eine Entscheidung geändert, nachdem der Eintrag schon in die nächste Stufe gegangen ist,
  geht das Flussdiagramm weiter auf und nennt die Zahl („davor nachträglich anders entschieden“). Der
  Methodentext beschreibt die Regel „ein Einschluss genügt“ richtig; „-0,00“ erscheint nicht mehr.
- **Pilot:** Die Übereinstimmung wird nicht mehr aufgerundet, bevor sie mit der Schwelle verglichen wird. Sind
  alle Stimmen gleich und Cohens Kappa deshalb nicht bestimmbar, gilt die Schwelle als erreicht.
- **Rückzüge:** Hat eine Quelle mehrere Hinweise, zählt der schwerste (ein Rückzug vor einer Korrektur).
- **Entscheidungen aus anderen Programmen:** Eine reine Nummer in der Datei ordnet einen Eintrag nur noch zu,
  wenn DOI, PMID oder Titel nicht widersprechen.
- **Volltexte:** Die Suche nach der DOI in einer PDF liest nur noch das Ende großer Dateien und erkennt DOIs
  mit Klammern.
- **Standard-Thesauri:** Dateien mit BOM oder Umlauten am Anfang lassen sich einlesen.
- **Screening:** Eine gehaltene Taste gibt nur noch eine Stimme ab. Beim Wechsel zum nächsten Eintrag bleiben
  weder der Volltext des vorigen noch eine begonnene Entscheidung der Leitung stehen. Wird ein KI-Vorschlag
  übernommen und die Stimme scheitert, gilt der Vorschlag nicht als übernommen.
- **Formulare:** Beim Wechsel der Quelle oder Stufe bleiben keine Werte der vorigen stehen; „Abschließen“
  wartet, bis der letzte Wert gespeichert ist. Ein Kommentar zu einer Markierung bleibt erhalten, wenn das
  Feld per Klick oder Escape geschlossen wird.
- **Einstellungen:** Eine unlesbare Einstellungsdatei wird als `settings.json.broken` aufgehoben, statt
  stillschweigend ersetzt zu werden. Geht die KI-Adresse unverschlüsselt (`http://`) an einen Rechner außerhalb
  des eigenen Netzes, warnen die Einstellungen.
- **Zotero:** Die App friert nicht mehr ein, während sie auf Zotero wartet (Import, Bibliotheken, Vorschläge,
  Volltexte ansehen, öffnen und versiegelt weitergeben).
- **Updates:** „Installieren“ wird nur angeboten, wenn es die neue Version für dieses Betriebssystem gibt.
- **KI:** Ausschnitte aus der Antwort der KI stehen nicht mehr im technischen Protokoll.
- **Beenden:** Die App wartet beim Beenden höchstens etwa zwei Sekunden auf das Senden der Nutzungszahlen.

### 0.6.2 (2026-12-14)

- Lamella ist als Alpha gekennzeichnet: Unten in der Seitenleiste steht neben der Version „Alpha“. Die App ist
  eine frühe Fassung und noch an wenigen Reviews erprobt.
- Das Handbuch gibt es auf Englisch: Ist die App auf Englisch gestellt, öffnen ihre Verweise ins Handbuch die
  englischen Seiten mit englischen Bildschirmfotos.

### 0.6.1 (2026-12-12)

- **Volltexte aus der Literaturverwaltung zuordnen (#42):** RIS- und BibTeX-Exporte nennen oft die PDF zu
  einem Eintrag (EndNote, JabRef, Zotero, Mendeley). Der Import liest diese Verweise mit, und im Reiter
  „Volltexte“ schlägt „Dateien suchen“ die Zuordnung vor. Ein Export lässt sich auch später nur dafür
  einlesen. Die Pfade bleiben auf diesem Rechner; ins Log und an das Team gehen sie nicht mehr, auch nicht in
  den Daten des Eintrags.
- **EndNote XML importieren (#43):** Der Import liest jetzt auch den XML-Export von EndNote (Datei,
  Exportieren, Dateityp XML), samt der angehängten PDFs. Liegt die XML-Datei neben der Bibliothek, findet
  „Dateien suchen“ sie im Ordner `<Bibliothek>.Data`.
- **JabRef:** Lamella sucht die Dateien einer JabRef-Bibliothek auch in den Ordnern, die JabRef in der
  `.bib`-Datei festhält.
- **Bibliotheken von EndNote, Citavi und JabRef verknüpfen (#43):** Lamella liest die Bibliothek direkt, ohne
  Export: EndNote (`.enl`, ab X9.3; EndNote dabei schließen), Citavi 6 und 7 (`.ctv6`, auf Mac und Linux und
  für Cloud-Projekte das Archiv `.ctv6archive`) und JabRef (`.bib`). Die Verknüpfung bleibt auf diesem
  Rechner; kommen später PDFs dazu, liest „Neu lesen“ im Reiter „Volltexte“ sie nach. Die Einträge der
  Bibliothek lassen sich unter „Import“ ins Review übernehmen. Lamella ändert nichts an der Bibliothek.
  **Experimentell:** Erprobt ist bisher nur Zotero. Das direkte Lesen von EndNote, Citavi und JabRef ist an
  selbst gebauten Dateien und wenigen offenen Beispielen geprüft, nicht an echten Bibliotheken mit PDFs; die
  App kennzeichnet es so. Rückmeldungen sind willkommen.
- **Einträge aus der Literaturverwaltung übernehmen:** Titel, Autoren, Jahr, Zeitschrift, Abstract, DOI und
  Schlagwörter kommen jetzt auch direkt aus Zotero („Aus Zotero übernehmen“), wie schon aus EndNote, Citavi
  und JabRef. Der Schritt „Literaturverwaltung“ der Einrichtung bietet das gleich nach dem Verknüpfen an.
- **Eintrag von Hand anlegen:** Im Reiter „Import“ lässt sich ein einzelner Fund ohne Datei eintragen, etwa aus
  der Handsuche.
- **Volltexte bleiben in der Bibliothek (experimentell):** Verknüpft die Leitung eine Bibliothek von EndNote,
  Citavi oder JabRef, gilt sie für das Team, wie bisher bei Zotero. Die PDFs müssen nicht mehr in einen Ordner
  kopiert werden: Jede Person verknüpft ihre Kopie der Bibliothek und liest die Volltexte direkt daraus; die
  Prüfsumme im Log stellt sicher, dass es dieselbe Datei ist. Im Log stehen dafür Programm und Dateiname der
  Bibliothek, kein Pfad. **Achtung:** Wer noch Version 0.6.0 nutzt, kann Reviews mit einer so verknüpften
  Bibliothek erst nach dem Update einlesen.
- **Eine Gruppe „Literaturverwaltung“ im Reiter „Volltexte“:** Zotero, EndNote, Citavi, JabRef und Exporte
  anderer Programme werden im selben Dialog verknüpft, und „Dateien suchen“ sucht in allem, was verknüpft
  ist. Ein Export wird wie eine Bibliothek verknüpft und beim Suchen neu gelesen.
- **Volltexte in den Ordner kopieren:** Liegt eine PDF der Literaturverwaltung außerhalb des verknüpften
  Ordners, kopiert Lamella sie auf Wunsch hinein („Autor - Jahr - Titel.pdf“) und ordnet sie zu.
- **Neuer Schritt „Literaturverwaltung“ in der Einrichtung:** Vor „Suche und Import“ wählst du das Programm
  (Zotero, EndNote, Citavi, JabRef, ein anderes oder keines), verknüpfst die Bibliothek und legst den Ordner
  für Volltexte fest. Der Schritt ist freiwillig.
- **Volltexte im Team verteilen (#41):** Die Leitung packt die beschafften Volltexte in eine verschlüsselte
  Datei (`.ortfiles`), auf Wunsch nur das, was seit der letzten Datei dazugekommen ist. Wer sie einliest, hat
  die Volltexte sofort, ohne eigenen Ordner und ohne Zotero; jede PDF wird gegen die Prüfsumme im Log geprüft.
  Ob das Teilen erlaubt ist, hängt von der Lizenz ab; Lamella verschickt nichts von selbst.
- **Datenschutzerklärung ergänzt:** Sie beschreibt die Datei mit Volltexten, wo erhaltene Volltexte liegen und
  was bei einer für das Team verknüpften Bibliothek im Log steht.
  Die App bittet deshalb einmal neu um Zustimmung.

### 0.6.0 (2026-12-12)

- **Lamella gibt es für Linux:** Jede Version erscheint zusätzlich als AppImage und als Paket für Debian und
  Ubuntu (x64). Der Schlüssel liegt im Schlüsselbund des Systems (GNOME-Schlüsselbund oder KWallet),
  gelöschte Reviews kommen in den Papierkorb, und das AppImage aktualisiert sich selbst.
- **Dubletten über mehrere Felder, mit einstellbaren Regeln (#48):** Mögliche Dubletten vergleicht Lamella jetzt
  nach dem Vorbild von ASySD über Titel, Autoren, Jahr, DOI, PMID, Zeitschrift, Band, Heft, erste Seite und
  Abstract. Jedes Paar ist „sicher“ oder „prüfen“, und darunter steht, was jedes Feld sagt; was dagegen spricht
  (andere DOI, anderer Band, ein Erratum, verschiedene Jahre eines Cochrane-Reviews), ist rot. Alle sicheren
  Paare lassen sich auf einmal bestätigen. Die übrigen stehen so geordnet, dass oben steht, was die Felder am
  meisten stützen, und die Tasten 1, 2 und 3 entscheiden das oberste Paar wie die drei Knöpfe. Unter „Regeln für
  Vorschläge“ wählt die Leitung vorsichtig, Standard oder gründlich; im Expertenmodus stellt sie die Schwellen
  und die verglichenen Felder selbst ein. Die Regeln gelten für das ganze Team und stehen im Methodentext,
  ebenso wie viele Paare gesammelt als sicher bestätigt und wie viele einzeln entschieden wurden. Paare mit
  verschiedener DOI werden nicht mehr still übergangen, sondern zur Prüfung vorgelegt.
- **Der Import legt keine verschiedenen Arbeiten mehr zusammen:** Eine gleiche DOI galt bisher allein als
  exakte Dublette. Kongressbände vergeben aber oft eine DOI für alle Abstracts eines Supplements, und
  aktualisierte Cochrane-Reviews behalten ihre DOI. Jetzt gilt ein Eintrag beim Import nur als Dublette, wenn
  nichts widerspricht (anderer Titel, Jahre mehr als eines auseinander, andere erste Seite); sonst erscheint
  das Paar unter „Mögliche Dubletten“. In den fünf Testdatensätzen von ASySD gingen so beim Import 7 statt
  445 Studien verloren. Schon importierte Einträge bleiben, wie sie sind.

### 0.5.5 (2026-12-11)

- **Technisches Protokoll, um Fehler zu finden:** Lamella notiert, welche Befehle und Seiten benutzt wurden,
  wie lange sie dauerten und was fehlschlug, ohne Titel, Abstracts, Entscheidungen, Namen, Pfade oder
  Schlüssel. Es bleibt auf deinem Rechner; in „Fehler melden“ kannst du die letzten 30 Minuten ansehen und
  anhängen oder als Datei speichern. Abschalten und löschen unter Einstellungen, „Über Lamella“.
- **„Über Lamella“ hat Zeilen für Rückmeldung und Unterstützung:** „Fehler melden …“, „Funktion wünschen …“,
  „Einen Kaffee spendieren“ und „Stern auf GitHub“.
- **Beim ersten Start fragt Lamella nach der Zustimmung zu den Nutzungsbedingungen.** Bedingungen und
  Datenschutzerklärung stehen zum Lesen im Fenster; weiter geht es mit einem eigenen Haken und „Zustimmen und
  weiter“, sonst lässt sich Lamella beenden. Ändern sich die Texte mit einer neuen Version, wird noch einmal
  gefragt. Die Zustimmung ist keine Einwilligung in Nutzungszahlen (#46).
- **Nutzungszahlen in drei getrennten Teilen, jeder nur mit deiner Einwilligung:** das Lebenszeichen beim
  Start wie bisher, dazu beim Schließen die Zahlen der Sitzung (wie lange Lamella offen war, wie viele
  KI-Anfragen an welche Art von Anbieter und welches Modell, wie viele Reviews geöffnet und wie viele
  Entscheidungen getroffen wurden) und welche Funktionen wie oft benutzt wurden (unter festen Namen, nie ein
  Inhalt). Nichts ist vorgewählt; „Zeigen, was gesendet würde“ zeigt die Nachrichten. Wer schon gefragt wurde,
  wird einmal neu gefragt, mit seiner bisherigen Antwort. Ändern lässt sich jeder Teil unter „Über Lamella“
  („Nutzungszahlen“); die Datenschutzerklärung beschreibt alle drei (#46).

Noch nichts.

### 0.5.4 (2026-12-11)

- Lamella kann bei jedem Start ein Lebenszeichen an den Entwickler senden, aber nur, wenn du einwilligst: eine
  Zufallsnummer der Installation, die Version der App und die Art des Systems, verschlüsselt, nichts über dich
  oder deine Reviews. Gefragt wird einmal auf der Übersicht, ändern lässt es sich unter „Über Lamella“. Was
  genau gesendet wird, wohin und wie lange es gespeichert bleibt, steht in der Datenschutzerklärung.

### 0.5.2 (2026-12-11)

- **Lamella für Windows:** Jede Version gibt es jetzt auch als Installer für Windows (64 Bit) auf der Releases-Seite. Er installiert die App nur für dich, ohne Administratorrechte. Weil er nicht von Microsoft signiert ist, warnt Windows, wenn du ihn startest: „Weitere Informationen“, dann „Trotzdem ausführen“. Updates installiert die App danach selbst.
- **Rundgang für den Einstieg:** „Rundgang im Handbuch“ auf der Startseite öffnet die neue Seite „Erste Schritte“ des Handbuchs, die an den Beispiel-Reviews durch Screening, Ablauf, Volltext und Bericht führt. Neu im Handbuch sind auch ein Glossar aller Begriffe der App und eine Seite, die Kappa, PABAK und die anderen Kennzahlen erklärt.

### 0.5.1 (2026-12-11)

#### Neu

- **Archiv für Reviews:** Ein Review, das nicht mehr täglich gebraucht wird, kommt über „Archivieren“ in seinen
  Einstellungen ins Archiv. Es verschwindet dann aus der Liste der Reviews und steht unter „Archiv“ am Ende
  der Liste. Dort lässt es sich öffnen, wieder aktivieren oder löschen. Das Archiv gilt nur für diesen Rechner,
  bei den anderen Mitgliedern ändert sich nichts.

### 0.5.0 (2026-12-11)

#### Neu

- **Relevanzsortierung beim Screening (aktives Lernen):** Die Leitung schaltet sie auf der Seite einer
  Screening-Stufe ein. Die Liste zeigt dann zuerst, was nach den bisherigen Entscheidungen am ehesten
  relevant ist, nach dem Standardmodell von ASReview (TF-IDF und lineare SVM, neu nach jeder Entscheidung).
  Sie schließt nichts aus, lernt in verblindeten Stufen nur aus den eigenen Stimmen und steht mit Seed im
  Methodentext. Dazu zeigt die Stufe, wie viele relevante Einträge mit 95 % Konfidenz mindestens gefunden sind.
  Die Reihenfolge stimmt in Simulationen Eintrag für Eintrag mit ASReview überein.
- **Relevanzsortierung „semantisch“:** Zu den Wörtern kommen Bedeutungsvektoren (wie ASReview ELAS h5), damit
  auch anders formulierte passende Einträge nach vorn rücken. Jede Person berechnet die Vektoren einmal über
  ihren KI-Zugang, etwa ein lokales Ollama mit `mxbai-embed-large`; sie bleiben auf dem Rechner.
- **Relevanzsortierung „KI-Vorwissen“:** Die Leitung lässt jeden Eintrag einmal von ihrer KI nach den Kriterien
  bewerten (0 bis 19). Bis zum ersten Einschluss ordnet diese Bewertung die Liste, danach lernt die Sortierung
  nur aus den Entscheidungen. Die Bewertungen stehen im Log, zählen nie als Stimme und gelten für alle.
- „KI-Vorwissen“ Version 2: Nach dem ersten Einschluss zählt die Bewertung durch die KI weiter mit, solange
  sie zu den bisherigen Entscheidungen passt. Lokal bewertete `qwen3.5:4b` in Simulationen am besten und
  schnellsten.
- „Klassisch“ rechnet in neu eingeschalteten Stufen mit den Werten des neuen ASReview-Standards (ELAS u5); in
  Simulationen fand es damit früher, was relevant ist.
- **Ausgewählter Text im Volltext lässt sich sofort weiterverwenden:** Neben Farbe und „Kommentieren“
  stehen „Kopieren“ und „In Feld übernehmen“, mit einer Auswahl aller Textfelder des Formulars. Bisher ging
  das erst, nachdem die Stelle markiert war. Übernommener Text wird zugleich markiert, damit der Wert auf
  seine Stelle verweist.
- **Die Eingabe einer Quelle sagt, dass sie gespeichert ist:** Jedes Feld wird beim Verlassen gespeichert;
  die Seite nennt jetzt die Uhrzeit und erklärt, dass „Fertig melden“ nur Vollständigkeit meldet.
- **Sichtung beenden nach dem Test fürs Aufhören:** Ist die Relevanzsortierung an, kann die Leitung auf der
  Seite der Stufe festhalten, dass die Sichtung endet, mit Begründung. Was danach ohne Stimme bleibt, zählt im
  Flussdiagramm als „nicht gesichtet“ statt als offen; der Methodentext nennt Begründung, den Stand des Tests
  und die Einschränkung. Das lässt sich zurücknehmen, solange die Stufe offen ist (#25).

#### Geändert

- **Nur noch für Apple Silicon (M1 und neuer):** Für Macs mit Intel-Prozessor gibt es keine neuen Versionen
  mehr, weil sie sich im Projekt nicht testen lassen. Wer einen Intel-Mac hat, bleibt bei Version 0.4.1.

#### Behoben

- **Bericht: „geprüft“ zählte auch offene Einträge.** Solange in einer Ebene Einträge offen sind, sagen
  Flussdiagramm, Methodentext und Tabelle jetzt „48 zugeteilt, 30 entschieden, noch offen: 18“ statt
  „48 geprüft“ (#25).
- **Methodentext: Formular-Pilot und Bewertungsinstrumente.** Ein Extraktions-Pilot, in dem nichts erfasst
  wurde, gilt nicht mehr als „erprobt und im Team abgestimmt“; der Text sagt dann, dass das Formular ohne
  Erprobung bestätigt wurde, und nennt das als Einschränkung. Laufen mehrere Bewertungsinstrumente (etwa RoB 2
  und ROBINS-I), listet er die Domänen jedes Instruments, nicht nur die des letzten (#25).
- **Gesamturteil „Ausschließen“ wird nicht mehr verschwiegen:** Rät das Gesamturteil der JBI-Checkliste zum
  Ausschluss, sagt der Methodentext, dass die Studie trotzdem eingeschlossen blieb, und nennt es als
  Einschränkung; ENTREQ-Punkt 13 fordert dazu einen eigenen Satz (#25).
- **Methodentext nennt den erreichten Wert des Gates:** Verlangt der Pilot etwa PABAK oder Kappa, steht neben der
  Schwelle jetzt auch der erreichte Wert und ob das Gate erfüllt war. Im freien Ablauf behauptet der Text nicht
  mehr, die Stichprobe sei „vor der Auswahl“ bewertet worden (#25).
- **Checkliste: „liegt vor“ erst, wenn alle Quellen extrahiert sind.** Ist erst ein Teil der eingeschlossenen
  Quellen extrahiert und abgeglichen, bleiben die Punkte zur Tabelle offen und nennen, wie viele es schon sind (#25).
- **Methodentext: verschiedene Hauptgründe und Importe ohne Quelle.** Er nennt, bei wie vielen Ausschlüssen die
  Stimmen verschiedene Hauptgründe nannten und deshalb die Reihenfolge der Kriterien entschied. Ein Import ohne
  Quellenangabe heißt in Diagramm und Text nach seiner Datei statt „ohne Angabe“, und ohne festgehaltene Suche
  verweist der Text nicht mehr auf einen Suchanhang (#25).
- **Methodentext: kleinere Ungenauigkeiten.** Stehen alle Personen in allen Teilmengen, sagt der Text das statt
  „jede sah nur ihre Teilmengen“. Eine Suche, die am selben Tag geändert wurde, heißt nicht mehr „geändert nach
  dem 10.12., zuletzt am 10.12.“. Der Schlusssatz nutzt den Begriff der Vorlage auch bei einem einzigen Eintrag.
  Kennzahlen runden wie die Oberfläche (Alpha 0,125 → 0,13 auf beiden Seiten) (#25).
- **Keine Sackgasse mehr nach zu früh geschlossener Extraktion oder Bewertung:** Eine weitere Runde der Station
  bekommt auch die Quellen, die eine geschlossene Runde nicht abgeglichen hat; der Methodentext nennt sie. Ein
  zweites Instrument (etwa ROBIS neben AMSTAR 2) lässt sich für dieselben Quellen als eigene Runde öffnen (#26).
- **Abweichungen in wiederholbaren Abschnitten** lassen sich jetzt auch von Personen klären, die selbst extrahiert
  haben: Unter den eigenen Einträgen steht der Abgleich des Abschnitts mit den Knöpfen zum Festlegen (#26).
- Beim Öffnen einer Formular-Runde steht „Alle eingeschlossenen …“ oben; die Stichprobe heißt „Erprobung:
  Stichprobe je Quellenart“ (#26).
- **Volltext-Ordner direkt im Leser verknüpfen:** Fehlt auf diesem Rechner der Ordner, zeigt der PDF-Leser im
  Screening, in der Extraktion und im Volltext-Reiter einen Knopf „Ordner wählen“ und sagt, dass jede Person ihren
  eigenen Ordner verknüpft (#26).
- Fehlt einer Formular-Station das Formular, sagt das der Dialog zum Öffnen der Runde gleich und führt mit
  „Formular anlegen“ zum Reiter. Im freien Ablauf, der keine Formular-Station hat, bietet der Reiter „Formular“
  kein leeres Formular mehr an, sondern erklärt, welche Vorlagen extrahieren (#26).
- **Zitationssuche → Auswahl:** Meldet eine Station neue Einträge ohne Runde, führt „Folgerunde in
  „Titel/Abstract“ öffnen“ direkt zum Dialog. Dort heißt der Umfang einer Folgerunde „Neue und unentschiedene
  Einträge“ statt „Alle Einträge ohne Dubletten“, weil nur diese zugeteilt werden (#26).
- Entblinden einer Extraktion oder Bewertung fragt nach, wenn erst ein Teil der Quellen von genug Personen fertig
  gemeldet ist, und nennt die Zahl (#26).
- **Keine verlorenen Eingaben:** Wer im Einrichtungsassistenten mit ungespeicherten Kriterien auf „Weiter“
  klickt, wird gefragt. Ein gescheiterter Import erscheint als Fehler statt mit grünem Häkchen. Nach dem Anlegen
  einer weiteren Suche ist sie im Import vorgewählt. Enter in einer Suchzeile springt zum nächsten Feld, statt
  die ganze Suche zu speichern. Beim Erweitern der Prüfmenge verwirft eine Änderung am Anlass die Vorschau nicht
  mehr. Bei vollem Datenträger sagt die Meldung das und dass nichts gespeichert wurde (#30).
- **Dubletten ohne Fehlklicks:** Der vorgeschlagene Eintrag steht immer links, „Vorschlag übernehmen“ ist der
  Hauptknopf, und nach einer Entscheidung sind die Knöpfe kurz gesperrt, damit ein zweiter Klick nicht das
  nachrückende Paar entscheidet. „Alle mit gleichem Titel bestätigen“ zeigt vorher, was entschieden wird (#30).
- „Übersteuern …“ steht in einer Station abgesetzt rechts und erscheint nicht neben dem Formular einer neuen
  Runde; beide Formulare sind nie gleichzeitig offen (#30).
- Austausch: Kommt eine Stimme oder ein Formularwert erst nach dem Schließen der Stufe bei der Leitung an, erfährt das Mitglied es mit dem nächsten Paket („… zählt nicht“). Abweisungen und solche Hinweise bleiben im Bereich „Austausch“ stehen, bis jemand „Gesehen“ wählt, und erscheinen danach nicht bei jedem Abgleich neu.
- Mit gemeinsamem Ordner gleicht die App nach dem Öffnen einer Runde, dem Entblinden, dem Schließen, neuen Regeln und einem neuen Formular gleich ab und beim Öffnen der Screening-Seite vor dem Abstimmen. Der Hinweis „Schick den Mitgliedern ein neues Paket“ erscheint nur noch, wenn kein Ordner verknüpft ist und es weitere Mitglieder gibt.
- Klarere Meldungen: Eine Datei für jemand anderen nennt, für wen sie ist und wie die eigene Datei im Ordner heißt; wer eine Person erneut mit derselben Rolle aufnimmt, erfährt, dass sie schon Mitglied ist.
- Pilot und Hauptrunde: Die eigenen Pilotstimmen lassen sich in die Hauptrunde übernehmen (Hinweis auf der Stufenseite, „Übernehmen“ bietet den Pilot an), und die Screening-Seite zeigt über dem Eintrag, wie er im Pilot entschieden wurde. Abgeglichene Werte des Extraktionspilots lassen sich als eigene Werte in die Extraktion übernehmen und dort prüfen.
- Die Pilotgröße ist nicht mehr mit „alle“ vorbelegt: Wäre die Stichprobe der Vorlage schon alles, schlägt die App etwa ein Fünftel vor und nennt die Gesamtzahl daneben. Ein Formular ohne Pilot zu bestätigen, fragt vorher nach.
- Regeln, wie sie wirken: Die Regeltabelle zeigt, was eine Station selbst festlegt (etwa den Hauptgrund beim Volltext), und lässt Prüfmenge und KI-Zweitstimme weg, wo die Auswahlregel sie nicht nutzt. Hat die Leitung Schwelle oder Regel einer Station geändert, sagt der Stationstext dahinter, was jetzt gilt; bei der unteren Intervallgrenze steht ein Hinweis zur kleinen Stichprobe.
- Beim Öffnen einer Runde lässt sich wählen, wer abstimmt. Klärt eine dritte Person, ist die Leitung zunächst nicht ausgewählt; wer nicht abstimmt, bekommt nichts vorgelegt und steht nicht mit offenen Einträgen im Team.
- Bei „Eine Stimme, zweite Person prüft“ verteilen Teilmengen nur die erste Stimme (eine Person je Teilmenge); prüfen kann jede Person, auch Einträge aus anderen Teilmengen.
- Allein arbeiten: Ohne weitere Abstimmende sind die Regeln eingeklappt, Übereinstimmung, Alpha und Teilmengen ausgeblendet, der Stopptest steht einmal da, und Formular-Stufen mit einer Person heißen „eine Person“ statt „doppelt“.
- Klärung: Ausschlüsse mit verschiedenen Hauptgründen stehen als „Gründe uneinig“ zur Festlegung bereit, ohne das Schließen aufzuhalten. Der Konsens hat ein Notizfeld, und wer mit eigener Stimme gegen die Mehrheit entscheidet, wird gefragt.
- Kleine Fenster: Das Hilfe-Panel bricht seinen Text um, die Regeltabelle passt in die Seite, „Zweite Stimme für“ steht unter ihrer Beschriftung, und im Screening werden Liste und Kriterien schmaler, damit Text und PDF Platz behalten. Lange Rundennamen werden in der Kopfzeile gekürzt (ganz im Tooltip) und stehen in der Seitenleiste auf zwei Zeilen.
- Eine neue Seite, ein anderer Bereich oder Assistentenschritt beginnt oben statt an der Scrollposition der vorigen Seite. Das Formular für das Peer Review der Suche rückt beim Öffnen ins Bild.
- Prozentangaben brechen nicht mehr zwischen Zahl und „%“ um.
- Überschneidungsmatrix: Das Dreieck der CCA je Paar hat die Spaltennummern oben, keine leere letzte Spalte mehr und eine Legende, die nicht abgeschnitten wird.
- Formulareditor: Der Hinweis zum Ausfüllen ist mehrzeilig, vorhandene Abschnitte stehen zur Auswahl, der Hinweis zum wiederholbaren Abschnitt steht in eigener Zeile, und „Die Einträge sind Primärstudien“ gibt es nur noch bei Umbrella Reviews und der freien Vorlage.
- Keine Rohschlüssel mehr: Die Prüfung „Über jeden Rückzug entschieden“ ist beschriftet, und der Assistent bietet nur Prüfungen an, deren Werkzeug die Vorlage hat (keine Zitationssuche im Rapid Review, keine Rückzüge ohne Rückzugsstation). In der Prüfmenge steht „erste Stimme: Exclude“ statt des Rohwerts.
- Zahlen stimmen: „1 Eintrag“, „1 Suche“, „2 Personen mit Stimme“ (mit „mindestens n nötig“, wo mehr gebraucht werden).
- Ein Begriff je Sache: „Konflikt“ statt „Widerspruch“, markierte Einträge heißen „Nicht entscheidbar“, „Maybe“ auch beim Übernehmen. Methodentext und Hinweise sprechen von „allen Studien“ statt „jede Review“, Formular-Stufen von „eintragen“ statt „extrahieren“, damit es auch bei Bewertungen passt.
- Bewertung: Überschrift und Grafiken heißen „Kritische Bewertung“ bzw. „Bewertung je Domäne“ statt „Verzerrungsrisiko“ (AMSTAR 2 und JBI messen kein Verzerrungsrisiko). „Nicht zutreffend“ hat in der Ampel ein eigenes Zeichen (–).
- Neue Kriterien stehen hinter dem letzten Kriterium ihrer Art. Zitate in Befunden bekommen keine doppelten Anführungszeichen mehr.
- Kennzahlen nur, wo sie tragen: Unter 10 doppelt bewerteten Einträgen zeigt die Stufenseite „zu wenige Fälle“ statt einer großen Übereinstimmung, Alpha und Paartabelle. Die Maßzahl, an der das Gate hängt (etwa Cohens Kappa), steht zuerst, mit der Anforderung daneben. „Dein Fortschritt“ zeigt nicht mehr „0 / 0“, wenn gerade nichts zu tun ist.
- Der Test fürs Aufhören erscheint erst ab 20 Einträgen und nur, solange noch Einträge ungesichtet sind.
- Registrierung für PROSPERO: Im Schritt „Einreichen“ stehen dieselben Texte nach den Pflichtfeldern von PROSPERO geordnet, je Feld zum Kopieren; die Markdown-Datei hat dafür einen eigenen Abschnitt.
- Beim Festhalten der Registrierung fragt die App, wenn noch Felder ohne Text sind, und prüft die Kennung: PROSPERO „CRD“ mit 11 Ziffern, OSF fünf Zeichen (auch als Adresse oder DOI).
- Beim Abgleich wiederholbarer Abschnitte (etwa Befunde oder Primärstudien) schlägt Lamella Einträge, die zwei Personen verschieden benannt haben, als mögliches Paar vor; „Zusammenführen“ übernimmt übereinstimmende Werte und nennt die, die noch festzulegen sind. Der Bericht weist auf ähnlich geschriebene Primärstudien in der Überschneidungsmatrix hin.
- Meta-Aggregation nach JBI im Bericht: Die Leitung fasst abgeglichene Befunde zu Kategorien und diese zu synthetisierten Befunden zusammen, jeweils mit der Glaubwürdigkeit (U/C/NS) der enthaltenen Befunde. Der Methodentext nennt das Ergebnis, die Datei `meta-aggregation.csv` enthält die Zuordnung.
- Der Bericht zeigt, was ein Formular als Auswertung nennt: eine Zeitleiste der Quellen nach Jahr mit hervorgehobenen Wendepunkten (SVG und PNG, `zeitleiste.svg`) und die Häufigkeit je Kategorie bei Auswahlfeldern, beides auch im Methodentext. Das betrifft vor allem die Vorlage „State of the Art“.
- Leichterer Einstieg: Der erste Start erklärt Identität und Schlüssel in einem Satz, der Rest steht hinter „Mehr“; der Hinweis auf das Schlüsselbund-Passwort kommt erst nach einem Update. Die Startseite hat einen Bereich „Zum Kennenlernen“ mit Beispielen, Benutzerhandbuch und den Tasten fürs Screening, und jedes Review zeigt seinen Stand (erledigte Stationen und was als Nächstes ansteht).
- Beim Anlegen eines Reviews sagt jeder Typ in Alltagssprache, wann er passt; „Welcher Typ passt?“ schlägt ihn über eine Frage vor. Der Einrichtungsassistent zeigt den Ablauf zuerst als Übersicht mit „Passt so (empfohlen)“ und „Anpassen …“, und nach dem Einlesen der Treffer führt „Erste Stufe öffnen“ direkt zur ersten Stufe.
- „Als Nächstes“ im Ablauf ist ein Knopf, der zur offenen Runde oder zur Station führt; im Screening ist die eigene Stimme am Entscheidungsknopf gefüllt markiert.

### 0.4.1 (2026-12-10)

#### Neu

- **Beispiel „Pilot: Volltext-Screening und Charting“:** ein kleines Review mit offener Runde
  Volltext-Screening zum Üben. Die Volltexte sind mehrseitige PDFs mit Methoden und Ergebnissen; eine
  erfundene Person hat schon abgestimmt, du gibst die zweite Stimme und gehst selbst weiter bis zum Charting.

#### Geändert

- **Die Volltexte der Beispiele** sind jetzt richtige Artikel mit Abstract, Methoden, Ergebnissen und
  Diskussion, in denen steht, was das Charting-Formular wissen will; auch die KI-Extraktion hat damit Text.
- **Schärferes App-Icon:** Icon und Favicon sind aus Vektorgrafiken neu gerendert.
- **Ein Schlagwort ist Einschluss oder Ausschluss, nie beides.** Was bei den Schlagwörtern für Einschluss
  steht, lässt sich bei denen für Ausschluss nicht mehr hinzufügen und umgekehrt, auch nicht als Synonym
  desselben Begriffs. Ein Unterbegriff darf auf der anderen Seite stehen.
- **Jeder Dialog lässt sich mit einem Knopf schließen,** auch „Begriffe aus Thesauri übernehmen“, das bisher
  nur mit Esc zuging.

#### Behoben

- Die Farbkreise in den Einstellungen und bei den Markierungen im Volltext waren oval statt rund.
- Der Ring um die aktuelle Station im Ablauf war ungleichmäßig dick.
- Der Text der Karten im Bereich „Austausch“ lief über den Rand hinaus.
- „Alle Einträge prüfen“ bei Rückzügen und Korrekturen ließ sich ohne importierte Einträge klicken und
  meldete dann einen Fehler; der Knopf ist jetzt gesperrt und sagt, warum.
- Die Datenschutzerklärung nennt die Suche nach Updates beim Start und kündigt die geplante
  Nutzungsstatistik an.

### 0.4.0 (2026-12-10)

#### Neu

- **Die App heißt Lamella** und trägt ein neues Logo. Bis Dezember 2026 hieß sie „Open Review Tool“. Deine
  Reviews, deine Identität und der Eintrag im Schlüsselbund bleiben, wo sie sind.
- **Updates aus der App heraus** (#18): Lamella sieht beim Start nach, ob es eine neuere Version gibt, zeigt,
  was sich geändert hat, und installiert sie auf Wunsch. Die Prüfung ist ein Abruf einer Datei bei GitHub und
  lässt sich unter Einstellungen → „Über Lamella“ abschalten. Der Dialog warnt, wenn eine Version etwas
  speichert oder austauscht, das ältere Versionen nicht mehr lesen.
- **Signierte und notarisierte App für Apple Silicon und Intel** (#6): macOS öffnet sie ohne Umweg über die Systemeinstellungen.
- **Einrichtungsassistent** (#15): führt nach dem Anlegen Schritt für Schritt durch Ablauf, Regeln, Team,
  Kriterien, Teilmengen, Suche und Formulare.
- **Weitere Review-Typen:** Systematic Review mit PRISMA 2020, Umbrella Review und qualitative
  Evidenzsynthese nach JBI, mit Überschneidungsmatrix (CCA) und Befunden.
- **Bewertung des Verzerrungsrisikos** mit Ampel-Grafik und Zusammenfassung je Domäne; wiederholbare
  Abschnitte in Formularen; Formularwerte mit ihrer Stelle im Volltext verbunden.
- **Begriffsverzeichnis** (#14): Thesaurus und Glossar je Review, Begriffe hervorgehoben in Titel, Abstract
  und Volltext, übernommen aus MeSH, AGROVOC, GEMET oder einer SKOS-Datei.
- **Gemeinsamer Ordner** (#7): Pakete und Rückmeldungen über einen Sync-Ordner austauschen, jede Datei nur
  für eine Person lesbar.
- **Pakete und Rückmeldungen sind verschlüsselt:** Jede Datei, die du speicherst und weitergibst, öffnet
  nur die Person, für die sie bestimmt ist. Wer sie sonst in die Hände bekommt, liest weder Titel noch
  Abstracts. Ein Passwort braucht es dafür nicht. Leiten mehrere Personen ein Review, entsteht je Person
  eine Rückmeldung. Version 0.3.0 liest solche Dateien nicht: Im Team aktualisieren alle zusammen.
- **Identität sichern** und auf einem anderen Rechner wiederherstellen, mit Passwort verschlüsselt.
- **Rückzüge und Korrekturen** (#8): eingeschlossene Quellen mit Crossref abgleichen.
- **Zeitstempel** (#9): den Stand des Logs bei einem Dienst nach RFC 3161 verankern.
- **Reproduktionspaket** (#11) für OSF, Zenodo oder ein Repositorium; das Prüfwerkzeug `ort-verify` prüft
  auch Review-Dateien und die Schlüssel der Mitglieder (#3).
- **Auswertungen im Bericht:** wie gut KI-Vorschläge zu den Entscheidungen der Menschen passten (#2), und
  was andere Auswahlregeln ergeben hätten (#10). Ein Gate kann Kappa oder Alpha statt Prozent verlangen (#4).
- **Über Lamella** in den Einstellungen: Version, Handbuch, Datenschutzerklärung, Nutzungsbedingungen,
  Unterstützen (#19, #21). Das [Handbuch](https://github.com/dozwa/lamella/wiki) steht im Wiki (#20).
- **Die Version steht unten in der Seitenleiste**, damit immer zu sehen ist, mit welchem Stand du arbeitest.

#### Geändert

- **Die Oberfläche** folgt durchgehend festen Regeln: Gesperrte Knöpfe sagen, warum; was geklappt hat, wird
  bestätigt; lange Vorgänge lassen sich anhalten.
- **Die Version von der Releases-Seite ist jetzt die App für die Arbeit.** Der Build aus der CI ist die
  Dev-App „Lamella Dev“ mit eigenem Datenordner und eigenem Eintrag im Schlüsselbund (#17).

### 0.3.0 (2026-12-07)

Die erste veröffentlichte Version, noch unter dem Namen „Open Review Tool“: der ganze Ablauf eines Scoping
Reviews nach JBI von der Suche über Screening, Volltexte und Charting bis zum Bericht, dazu die Vorlagen
„Rapid Review“ und „State-of-the-Art-Review“, Austausch über signierte Pakete, Deutsch und Englisch.
