# Datenschutzerklärung von Lamella

Entwurf vom 10.12.2026, noch nicht rechtlich geprüft.

## Verantwortlich

Dorian Zwanzig\
c/o Hochschule für nachhaltige Entwicklung Eberswalde (HNEE)\
Schicklerstraße 5, 16225 Eberswalde, Deutschland

Kontakt für Fragen und Auskunft: dorianzwanzig@gmail.com

## Kurz gesagt

Lamella hat keinen Server und kein Konto. Reviews, Entscheidungen, Volltexte und Ihr Schlüssel liegen auf
Ihrem Computer. Der Hersteller erhält von der App nur dann etwas, wenn Sie einwilligen: ein Lebenszeichen
bei jedem Start (siehe „Lebenszeichen beim Start“). Ohne Ihre Einwilligung bekommt er nichts: keine
Nutzungszahlen, keine Fehlerberichte. Von sich aus fragt die App sonst nur nach Updates (abschaltbar, siehe
unten); jeder andere Abruf geschieht erst, wenn Sie die Funktion selbst auslösen oder dafür einen Dienst
eingerichtet haben.

## Was auf Ihrem Computer liegt

- **Reviews:** je Review eine Datei im Datenordner der App. Sie enthält die bibliografischen Einträge, alle
  Entscheidungen als signierte Ereignisse und die Namen der Mitglieder.
- **Ihr Schlüssel:** im Schlüsselbund von macOS, unter „open-review-tool“. Mit ihm signiert die App Ihre
  Entscheidungen. Der API-Schlüssel einer KI liegt ebenfalls dort.
- **Einstellungen** und, falls Sie sie laden, die Verzeichnisse der Thesauri.
- **Volltexte** bleiben, wo Sie sie abgelegt haben: in Ihrem Ordner oder in Zotero. Die App liest sie und
  ändert sie nicht.

Die App ist keine Datensicherung. Wer Ihren Computer oder Ihre Sicherung hat, hat diese Dateien.

## Was Sie selbst weitergeben

Zusammenarbeit läuft über Dateien, die Sie selbst verschicken oder in einen gemeinsamen Ordner legen.

- **Identitätsdatei:** Ihr Name und Ihr öffentlicher Schlüssel.
- **Pakete und Rückmeldungen:** Einträge, Ereignisse und die Namen der Mitglieder. Während einer verblindeten
  Stufe enthält ein Paket nur die Stimmen der Person, die es bekommt. Jede dieser Dateien ist für genau eine Person
  verschlüsselt; lesbar bleiben wie im gemeinsamen Ordner nur Kennungen, keine Namen und keine Inhalte.
- **Gemeinsamer Ordner:** Jede Datei dort ist für genau eine Person verschlüsselt. Lesbar bleiben die Kennung
  des Reviews und die pseudonymen Kennungen von Absender und Empfänger. Wer den Ordner betreibt (Hochschule,
  Cloud-Anbieter), sieht, dass und wann Dateien ausgetauscht werden.
- **Reproduktionspaket:** für die Veröffentlichung gedacht. Es enthält alle Ereignisse mit pseudonymen
  Kennungen, aber keine Namen und keine Abstracts. Wer weiß, wer im Team war, kann Kennungen unter Umständen
  Personen zuordnen: Die Entscheidungen einer Person sind dann nachlesbar. Klären Sie das im Team, bevor Sie
  ein Paket veröffentlichen.

Für das, was Ihr Team austauscht und veröffentlicht, sind Sie und Ihr Team selbst verantwortlich.

## Abrufe bei anderen Diensten

Jeder dieser Abrufe geht direkt von Ihrem Computer an den genannten Dienst. Der Dienst sieht dabei wie bei
jeder Anfrage Ihre Internetadresse. Der Hersteller von Lamella ist nicht beteiligt und erfährt nichts davon.

