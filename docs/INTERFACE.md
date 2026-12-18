# Oberfläche: Regeln

Lamella gehört zur selben Familie wie queskat und folgt dessen Regeln (`queskat/docs/INTERFACE.md`).
Hier steht, was davon in diesem Fenster gilt und was es nur hier gibt. Wer eine Seite baut oder ändert, hält sich
daran; eine Abweichung kommt in die Tabelle am Ende, mit ihrem Grund.

## Formen

Jede Form ist ein Baustein in `app/src/ui.tsx`. Eine Seite baut keine eigene Fassung davon.

| Form | Baustein | Wofür |
| --- | --- | --- |
| Dialog | `Modal` | Eine Aufgabe mit Anfang und Ende. Das Fenster darunter ruht. |
| Meldung | `Done` | Etwas hat geklappt und hat einen nächsten Schritt. Bleibt, bis sie geschlossen wird. |
| Bestätigung | `Confirmed` | Etwas hat geklappt und braucht nichts weiter. Geht nach vier Sekunden von selbst. |
| Antwort auf einen Schritt | `Banner` mit `onClose` | Liegt über dem Inhalt, verschiebt nichts. Erfolg geht von selbst, Fehler bleibt. |
| Fehler, Hinweis | `Banner` | Steht dort, wo es geschah: Fehler rot, Hinweis im Gelb des Markers. |
| Arbeitszeichen | `Working` | Alles, was länger als eine Sekunde dauert. |
| Erklärung mit zweiter Ebene | `More` | Die erste Zeile steht immer da, der Rest öffnet sich darunter. |
| Kleines Panel | `Popover` | Einzelheiten zu einer Stelle, ohne die Seite zu verlassen. |
| Gruppe | `Group`, `Row` | Zusammengehörige Einstellungen oder Einträge in einem Kasten. |
| Marke | `Pill` | Der Zustand einer Sache in einem Wort. |
| Kennzahl | `Stat` | Eine Zahl, um die es an dieser Stelle geht. |
| Schritte | `StepList` | Was man der Reihe nach tut: Erledigtes mit Haken, der nächste Schritt aufgeklappt. |
| Begleiter | `Companion` | Ein Panel rechts neben der Seite, das bleibt, während man in ihr arbeitet (das Lernmodul). Es sperrt nichts und liegt über nichts; eingeklappt ist es ein Streifen mit dem Stand. |

## Verhalten

**Dialog.** Der Titel sagt, was getan wird. Im Fuß steht genau ein gefüllter Knopf, benannt nach dem, was er tut
(„Anlegen“, nicht „OK“), links daneben „Abbrechen“. Ein Dialog, in dem jede Änderung sofort gilt, hat nur
„Fertig“. Esc ist „Abbrechen“. Der Fokus geht beim Öffnen ins erste Feld (ohne Feld: auf den Titel), bleibt im
Dialog und kehrt beim Schließen dorthin zurück, woher er kam. Ein Klick neben den Dialog schließt ihn nicht: Was
jemand eingetragen hat, geht nicht durch einen Fehlklick verloren. Ein Kreuz zum Schließen gibt es nicht.

**Meldung und Bestätigung.** Der Titel nimmt das Wort des Knopfes auf: „Exportieren“ ergibt „Exportiert“. Ein
Fehler wird nie als Meldung oder Bestätigung gezeigt.

**Arbeitszeichen.** Es sagt in Worten, was getan wird („Fragt Crossref …“), zeigt, wie weit es ist, wo sich
zählen lässt, und bietet „Anhalten“, wo es lange dauern kann. Ein ausgegrauter Knopf allein ist kein
Arbeitszeichen: Er sagt „geht nicht“, nicht „arbeitet“.

**Gesperrter Knopf.** Neben einem Knopf, der gerade nicht geht, steht der Grund (`.why`), nicht erst im Tooltip.

