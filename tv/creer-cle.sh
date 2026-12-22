#!/usr/bin/env bash
# Crée la clé privée qui signe Sona pour Android TV et la range dans les secrets GitHub du dépôt.
# À lancer sur TON ordinateur (Windows : dans « Git Bash » ; macOS et Linux : dans le terminal) :
#
#     bash creer-cle.sh [dossier où garder la clé]
#
# La clé ne change jamais : Android refuse une mise à jour signée par une autre clé, et il faudrait
# désinstaller Sona de chaque télé. Relancer le script réutilise la clé déjà créée.
set -euo pipefail
umask 077

REPO="${REPO:-trysona/sona}"
DIR="${1:-$HOME/sona-tv-signature}"
KEY="$DIR/sona-tv.p12"
PASSFILE="$DIR/mot-de-passe.txt"

command -v openssl >/dev/null || { echo "openssl est introuvable (sous Windows, lance ce script dans Git Bash)." >&2; exit 1; }
HAS_GH=""
if command -v gh >/dev/null && gh auth status >/dev/null 2>&1; then HAS_GH=1; fi

if [ ! -f "$KEY" ]; then
    if [ -n "$HAS_GH" ] && gh secret list --repo "$REPO" 2>/dev/null | grep -q '^TV_KEYSTORE_BASE64'; then
        echo "Le dépôt a déjà une clé. En créer une autre casserait les mises à jour." >&2
        echo "Remets ta sauvegarde (sona-tv.p12 et mot-de-passe.txt) dans $DIR, ou donne son dossier au script." >&2
        exit 1
    fi
    mkdir -p "$DIR"
    tmp="$(mktemp -d)"
    trap 'rm -rf "$tmp"' EXIT
    openssl rand -hex 24 | tr -d '\r\n' > "$PASSFILE"
    # MSYS2_ARG_CONV_EXCL : sous Git Bash, « /CN=… » ne doit pas être pris pour un chemin.
    MSYS2_ARG_CONV_EXCL="/CN=" openssl req -x509 -newkey rsa:4096 -sha256 -days 10950 -nodes \
        -subj "/CN=Sona TV" -keyout "$tmp/cle.pem" -out "$tmp/certificat.pem" 2>/dev/null
    openssl pkcs12 -export -name sona-tv -inkey "$tmp/cle.pem" -in "$tmp/certificat.pem" \
        -out "$KEY" -passout stdin < "$PASSFILE"
    echo "Clé créée : $KEY"
else
    [ -f "$PASSFILE" ] || { echo "La clé existe mais pas son mot de passe ($PASSFILE)." >&2; exit 1; }
    echo "Clé déjà là, je la réutilise : $KEY"
fi

if [ -n "$HAS_GH" ]; then
    openssl base64 -A -in "$KEY" | gh secret set TV_KEYSTORE_BASE64 --repo "$REPO"
    gh secret set TV_KEYSTORE_PASSWORD --repo "$REPO" < "$PASSFILE"
    echo "Les deux secrets sont enregistrés dans $REPO."
else
    openssl base64 -A -in "$KEY" > "$DIR/TV_KEYSTORE_BASE64.txt"
    cat <<FIN

Ajoute deux secrets sur https://github.com/$REPO/settings/secrets/actions
(« New repository secret ») en copiant le contenu de chaque fichier :
  TV_KEYSTORE_BASE64    ←  $DIR/TV_KEYSTORE_BASE64.txt
  TV_KEYSTORE_PASSWORD  ←  $PASSFILE
Puis supprime TV_KEYSTORE_BASE64.txt.
FIN
fi

echo
echo "SAUVEGARDE le dossier $DIR en lieu sûr (gestionnaire de mots de passe, clé USB). Ne l'envoie à personne."