| Funktion | Wann | Was gesendet wird | An wen |
|---|---|---|---|
| KI-Vorschlag im Screening | wenn Sie einen Vorschlag anfordern | Titel und Fragestellung des Reviews, Kriterien, Begriffe aus dem Begriffsverzeichnis, Titel und Abstract des Eintrags, auf Wunsch weitere Publikationsangaben; Ihr API-Schlüssel | der Dienst, dessen Adresse Sie eingetragen haben |
| KI-Vorschlag zur Extraktion | wenn Sie einen Vorschlag anfordern | wie oben, dazu die Felder des Formulars und der Text des Volltexts | derselbe Dienst |
| Bewertung durch die KI für die Relevanzsortierung „KI-Vorwissen“ (nur die Leitung) | wenn Sie auf der Seite einer Stufe „Bewerten lassen“ wählen | wie beim KI-Vorschlag im Screening, für jeden Eintrag der Stufe; Ihr API-Schlüssel | derselbe Dienst |
| Bedeutungsvektoren für die Relevanzsortierung „semantisch“ | wenn Sie auf der Seite einer Stufe „Berechnen“ wählen | Titel und Abstract jedes Eintrags der Stufe, der Name des Modells; Ihr API-Schlüssel | derselbe Dienst |
| Prüfung auf Rückzüge und Korrekturen | wenn die Leitung die Prüfung startet | die DOIs der geprüften Einträge | Crossref (`api.crossref.org`) |
| Registrierung einlesen | wenn die Leitung eine Registrierung von OSF einliest | die Kennung der Registrierung | OSF, Center for Open Science (`api.osf.io`) |
| Zeitstempel | wenn ein Dienst eingetragen ist: beim Registrieren, beim Schließen einer Stufe, vor einem Reproduktionspaket, beim Öffnen des Bereichs „Nachweis“ (wenn ein Stempel aussteht) und auf Knopfdruck | ein Hashwert über den Stand des Logs, sonst nichts | der Zeitstempeldienst, dessen Adresse Sie eingetragen haben |
| Thesaurus laden | wenn Sie MeSH oder AGROVOC laden | nichts außer der Anfrage nach der Datei | U.S. National Library of Medicine (`nlmpubs.nlm.nih.gov`) oder FAO (`agrovoc.fao.org`) |
| Suche nach Updates | bei jedem Start der veröffentlichten App, solange „Beim Start nach Updates suchen“ eingeschaltet ist, und auf Knopfdruck | nichts außer der Anfrage nach einer Datei; keine Version, keine Kennung, nichts über Ihre Reviews | GitHub (`raw.githubusercontent.com`) |
| Update installieren | wenn Sie im Dialog „Installieren und neu starten“ wählen | nichts außer der Anfrage nach der Datei der neuen Version | GitHub (`github.com` und die Server, von denen GitHub Dateien ausliefert) |
| Lebenszeichen beim Start | bei jedem Start der veröffentlichten App, nur mit Ihrer Einwilligung | Nummer der Installation, Version der App, Art des Systems (siehe unten), verschlüsselt | der Dienst des Herstellers (`usage-lamella.dorianzwanzig.de`) |
| Zotero | wenn Sie Volltexte aus Zotero zuordnen | Anfragen an Zotero auf Ihrem eigenen Computer (`127.0.0.1`) | niemand außerhalb Ihres Computers |

Mit einer KI auf dem eigenen Computer (etwa Ollama oder LM Studio) verlässt auch dabei nichts Ihren
Computer. Die Leitung kann KI-Vorschläge für ein Review ganz abschalten.

Die Anfragen an Crossref, OSF, den Zeitstempeldienst, die Thesauri, die Suche nach Updates und das Lebenszeichen nennen als Absender nur
„open-review-tool“, keinen Namen und keine E-Mail-Adresse.

**Volltexte und KI:** Bei der Extraktion geht der Text eines Volltexts an den KI-Dienst. Prüfen Sie, ob die
Lizenz des Volltexts und die Vereinbarung mit Ihrem Anbieter das zulassen.

## Seiten, die die App im Browser öffnet