**Erklärungen.** Ein Satz, höchstens zwei, sagt, was man zum richtigen Handeln wissen muss: was an wen geht, was
sich nicht zurücknehmen lässt. Was man einmal wissen oder nachschlagen will, steht hinter „Mehr“. Wozu jemand
zustimmt, steht nie dahinter. Eine dritte Ebene gibt es nicht; mehr gehört in die Leitlinie („?“).

**Begleiter.** Er steht auf dem Tisch wie die Seitenleiste, ohne Schatten, und gehört zum offenen Review. Was
er sagt, entscheidet der Kern; er selbst ändert nichts am Review. Auf Seiten, die die ganze Breite brauchen
(Screening, Formulareintrag), steht er zuerst eingeklappt; wer ihn aufklappt, behält das für diese Art Seite.
Der Fokus-Modus blendet ihn aus.

**Felder.** Die Bezeichnung steht über dem Feld, der Formhinweis klein und grau darunter (`.field`). Ein falscher
Eintrag bekommt einen roten Rand und seinen Grund in Rot an derselben Stelle.

**Texte.** Knöpfe sagen, was geschieht. Eine Handlung behält ihren Namen durch den ganzen Weg. Bezeichnungen
stehen nicht in Versalien, und Angaben nebeneinander werden nicht mit Mittelpunkten verkettet.

## Aussehen

Alle Werte stehen im Kopf von `app/src/styles.css`. Darunter schreibt keine Regel eine Farbe, Größe oder Rundung
selbst.

**Zwei Tinten.** Was Menschen schreiben, entscheiden und tun, steht in Tinte (`--ink`). Was von der KI kommt,
steht im Blau des Korrekturstifts (`--pencil`), und Blau wird für nichts anderes benutzt. Rot (`--red`) ist für
das, was wartet oder schiefging, Grün (`--ok`) für Erledigtes, das Gelb des Markers (`--marker`) für Hinweise.

**Entscheidungsfarben.** Das gibt es nur hier: `--c-inc` Einschluss, `--c-may` vielleicht, `--c-cla` Klärung,
`--c-dis` Widerspruch, `--c-exc` Ausschluss, `--c-pen` offen. Sie stehen nur an Entscheidungen und ihren
Zählungen (Abstimmknöpfe, Punkte in der Liste, Balken, Schlagworte der Kriterien), nie für Erfolg oder Fehler
eines Arbeitsschritts und nie für den Zustand einer Station. Die Palette für Farbfehlsichtigkeit ersetzt nur sie.

**Hauptknopf.** In einem Dialog und auf einer Seite ist ein Knopf gefüllt: der, der die Aufgabe tut. Er trägt
die Akzentfarbe; ohne eigene Wahl ist das die Tinte. Blau steht nicht zur Wahl. Der wichtigste Knopf einer
Gruppe auf der Seite ist kräftig umrandet statt gefüllt, damit er dem der Seite nicht den Rang nimmt.

**Schrift.** Hanken Grotesk für die Bedienung, Literata für Titel und für das, was gelesen wird (Titel und
Abstract eines Eintrags, Name eines Reviews, Name einer Station, große Zahlen). Fünf Größen (`--size-mark`,
`--size-small`, `--size-aside`, `--size-ui`, `--size-lead`) und vier Titelgrößen. Bezeichnungen und Namen haben
das Gewicht 650.

**Form.** Drei Rundungen: `--radius` für Bedienelemente und Kästen, `--radius-card` für Dialoge und Panels,
`--radius-small` für kleine Zeichen in einer Zeile. Ganz rund sind nur Chips, Zähler und Punkte. Schatten haben
nur Dinge, die über der Seite liegen (`--lift`, `--lift-small`).

**Fläche.** Die Seite ist Papier (`--page`), Seitenleiste und Kästen in der Seite liegen auf dem Tisch
(`--desk`). Listen stehen auf der Seite und werden durch Linien getrennt; ein Kasten ist nur, was in sich
abgeschlossen ist (eine Runde, eine Gruppe von Einstellungen).

**Einstellungen.** Hell und dunkel, Akzentfarbe, Palette, Schriftgröße (Faktor für die ganze Oberfläche), Dichte
und die Kennfarbe eines Reviews bleiben wählbar und wirken über `data-*`-Attribute am Wurzelelement.

