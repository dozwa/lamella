# Reifegrad: Alpha, Beta, 1.0

Stand 12.12.2026. Diese Datei legt fest, was die Bezeichnungen „Alpha“ und
„Beta“ bei Lamella bedeuten und woran der Wechsel hängt. Lamella ist zurzeit **Alpha** und geht in den
Alpha-Test; die App nennt den Stand unten in der Seitenleiste.

## Woran sich die Festlegung orientiert

Eine allgemeingültige Schwelle gibt es nicht: Jedes Projekt legt seine Kriterien selbst fest. Aus den
verbreiteten Modellen lassen sich aber fünf Regeln ablesen.

1. **Kriterien vorab und prüfbar aufschreiben.** Kubernetes verlangt für jede Funktion schriftliche Kriterien je
   Stufe, bevor sie beginnt; für die letzte Stufe gilt nur „alles, was die Beta an Rückmeldungen ergeben hat,
   ist erledigt“.
2. **Beta heißt: fertig im Umfang, in fremden Händen erprobt.** Klassisch endet die Alpha mit dem Ende neuer
   Funktionen; die Beta ist die Erprobung durch Leute außerhalb des Projekts.
3. **Der Unterschied liegt bei den Daten.** Drupal rät von Alphas im Betrieb ab, weil Daten verloren gehen
   können und kein Weg zur nächsten Fassung zugesagt ist; eine Beta setzt ein stabiles Datenmodell und einen
   Aktualisierungsweg voraus.
4. **Eine Stufe ist ein Versprechen, kein Lob.** Google beschreibt seine Stufen über das, was zugesagt wird
   (Zugang, Unterstützung), nicht über Vollständigkeit. Die britische Verwaltung trennt geschlossene und
   öffentliche Beta und verlangt vor der öffentlichen eine Prüfung der Barrierefreiheit.
5. **Keine Dauer-Beta.** Kubernetes befristet Betas. Semantic Versioning sagt für `0.y.z`, dass sich alles
   ändern darf, und rät zu 1.0, sobald die Software im Ernst eingesetzt wird.

Für Lamella folgt daraus: Der Umfang ist nach eigener Einschätzung zu etwa 95 % da (alle Meilensteine des
Umsetzungsplans sind umgesetzt; das Rückschreiben nach Zotero ist gestrichen). Ob er vollständig ist, kann aber nur der Alpha-Test zeigen. Dazu
fehlen die Zusage zu den Daten und die Erprobung durch andere.

## Zeitplan

| Stufe | Zeitraum |
| --- | --- |
| Alpha-Test | Dezember 2026 bis März 2027 |
| Beta | ab April 2027 |
| 1.0 | Oktober 2027, sechs Monate nach Beginn der Beta |

Die Daten sind das Ziel, die Kriterien unten entscheiden. Ist ein Kriterium zum Termin offen, verschiebt sich
der Wechsel, oder das Kriterium wird hier ausdrücklich geändert; stillschweigend entfällt keines.

## Was jede Stufe zusagt

| | Alpha (jetzt) | Beta | 1.0 |
| --- | --- | --- | --- |
| Für wen | Wer ausprobieren will und Rückmeldung gibt | Teams, die ein echtes Review damit durchführen | Alle |
| Review-Dateien | Jede Version öffnet ältere Dateien, zugesagt ist es nicht | Zugesagt und getestet: Jede Version öffnet alle Dateien seit der ersten Beta | wie Beta, seit 1.0 dauerhaft |
| Austausch im Team | Alle müssen dieselbe Version haben, sobald eine neue Ereignisart dazukommt | Eine neue Ereignisart wird eine Version vorher angekündigt; die App sagt, wer aktualisieren muss | wie Beta |
| Funktionen | Kommen und ändern sich | Neue nur noch als „experimentell“; Bestehendes ändert sich nicht ohne Not | stabil |
| Fehler | Werden gelesen | Antwort innerhalb einer Woche; Fehler mit Datenverlust gehen vor allem anderen | wie Beta |
| Versionen | Mehrere am Tag möglich | Höchstens eine in der Woche, außer bei Datenverlust oder Sicherheit | nach Bedarf |

## Alpha-Test

Der Alpha-Test beantwortet eine Frage: **Sind die Funktionen vollständig?** Ob sie fehlerfrei sind, beantwortet
er nicht; das ist Sache der Beta.

- Ein Testdurchlauf ist ein Review, das ein Mensch mit der veröffentlichten App vom Einrichten bis zum Bericht
  durchführt und dabei festhält, was fehlt oder ihn aufhält.
- Die Durchläufe sind unabhängig: verschiedene Personen, die nicht an der Entwicklung beteiligt sind und
  einander nicht anleiten.
