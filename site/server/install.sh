#!/bin/sh
# Richtet die Landingpage auf dem Server ein oder bringt sie auf den Stand dieses Ordners. Als root, beliebig oft.
set -eu
cd /root/lamella-site
chown -R root:root .
id lamella-site > /dev/null 2>&1 || useradd --system --no-create-home --home-dir /srv/lamella-site --shell /usr/sbin/nologin lamella-site
install -d -m 755 /srv/lamella-site
install -d -m 755 -o lamella-site -g lamella-site /srv/lamella-site/html
install -d -m 700 -o lamella-site -g lamella-site /srv/lamella-site/repo
install -m 755 server/fetch.sh /srv/lamella-site/fetch.sh
runuser -u lamella-site -- /srv/lamella-site/fetch.sh
install -m 644 server/cron /etc/cron.d/lamella-site
docker compose pull -q
docker compose up -d --force-recreate
