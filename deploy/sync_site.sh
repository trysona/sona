#!/usr/bin/env bash
# Copie web/ dans /var/www/trysona (site servi par Caddy, voir setup_site.sh).
# Sans effet tant que setup_site.sh n'a pas été lancé.
set -euo pipefail
SITE_DIR=/var/www/trysona
cd "$(dirname "$0")/.."
[ -d "$SITE_DIR" ] || exit 0
if command -v rsync >/dev/null; then
    rsync -a --delete --exclude vercel.json --exclude /essai web/ "$SITE_DIR/"
else
    # Pas de rsync : on remplace le contenu à la main.
    find "$SITE_DIR" -mindepth 1 -delete
    cp -a web/. "$SITE_DIR/"
    rm -f "$SITE_DIR/vercel.json"
fi
echo "Site mis à jour : $SITE_DIR"
bash deploy/essai.sh || echo "Avertissement : site d'essai non mis à jour" >&2
