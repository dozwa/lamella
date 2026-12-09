# Logo „Lamella“

Name des Werkzeugs: **Lamella**. Lamellen heißen die Hornplättchen im Schnabel des Flamingos,
mit denen er Nahrung aus großen Wassermengen filtert, so wie das Screening die relevanten Quellen aus
vielen Treffern. Die Brille verbindet das Motiv mit dem Erdmännchen von queskat.

Die Bilder sind KI-generierte Entwürfe (Raster). Im Einsatz sind bisher: das App-Icon (aus `lamella-icon.jpg`
ausgeschnitten, Ecken freigestellt, in `app/src-tauri/icons` und als `app/public/logo.png` auf dem
Startbildschirm) und die waagerechte Marke im README. Bis 64 px (Mac-Icon in 16 und 32 pt, `32x32.png`,
`app/public/favicon.png`) steht das vereinfachte Motiv aus `lamella-favicon.jpg`, darüber das ausgearbeitete. Der Schriftzug in der App ist gesetzt, kein Bild.

| Datei | Inhalt |
|---|---|
| `lamella-logo.jpg` | Wort-Bild-Marke, gestapelt |
| `lamella-logo-horizontal.jpg` | Wort-Bild-Marke, waagerecht (Kopfzeile, README) |
| `lamella-icon.jpg` | App-Icon |
| `lamella-favicon.jpg` | App-Icon, vereinfacht (ohne Konturen und Wellen) für kleine Größen |
| `lamella-markenblatt.png` | Übersicht mit Varianten und Farben |

## Offen

- Favicon: Das vereinfachte Motiv ist im Einsatz; bei 16 px bleibt die Brille kaum erkennbar.
- App-Icon: Kopf, Brille und Schnabel verschwimmen, der Hals aus dem oberen Rand wirkt wie ein Schlauch.
- Die Lamellen selbst sind nirgends zu sehen.
- Untertitel schwarz, Schriftzug petrol: angleichen.
- Farbwerte im Markenblatt sind von der KI geschätzt (#FF857B, #0B434B, #227B84, #FBF9F4);
  im Bild nachmessen, bevor sie in `app/src/styles.css` übernommen werden.
- Vektorisieren (SVG) und Schriftzug mit echter Schrift setzen.
- Name noch nicht in Markenregistern (DPMA, EUIPO) geprüft.
