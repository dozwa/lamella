#!/bin/sh
# Holt das neueste nginx-Image und startet die Landingpage nur dann neu, wenn es ein neues gibt.
# Läuft auf dem Server sonntags um 04:10 (/etc/cron.d/lamella-site). Meldungen: journalctl -t lamella-site
cd /root/lamella-site || exit 1
docker compose pull -q && docker compose up -d 2>&1
sleep 3
docker exec lamella-site-web-1 nginx -v 2>&1
docker exec lamella-site-web-1 wget -q -T 5 -O /dev/null http://127.0.0.1:8080/ && echo "Seite antwortet" || echo "FEHLER: Seite antwortet nicht"
