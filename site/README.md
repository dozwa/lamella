# Landingpage

Die Webseite https://lamella.dorianzwanzig.de: feste Dateien in `html/` (deutsch, englisch unter `html/en/`),
ausgeliefert von einem nginx in einem Container. Hier ist die Quelle; auf dem Server wird nichts von Hand geändert.

## Wie eine Änderung auf die Seite kommt

1. **Bei einem Release von selbst.** Wird der Entwurf veröffentlicht, trägt `.github/workflows/website.yml` auf `dev`
   Versionsnummer, Datum und Downloads ein (`scripts/website.py`; fehlt dem Release eine der Dateien, bricht er ab)
   und legt `site/html` auf den Branch `website`. Mit hinaus geht, was auf `dev` sonst an den Seiten geändert ist.
2. **Geänderte Texte ohne Release:** auf `dev` committen und pushen, dann Actions ▸ Webseite ▸ Run workflow, oder aus
   einem Klon `scripts/publish-website.sh`.

Der Server holt den Branch alle zehn Minuten ab (`server/fetch.sh`). GitHub hat keinen Zugang zum Server: Es gibt
weder einen Schlüssel noch einen offenen Port dafür. Der Abruf läuft als eigener Benutzer `lamella-site`, der nur
`/srv/lamella-site/html` und `/srv/lamella-site/repo` schreiben darf, und nimmt nur gewöhnliche Dateien an. Ob er lief: `journalctl -t lamella-site`.

Steht irgendwann nicht mehr „eine Alpha“ auf der Seite, ist das ein Text wie jeder andere und wird von Hand geändert.

## Den Container ändern

`compose.yaml`, `nginx.conf` und `server/` kommen nicht von selbst auf den Server (`hetzner` ist der Name in der
SSH-Konfiguration). Aus dem Hauptordner des Repos:

```bash
rsync -rtp --delete --exclude README.md --exclude html site/ hetzner:/root/lamella-site/
ssh hetzner sh /root/lamella-site/server/install.sh
```

`install.sh` legt den Benutzer an, richtet `/srv/lamella-site` und `/etc/cron.d/lamella-site` ein und startet den
Container neu. Updates von nginx holt `server/update.sh` sonntags um 04:10.

## Trennung vom Server

`compose.yaml` hält den Container vom übrigen Server fern: kein root, nichts beschreibbar, kein Port am Server und
ein eigenes, geschlossenes Netz `lamella-site-edge`, in dem sonst nur der Cloudflare-Tunnel hängt. Der Tunnel ist in
`/root/mein-server/docker-compose.yml` in dieses Netz eingetragen; sein Diagnose-Port lauscht nur auf `127.0.0.1`.

Prüfen, dass der Container nichts erreicht (jede Zeile muss „zu“ melden):

```bash
ssh hetzner 'docker exec -i lamella-site-web-1 sh' <<'E'
for z in 1.1.1.1:443 157.90.29.50:22 172.17.0.1:22 172.18.0.1:22 169.254.169.254:80 mein-server-tunnel-1:20241; do
  nc -z -w 3 ${z%:*} ${z#*:} 2>/dev/null && echo "OFFEN $z" || echo "zu    $z"
done
E
```

## Suchmaschinen

`sitemap.xml` nennt beide Startseiten, `robots.txt` verweist darauf (Cloudflare setzt eigene Regeln für KI-Crawler davor).
Im Kopf jeder Startseite stehen die Angaben für geteilte Links (`og:…`, Bild `img/vorschau-<Sprache>.jpg`, 1200 × 630)
und für Suchmaschinen (`application/ld+json`). Wer Titel oder Beschreibung ändert, ändert sie dort mit. Impressum und
Datenschutz stehen auf `noindex` und deshalb nicht in der Sitemap.

## Datenschutz

Cloudflare verschleiert sonst E-Mail-Adressen mit einem Skript, das die Seite nicht zulässt; `<!--email_off-->`
um die Adresse verhindert das. nginx führt kein Protokoll der Aufrufe, so steht es in `html/datenschutz.html`. Wer
daran etwas ändert, ändert auch die Erklärung und ihr Datum.