**Bewegung.** Nur als Antwort auf eine Handlung oder als Arbeitszeichen. `prefers-reduced-motion` schaltet sie ab.

## Begriffe

Ein Begriff je Sache, überall gleich:

| Begriff | Bedeutung |
|---|---|
| Include, Maybe, Exclude | die drei Entscheidungen, auch in deutscher Oberfläche englisch (`DECISION_LABEL` in `shared.ts`); nie „Vielleicht“ |
| Konflikt | Stimmen zu einem Eintrag weichen voneinander ab |
| Nicht entscheidbar | eine Person hat den Eintrag mit „Zur Klärung“ markiert |
| Rückmeldung | die Datei, die ein Mitglied der Leitung schickt; der Vergleich eigener Entscheidungen mit der Lösung eines Lernmoduls heißt deshalb „Vergleich mit der Referenz“ |
| Lernmodul, Übungsreview | das Lernmodul ist die Folge der Schritte, das Übungsreview das Review, an dem man sie tut; englisch „tutorial“ und „practice review“ |
| Klärung | der Bereich auf der Stufenseite, in dem Konflikte und nicht entscheidbare Einträge gelöst werden; „Gründe uneinig“ steht dort getrennt und hält nichts auf |
| Review | das Projekt in der App („das Review“); als Quellenart eines Umbrella Reviews kommt das Wort nur aus der Vorlage |
| Eintrag, Quelle | Begriffe der Vorlage (`term`), Einzahl und Mehrzahl getrennt |

Zahlen und Begriffe:

- Eine Zahl vor einem Wort steht in Einzahl oder Mehrzahl: `tn` für feste Wörter, `counted` (`api.ts`) für Begriffe der Vorlage, im Kern ein `match` auf 1.
- Ein Begriff der Vorlage steht in Sätzen in der Mehrzahl („alle eingeschlossenen {sources}“), weil das Genus der Einzahl je Vorlage wechselt („die Studie“, „das Review“).
- Rohschlüssel erscheinen nie: Jede Prüfung des Kerns hat ihre Beschriftung in `CHECK_LABEL` (ein Test prüft das), jeder Enum-Wert seine Tabelle.

## Bekannte Abweichungen

| Wo | Was | Stand |
| --- | --- | --- |
| Erfolg eines Schritts | Kommt außer beim Reproduktionspaket (`Done`) und beim Kopieren (`Confirmed`) als `Banner` über dem Inhalt. | bleibt: Die meisten Schritte haben keinen nächsten Schritt, und das Band verschiebt nichts. |
| Anhalten | Nur die Crossref-Prüfung und das Laden eines Thesaurus lassen sich anhalten; Abgleich, Zeitstempel und Zotero nicht. | offen, sie dauern selten lange |
| Gesperrte Knöpfe | Kein Grund, wo er sich von selbst ergibt (erstes oder letztes Element, leeres Feld direkt daneben). | bleibt |
| Frage nach den Nutzungszahlen | Drei Haken, keiner vorgewählt; „In das Angekreuzte einwilligen“ ist gefüllt, aber erst mit einem Haken aktiv, und keine Eingabetaste; Schließen heißt „Nichts senden“. Was ein Haken sendet, steht neben ihm und nicht hinter „Mehr“. | bleibt: Eine Einwilligung darf nichts vorwählen, und was man einwilligt, gehört nicht hinter „Mehr“ (wie QuesKat). |
| Zustimmung zu den Nutzungsbedingungen | Ein eigener Bildschirm vor allem anderen statt eines Dialogs, mit einem Haken, ohne den „Zustimmen und weiter“ nicht geht; der andere Weg beendet die App. | bleibt: Ohne Zustimmung gibt es nichts zu tun (wie QuesKat). |
| Registrierung als Markdown, Ampelgrafik | „Original · Übersetzung“ und „Quelle · Eintrag“ behalten den Mittelpunkt: Das sind Ausgaben, kein Fenster. | bleibt |
