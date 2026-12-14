# Landingpage

Die Webseite https://lamella.dorianzwanzig.de: feste Dateien in `html/` (deutsch, englisch unter `html/en/`),
ausgeliefert von einem nginx in einem Container. Hier ist die Quelle; auf dem Server wird nichts von Hand geändert.

## Ausrollen

Der Ordner liegt auf dem Server unter `/root/lamella-site` (`hetzner` ist der Name in der SSH-Konfiguration). Aus dem
Hauptordner des Repos:

```bash
rsync -rtp --delete --exclude README.md site/ hetzner:/root/lamella-site/
ssh hetzner 'cd /root/lamella-site && docker compose pull -q && docker compose up -d --force-recreate'
```

Sind nur Seiten geändert, genügt der erste Befehl.

Updates von nginx holt `update.sh` auf dem Server, sonntags um 04:10 (`/etc/cron.d/update-lamella-site`, Protokoll in
`/var/log/update-lamella-site.log`).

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

## Bei einer neuen Version von Lamella

In `html/index.html` und `html/en/index.html` stehen Versionsnummer, Datum und die Adressen der Downloads.

## Datenschutz

Cloudflare verschleiert sonst E-Mail-Adressen mit einem Skript, das die Seite nicht zulässt; `<!--email_off-->`
um die Adresse verhindert das. nginx führt kein Protokoll der Aufrufe, so steht es in `html/datenschutz.html`. Wer
daran etwas ändert, ändert auch die Erklärung und ihr Datum.
