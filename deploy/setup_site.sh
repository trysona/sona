#!/usr/bin/env bash
# Sert le site (dossier web/) directement depuis le serveur, sans Vercel :
# `https://trysona.fr` et `https://www.trysona.fr`, en HTTPS automatique (Caddy).
# Les règles de cache reprennent web/vercel.json.
#
# 1. Chez ton registrar (ou Cloudflare…) : enregistrements DNS « A » de
#    `trysona.fr` et `www.trysona.fr` → adresse IP du serveur (ce script l'affiche).
#    Si le domaine est en « proxy » Cloudflare (nuage orange), passe-le en
#    « DNS seul » le temps que le certificat soit émis.
# 2. Sur le serveur :
#      cd ~/sona && ./deploy/setup_site.sh
#
# Ensuite chaque déploiement (deploy.sh) remet le site à jour tout seul.
set -euo pipefail

SITE_DIR=/var/www/trysona
# Adresse courte à taper sur la télé (application Downloader).
TV_REDIR="redir /tv.apk https://github.com/trysona/sona/releases/download/tv/Sona-TV.apk 302"

# Vérifie la configuration et recharge Caddy ; si elle est refusée, remet la sauvegarde.
reload_caddy() {
    if ! sudo caddy validate --config "$1" --adapter caddyfile >/dev/null 2>&1; then
        sudo cp "$1.avant-site" "$1"
        echo "Configuration Caddy refusée : ancienne configuration remise." >&2
        exit 1
    fi
    sudo systemctl reload caddy
}

main() {
    cd "$(dirname "$0")/.."
    local ip file=/etc/caddy/Caddyfile
    ip=$(curl -fsS -4 https://api.ipify.org || curl -fsS -4 https://ifconfig.me)

    echo "▶ Copie du site dans $SITE_DIR"
    sudo mkdir -p "$SITE_DIR"
    # Le propriétaire est l'utilisateur de déploiement : deploy.sh met le site à jour sans sudo.
    sudo chown "$(id -u):$(id -g)" "$SITE_DIR"
    ./deploy/sync_site.sh
    # Caddy (utilisateur « caddy ») doit pouvoir lire le dossier.
    sudo chmod 755 "$SITE_DIR"

    echo "▶ HTTPS pour trysona.fr (Caddy)"
    if ! grep -qE '^trysona\.fr[ ,{]' "$file"; then
        sudo cp "$file" "$file.avant-site"
        sudo tee -a "$file" >/dev/null <<CADDY

# Site Sona (web/), servi sans Vercel. Règles de cache : voir web/vercel.json.
trysona.fr, www.trysona.fr {
    root * $SITE_DIR
    encode zstd gzip
    $TV_REDIR
    try_files {path} {path}.html
    header {
        X-Content-Type-Options nosniff
        Referrer-Policy strict-origin-when-cross-origin
        Permissions-Policy "camera=(), geolocation=(self), publickey-credentials-get=(self), publickey-credentials-create=(self)"
        # Code et pages : toujours revalidés (ETag), pour qu'une mise à jour soit prise tout de suite.
        Cache-Control "public, max-age=0, must-revalidate"
    }
    header /manifest.webmanifest Content-Type application/manifest+json
    header /img/* Cache-Control "public, max-age=604800, stale-while-revalidate=86400"
    header /flags/* Cache-Control "public, max-age=604800, stale-while-revalidate=86400"
    header /icons/* Cache-Control "public, max-age=604800, stale-while-revalidate=86400"
    header /vendor/* Cache-Control "public, max-age=604800, stale-while-revalidate=86400"
    header /fonts/* Cache-Control "public, max-age=31536000, immutable"
    file_server
}
CADDY
        reload_caddy "$file"
    elif ! grep -qF "redir /tv.apk " "$file"; then
        # Site installé avant l'adresse courte : on l'ajoute au bloc existant.
        sudo cp "$file" "$file.avant-site"
        sudo sed -i "\|^ *root \* $SITE_DIR\$|a\\    $TV_REDIR" "$file"
        grep -qF "$TV_REDIR" "$file" || { echo "Bloc du site introuvable dans $file : ajoute « $TV_REDIR » à la main." >&2; exit 1; }
        reload_caddy "$file"
    fi

    cat <<INFO

✅ Le serveur sert maintenant le site pour trysona.fr et www.trysona.fr.

Reste à faire chez ton registrar : enregistrements DNS « A »
    trysona.fr      → $ip
    www.trysona.fr  → $ip
(supprime les anciens enregistrements qui pointent vers Vercel).
Le certificat HTTPS est émis automatiquement dès que le DNS a changé.
Test sans attendre le DNS :
    curl -sI --resolve trysona.fr:443:127.0.0.1 -k https://trysona.fr/ | head -5
INFO
}

main "$@"