- Erst nach **drei** solchen Durchläufen gilt der Umfang als geprüft. Was sie als fehlend melden, wird
  umgesetzt oder ausdrücklich abgelehnt; Fehler werden gesammelt und nach Schwere behoben.

## Von Alpha zu Beta

Alle Punkte müssen erfüllt sein. Was als „experimentell“ gekennzeichnet ist (zurzeit EndNote, Citavi, JabRef),
zählt nicht mit.

**Umfang**

- [ ] Drei unabhängige Testdurchläufe sind abgeschlossen, und was sie als fehlend gemeldet haben, ist umgesetzt
  oder ausdrücklich abgelehnt.

**Daten**

- [ ] Im Repository liegen Review-Dateien aus jeder veröffentlichten Version ab 0.6.0, und ein Test öffnet,
  prüft und liest sie mit dem aktuellen Kern.
- [ ] Sicherung und Wiederherstellung sind einmal an einem echten Review durchgespielt und im Wiki beschrieben.
- [ ] Kein offener Fehler, bei dem Entscheidungen verloren gehen, falsch gezählt oder trotz Verblindung
  sichtbar werden.

**Richtigkeit**

- [ ] Ein veröffentlichtes Review mit offenen Daten ist in der App nachgebaut; die Zahlen des Flussdiagramms
  stimmen überein (#13, Teil A).
- [ ] Die Referenzwerte der Übereinstimmungsmaße sind in `docs/pruefung.md` belegt (vorhanden).

**Erprobung**

- [ ] Ein echtes Review ist mit der veröffentlichten App von Import bis Bericht durchgeführt, mit mindestens
  zwei Personen über Austauschdateien oder gemeinsamen Ordner.
- [ ] Mindestens ein Team, an dem der Entwickler nicht beteiligt ist, hat eine Screening-Stufe abgeschlossen.
- [ ] Windows und Linux sind je einmal von einem Menschen am Gerät durchgespielt: installieren, Review anlegen,
  Paket tauschen, aktualisieren.
- [ ] Das Update aus der App hat auf allen drei Systemen über zwei aufeinanderfolgende Versionen funktioniert.

**Drumherum**

- [ ] Datenschutzerklärung und Nutzungsbedingungen sind keine Entwürfe mehr; die Webseite hat ein Impressum.
- [ ] Das Wiki beschreibt den Stand der App, mit aktuellen Bildschirmfotos.
- [ ] Die Hauptwege (Screening, Konflikte, Formular) sind einmal nur mit der Tastatur und einmal mit
  VoiceOver durchgegangen; was nicht geht, steht in `docs/abweichungen.md`.
- [ ] `SECURITY.md` nennt, wie man eine Sicherheitslücke meldet.

Die erste Beta bekommt die Version **0.9.0**.

## Von Beta zu 1.0

- [ ] Alles, was während der Beta gemeldet wurde, ist erledigt oder ausdrücklich abgelehnt.
- [ ] Drei Monate ohne Fehler mit Datenverlust.
- [ ] Mindestens drei fremde Reviews haben mit Lamella das Volltext-Screening abgeschlossen.
- [ ] Die Simulation mit offenen Daten aus #13 (Teil B) ist durchgeführt. Die Nutzerstudie (Teil C) ist keine
  Voraussetzung für 1.0; sie braucht mit Ethikvotum und Auswertung länger als die Beta.
- [ ] Nichts Wesentliches ist mehr „experimentell“: entweder geprüft oder entfernt.

Die Beta ist auf sechs Monate angelegt. Ist 1.0 dann nicht erreicht, wird diese Datei überarbeitet statt die
Beta stillschweigend zu verlängern.

## Quellen

- Kubernetes: [Moving Forward From Beta](https://kubernetes.io/blog/2020/08/21/moving-forward-from-beta/),
  [KEP-5241](https://www.kubernetes.dev/resources/keps/5241/)
- Drupal: [Alpha, Beta und Release Candidates](https://www.drupal.org/docs/8/understanding-drupal-version-numbers/what-are-alpha-and-beta-releases-and-release-candidates),
  [Entwicklungszyklus](https://www.drupal.org/core/dev-cycle)
- Google: [Testphasen und allgemeine Verfügbarkeit](https://support.google.com/a/answer/11202276)
- GOV.UK Service Manual: [Alpha](https://www.gov.uk/service-manual/phases/alpha),
  [Beta](https://www.gov.uk/service-manual/agile-delivery/how-the-beta-phase-works)
- [Semantic Versioning](https://semver.org/spec/v1.0.0.html)
- [repostatus.org](https://www.repostatus.org/)
- Harvey Mudd College: [Release Phases and Criteria](https://www.cs.hmc.edu/courses/2009/fall/cs121/supp/relphases.html)
