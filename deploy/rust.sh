#!/usr/bin/env bash
# Serveur Rust de Sona, placé DEVANT l'API Python (voir docs/BASCULE_RUST.md).
#
#   ./deploy/rust.sh build     compile le serveur (installe Rust au besoin) -> bin/sona-rs
#   ./deploy/rust.sh enable    bascule : Rust sur le port public 8000, Python sur 8001 (retour arrière automatique si ça ne répond pas)
#   ./deploy/rust.sh disable   retour arrière : Python seul sur 8000
#   ./deploy/rust.sh check     compare quelques réponses de Rust (8000) et de Python (8001)
#   ./deploy/rust.sh status    état des deux processus
#
# `deploy.sh` recompile et redémarre `sona-rs` à chaque déploiement, seulement s'il existe déjà
# dans PM2 : tant que `enable` n'a pas été lancé à la main, rien ne change.
set -euo pipefail

PUBLIC_PORT="${SONA_PUBLIC_PORT:-8000}"
PYTHON_PORT="${SONA_PYTHON_PORT:-8001}"
PREFLIGHT_PORT="${SONA_PREFLIGHT_PORT:-8102}"  # 8100 : sona-accounts

cd "$(dirname "$0")/.."
DIR="$(pwd)"
BIN="$DIR/bin/sona-rs"

say() { printf '%s\n' "$*"; }
die() { printf '%s\n' "$*" >&2; exit 1; }

ensure_toolchain() {
    [ -x "$HOME/.cargo/bin/cargo" ] && export PATH="$HOME/.cargo/bin:$PATH"
    # Vérifiés même quand Rust est déjà là (installé pour sona-accounts, qui se passe de cmake).
    if ! command -v cc >/dev/null || ! command -v cmake >/dev/null; then
        sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq build-essential pkg-config cmake >/dev/null
    fi
    if command -v cargo >/dev/null; then
        return 0
    fi
    say "Installation de Rust (une seule fois)…"
    curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal >/dev/null
    export PATH="$HOME/.cargo/bin:$PATH"
}

build() {
    ensure_toolchain
    # Peu de tâches en parallèle : la compilation ne doit pas affamer l'API qui tourne sur la même machine.
    (cd rust && nice -n 10 cargo build --release --locked -p sona -j "${SONA_BUILD_JOBS:-2}")
    mkdir -p bin
    install -m 755 rust/target/release/sona "$BIN.new"
    mv -f "$BIN.new" "$BIN"
    say "Compilé : $BIN"
}

# Attend que /health réponde "ok" sur le port donné.
wait_health() {
    local port="$1" _
    for _ in $(seq 1 30); do
        if curl -fsS "http://127.0.0.1:$port/health" 2>/dev/null | grep -q '"status":"ok"'; then
            return 0
        fi
        sleep 1
    done
    return 1
}

start_python() {  # $1 = port
    pm2 delete sona-api >/dev/null 2>&1 || true
    API_PORT="$1" pm2 start .venv/bin/python --name sona-api --cwd "$DIR" --update-env -- run_api.py >/dev/null
}

start_rust() {
    pm2 delete sona-rs >/dev/null 2>&1 || true
    API_PORT="$PUBLIC_PORT" PY_UPSTREAM="http://127.0.0.1:$PYTHON_PORT" \
        pm2 start "$BIN" --name sona-rs --cwd "$DIR" --interpreter none --update-env >/dev/null
}

disable() {
    pm2 delete sona-rs >/dev/null 2>&1 || true
    start_python "$PUBLIC_PORT"
    pm2 save >/dev/null
    wait_health "$PUBLIC_PORT" && say "Retour arrière fait : Python seul sur le port $PUBLIC_PORT." || die "Python ne répond pas sur $PUBLIC_PORT : voir « pm2 logs sona-api »."
}

# Essai à blanc : le serveur Rust, sur un port libre, devant l'API Python actuelle (encore sur le port public).
preflight() {
    pm2 describe sona-api >/dev/null 2>&1 || die "sona-api n'est pas lancé : rien à placer derrière Rust."
    # Un port déjà pris répondrait à la place du binaire à essayer.
    ! curl -s -o /dev/null "http://127.0.0.1:$PREFLIGHT_PORT/" || die "Le port $PREFLIGHT_PORT est pris : choisir SONA_PREFLIGHT_PORT."
    API_PORT="$PREFLIGHT_PORT" PY_UPSTREAM="http://127.0.0.1:$PUBLIC_PORT" "$BIN" >/tmp/sona-rs-preflight.log 2>&1 &
    local pid=$!
    local ok=0
    if wait_health "$PREFLIGHT_PORT"; then
        # Une route relayée à Python et une route servie par Rust doivent répondre comme sur le port public.
        for path in /auth/config /exclusives/status; do
            a=$(curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$PUBLIC_PORT$path")
            b=$(curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$PREFLIGHT_PORT$path")
            [ "$a" = "$b" ] || { say "Réponse différente sur $path : Python $a, Rust $b"; ok=1; }
        done
    else
        ok=1
    fi
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    [ "$ok" = 0 ] || { tail -n 20 /tmp/sona-rs-preflight.log >&2; die "Essai à blanc raté : rien n'a été modifié."; }
    say "Essai à blanc réussi."
}

enable() {
    build
    preflight
    say "Bascule (quelques secondes sans réponse)…"
    start_python "$PYTHON_PORT"
    start_rust
    if wait_health "$PYTHON_PORT" && wait_health "$PUBLIC_PORT"; then
        pm2 save >/dev/null
        say "Rust est devant : port $PUBLIC_PORT (Rust) -> $PYTHON_PORT (Python)."
    else
        say "Les serveurs ne répondent pas : retour arrière." >&2
        disable
        exit 1
    fi
}

check() {
    local path a b
    for path in /health /auth/config /exclusives/status /local/status /me/playlists; do
        a=$(curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$PYTHON_PORT$path" || true)
        b=$(curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$PUBLIC_PORT$path" || true)
        printf '%-22s Python %s | public %s\n' "$path" "$a" "$b"
    done
}

status() {
    pm2 describe sona-rs >/dev/null 2>&1 && say "sona-rs : lancé" || say "sona-rs : absent"
    pm2 describe sona-api >/dev/null 2>&1 && say "sona-api : lancé" || say "sona-api : absent"
    curl -fsS "http://127.0.0.1:$PUBLIC_PORT/health" || true
    echo
}

case "${1:-}" in
    build) build ;;
    enable) enable ;;
    disable) disable ;;
    check) check ;;
    status) status ;;
    *) die "Usage : $0 build|enable|disable|check|status" ;;
esac
