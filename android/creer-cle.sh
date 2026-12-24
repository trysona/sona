#!/usr/bin/env bash
# Crée la clé privée qui signe Sona pour Android et la range dans les secrets GitHub du dépôt.
# À lancer sur TON ordinateur (Windows : dans « Git Bash ») :
#
#     bash android/creer-cle.sh [dossier où garder la clé]
#
# La clé ne change jamais : Android refuse une mise à jour signée par une autre clé, et il faudrait
# désinstaller Sona de chaque téléphone. Relancer le script réutilise la clé déjà créée.
set -euo pipefail
umask 077

REPO="${REPO:-trysona/sona}"
DIR="${1:-$HOME/sona-android-signature}"
KEY="$DIR/sona-android.p12"
PASSFILE="$DIR/mot-de-passe.txt"

command -v openssl >/dev/null || { echo "openssl est introuvable (sous Windows, lance ce script dans Git Bash)." >&2; exit 1; }
gh auth status >/dev/null 2>&1 || { echo "Connecte d'abord GitHub CLI : gh auth login" >&2; exit 1; }

if [ ! -f "$KEY" ]; then
    # Liste lue avant tout : si GitHub ne répond pas, on s'arrête au lieu d'écraser une clé existante.
    names="$(gh secret list --repo "$REPO")"
    if grep -q '^SONA_KEYSTORE_B64' <<< "$names"; then
        echo "Le dépôt a déjà une clé. En créer une autre casserait les mises à jour." >&2
        echo "Remets ta sauvegarde (sona-android.p12 et mot-de-passe.txt) dans $DIR, ou donne son dossier au script." >&2
        exit 1
    fi
    mkdir -p "$DIR"
    tmp="$(mktemp -d)"
    trap 'rm -rf "$tmp"' EXIT
    openssl rand -hex 24 | tr -d '\r\n' > "$PASSFILE"
    # MSYS2_ARG_CONV_EXCL : sous Git Bash, « /CN=… » ne doit pas être pris pour un chemin.
    MSYS2_ARG_CONV_EXCL="/CN=" openssl req -x509 -newkey rsa:4096 -sha256 -days 10950 -nodes \
        -subj "/CN=Sona Android" -keyout "$tmp/cle.pem" -out "$tmp/certificat.pem" 2>/dev/null
    openssl pkcs12 -export -name sona -inkey "$tmp/cle.pem" -in "$tmp/certificat.pem" \
        -out "$KEY" -passout stdin < "$PASSFILE"
    echo "Clé créée : $KEY"
else
    [ -f "$PASSFILE" ] || { echo "La clé existe mais pas son mot de passe ($PASSFILE)." >&2; exit 1; }
    echo "Clé déjà là, je la réutilise : $KEY"
fi

openssl base64 -A -in "$KEY" | gh secret set SONA_KEYSTORE_B64 --repo "$REPO"
gh secret set SONA_KEYSTORE_PASSWORD --repo "$REPO" < "$PASSFILE"
printf 'sona' | gh secret set SONA_KEY_ALIAS --repo "$REPO"

echo "Empreinte publique (à reporter dans .github/workflows/android.yml, CERT) :"
openssl pkcs12 -in "$KEY" -nokeys -passin stdin < "$PASSFILE" 2>/dev/null \
    | openssl x509 -noout -fingerprint -sha256 | cut -d= -f2 | tr -d ':\r' | tr 'A-F' 'a-f'
echo
echo "SAUVEGARDE le dossier $DIR en lieu sûr (gestionnaire de mots de passe, clé USB). Ne l'envoie à personne."
