#!/usr/bin/env bash
# Site d'essai : le dossier web/ de la branche nommée dans deploy/essai, servi à l'adresse /essai/ du site. Aucun lien n'y mène,
# et il s'installe à part (« Sona essai »), à côté du vrai. Appelé par sync_site.sh ; sans deploy/essai, l'essai est retiré.
set -euo pipefail
SITE_DIR=${SITE_DIR:-/var/www/trysona}
cd "$(dirname "$0")/.."
branch=$(tr -d '[:space:]' < deploy/essai 2>/dev/null || true)
[ -n "$branch" ] || { rm -rf "$SITE_DIR/essai"; exit 0; }
git fetch --quiet origin "$branch"
new=$(mktemp -d)
trap 'rm -rf "$new"' EXIT
git archive FETCH_HEAD web | tar -x -C "$new"
# Sans page de présentation à cette adresse, l'essai s'ouvre directement (voir `webClosed` dans app.js).
rm -f "$new/web/vercel.json" "$new/web/presentation.html"
sed -i 's|"name": "Sona"|"name": "Sona essai"|; s|"short_name": "Sona"|"short_name": "Sona essai"|; s|"id": "./"|"id": "./essai/"|' "$new/web/manifest.webmanifest"
sed -i 's|<title>Sona</title>|<title>Sona essai</title><meta name="robots" content="noindex">|; s|apple-mobile-web-app-title" content="Sona"|apple-mobile-web-app-title" content="Sona essai"|' "$new/web/index.html"
chmod -R a+rX "$new/web"
rm -rf "$SITE_DIR/essai"
mv "$new/web" "$SITE_DIR/essai"
echo "Site d'essai mis à jour : $branch ($(git log -1 --format=%h FETCH_HEAD))"