„Fehler melden“, „Handbuch“, „Datenschutzerklärung“, „Nutzungsbedingungen“, „Stern auf GitHub“ und „Einen
Kaffee spendieren“ öffnen eine Seite in Ihrem Browser oder einen Entwurf in Ihrem Mailprogramm. Die App
sendet dabei nichts. Was Sie dort abschicken, geht an GitHub (GitHub, Inc., USA), an Buy Me a Coffee
(USA) oder als E-Mail an den Hersteller, nach den Bedingungen dieser Dienste.

Eine Fehlermeldung enthält, was Sie in den Dialog schreiben, die Version der App und von macOS und die Seite
der App, auf der Sie waren, ohne Kennungen von Reviews. Sie sehen den ganzen Text, bevor Sie ihn abschicken.
Ein Issue auf GitHub ist öffentlich.

Bei jedem zehnten Start fragt die App auf der Übersicht, ob Sie die Entwicklung unterstützen möchten. Den
Zähler dafür führt sie in einer Datei auf Ihrem Computer; gesendet wird er nicht.

## Lebenszeichen beim Start (nur mit Ihrer Einwilligung)

Damit der Hersteller sieht, ob und wie viel Lamella genutzt wird, fragt die App einmal auf der Übersicht, ob
sie bei jedem Start ein Lebenszeichen senden darf. Nichts ist vorgewählt, und ein Nein ändert nichts an dem,
was die App kann. Solange in dieser Erklärung noch Angaben fehlen (in doppelten eckigen Klammern), fragt die
App nicht und sendet nichts; eine Entwicklungsversion sendet nie.

Mit Ihrer Einwilligung sendet die App einmal bei jedem Start:

- eine Zufallszahl, die auf Ihrem Computer erzeugt wurde, als Sie eingewilligt haben (die Nummer der
  Installation). Sie ist nicht aus Ihrem Namen, Ihrem Computer oder sonst etwas über Sie abgeleitet;
- die Version der App;
- die Art des Systems, etwa „macos aarch64“ oder „windows x86_64“, ohne Version und ohne Namen des Rechners.

Nichts sonst: keine Namen, keine E-Mail-Adresse, nichts über Ihre Reviews, Dateien oder Entscheidungen. Genau
diese Nachricht zeigen die Einstellungen unter „Über Lamella“. Einwilligung und Nummer stehen in der Datei
`usage.json` im Datenordner der App; sie kommen in kein Review und in kein Paket.

**Unterwegs verschlüsselt:** Die App verschlüsselt die Nachricht mit einem öffentlichen Schlüssel des
Herstellers, bevor sie den Computer verlässt (Sealed Box wie in libsodium). Ein Dienst, der die Verbindung
vor dem Server entgegennimmt und weiterreicht, kann sie nicht lesen; geöffnet wird sie auf dem Server des
Herstellers, dort geprüft und gespeichert. Die Verschlüsselung verbirgt nicht, dass eine Nachricht gesendet
wurde, wann und von welcher Internetadresse.

Der Dienst des Herstellers speichert zu jeder Nachricht nur sie selbst und den Tag, an dem sie kam. Die
Internetadresse, von der sie kam, erreicht ihn wie bei jeder Anfrage; er speichert sie nicht und schreibt sie
in kein Protokoll. Auch an einer zufälligen Nummer lässt sich eine Installation wiedererkennen: Die Angaben
sind deshalb pseudonym, nicht anonym.

Auf dem Weg zum Server läuft jede Nachricht durch das Netz von Cloudflare (Cloudflare, Inc., 101 Townsend St.,
San Francisco, CA 94107, USA), das den Server vor Angriffen schützt und ihn aus dem Internet erreichbar macht.
Cloudflare sieht dabei, wie bei jeder Anfrage, die Internetadresse, von der die Nachricht kommt, den Zeitpunkt
und technische Angaben zur Verbindung, nicht aber den Inhalt der Nachricht: Der ist für den Server des
Herstellers verschlüsselt. Cloudflare verarbeitet diese Angaben im Auftrag des Herstellers
(Auftragsverarbeitung nach Art. 28 DSGVO, Cloudflares Data Processing Addendum), nach eigener Angabe in
Rechenzentren in den USA und in Europa und für begrenzte Zeit; eine feste Frist nennt Cloudflare dafür nicht.
Die Übermittlung in die USA stützt sich auf den Angemessenheitsbeschluss der EU-Kommission zum EU-US Data
Privacy Framework, unter dem Cloudflare zertifiziert ist. Der Hersteller ruft diese Angaben bei Cloudflare
nicht ab und führt sie mit den Lebenszeichen nicht zusammen. Die Hetzner Online GmbH, bei der der Server
steht, protokolliert zu einer Nachricht nichts.

Die Lebenszeichen werden auf einem Server der Hetzner Online GmbH in Deutschland 365 Tage lang gespeichert
und danach gelöscht. Verschlüsselte Sicherungskopien auf demselben Server enthalten sie noch bis zu 14 Tage
länger; danach sind sie auch dort gelöscht. Sie dienen nur der Entwicklung von Lamella und werden an andere
als die hier genannten Stellen nicht weitergegeben.

**Abschalten:** in den Einstellungen unter „Über Lamella“, Schalter „Lebenszeichen beim Start“. Von da an
sendet die App nichts mehr, und die Nummer der Installation wird von Ihrem Computer gelöscht; schalten Sie es
wieder ein, entsteht eine neue.

## Geplant: freiwillige Nutzungsdaten

Noch nicht eingebaut. Später sollen Sie zusätzlich, gesondert und nur wenn Sie es einschalten, Nutzungsdaten
teilen können, damit wir die App technisch verbessern können: welche Funktionen wie oft genutzt werden, wie
lange Vorgänge dauern und welche Fehler auftreten. **Nie die Inhalte:** keine Titel, Abstracts, Kriterien,
Entscheidungen, Volltexte, Namen oder Kennungen von Reviews. Bevor eine Version der App etwas davon sendet,
steht in dieser Erklärung genau, welche Angaben gesendet werden, an welchen Server, wie lange sie gespeichert
werden und wie Sie es abschalten.

## Rechtsgrundlage

Das Lebenszeichen beim Start sendet die App nur mit Ihrer Einwilligung (Art. 6 Abs. 1 lit. a DSGVO; für das
Speichern und Auslesen der Nummer der Installation auf Ihrem Computer § 25 Abs. 1 TDDDG). Sie können sie
jederzeit widerrufen; was bis dahin gesendet wurde, bleibt davon unberührt. Sonst erhält der Hersteller durch
die App keine personenbezogenen Daten. Schreiben Sie ihm eine
E-Mail oder ein Issue, verarbeitet er Ihre Angaben, um zu antworten und den Fehler zu beheben (Art. 6 Abs. 1
lit. f DSGVO); E-Mails werden gelöscht, wenn das Anliegen erledigt ist. Für die Abrufe bei anderen Diensten
gelten deren Datenschutzerklärungen und, wo es eine gibt, Ihre Vereinbarung mit dem Dienst.

## Ihre Rechte

Soweit der Hersteller Daten von Ihnen hat (Lebenszeichen, eine E-Mail, ein Issue), haben Sie das Recht auf
Auskunft, Berichtigung, Löschung, Einschränkung, Datenübertragbarkeit, Widerspruch und auf Beschwerde bei einer
Datenschutzaufsichtsbehörde. Um gesendete Lebenszeichen löschen zu lassen, nennen Sie die Nummer der
Installation; die Einstellungen zeigen sie, solange die Einwilligung besteht. Sie werden dann sofort aus der
Datenbank gelöscht und sind nach spätestens 14 Tagen auch aus den Sicherungskopien verschwunden.

## Änderungen

Eine neuere Version der App kann eine neuere Erklärung mitbringen, etwa wenn die geplanten freiwilligen
Nutzungsdaten dazukommen. Die gültige Fassung liegt im Repository unter `docs/DATENSCHUTZ.md`.
