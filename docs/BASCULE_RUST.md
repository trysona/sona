# Bascule vers le serveur Rust (phase 7)

État au 24/11/2026 : le serveur Rust (`rust/`) sert 137 des 166 routes de l'API ; les 29 autres, et quelques cas à
l'intérieur de routes déjà portées, sont relayés à l'API Python (voir « Point de situation » dans
`docs/RUST_MIGRATION.md`). La bascule se fait donc en **deux temps**.

| Temps | Quoi | État |
|-------|------|------|
| **7a** | Rust prend le port public (8000) et relaie le reste à Python, déplacé sur 8001. Aucune route perdue. | **prêt** (scripts écrits, jamais lancés sur le VPS) |
| **7b** | Retrait de Python : il faut d'abord porter ce qui reste (liste et ordre dans `RUST_MIGRATION.md`), puis faire de Rust le propriétaire du schéma SQLite et des tâches de fond. | à faire |

Rien de ce qui suit n'a été lancé sur le serveur : la bascule est une décision à prendre, pas un effet de la fusion de la branche.

## Ce qui change quand la branche est fusionnée dans master

- `deploy/deploy.sh` : si le processus PM2 `sona-rs` **existe**, il est recompilé (`deploy/rust.sh build`) puis redémarré ;
  une compilation ratée laisse l'ancienne version tourner. S'il n'existe pas, rien ne change : l'API Python reste seule sur 8000.
- `.github/workflows/tests.yml` : un job `rust` (tests + compilation release) s'ajoute à `pytest`. Il passe aussi par le workflow de
  déploiement, qui ne déploie jamais un master rouge.
- Le bot Telegram n'existe plus (fermé) : plus de PM2 `sona`, plus de tâche Telegram. Les alertes aux admins passent par le jeton
  du bot s'il est encore posé, sinon elles sont seulement journalisées.

## Faire la bascule 7a (sur le VPS)

Prérequis : le VPS (Oracle Ampere, aarch64 ou x86) a Python + PM2 + Caddy (déjà installés par `install_oracle.sh`), ≥ 2 Go de mémoire libre
pendant la compilation, ~3 Go de disque pour `rust/target`.

```bash
cd ~/sona && git pull            # ou attendre le déploiement automatique de master
./deploy/rust.sh enable
```

`enable` fait, dans l'ordre :

1. installe Rust si besoin (rustup, profil minimal ; `build-essential`, `pkg-config`, `cmake` via apt) ;
2. compile en release (`-j 2`, priorité basse : l'API continue de répondre ; première compilation ≈ 10 à 20 min sur 4 cœurs ARM,
   4 min mesurées sur 12 cœurs x86) ;
3. **essai à blanc** : le nouveau binaire démarre sur le port 8100, devant l'API Python actuelle, et doit répondre comme elle sur
   `/health`, `/auth/config` et `/exclusives/status` — sinon rien n'est modifié ;
4. déplace Python sur 8001 (`API_PORT=8001`), lance `sona-rs` sur 8000 (`PY_UPSTREAM=http://127.0.0.1:8001`) : quelques secondes sans réponse ;
5. vérifie `/health` sur les deux ports ; **si l'un ne répond pas, retour arrière automatique** (Python seul sur 8000).

Caddy n'est pas touché (il pointe déjà sur 8000). Les variables d'environnement sont celles du `.env` (mêmes noms côté Rust) ;
`API_PORT` et `PY_UPSTREAM` sont posées par PM2.

Contrôles ensuite :

```bash
./deploy/rust.sh status
./deploy/rust.sh check                  # mêmes codes HTTP côté Python (8001) et côté public (8000)
pm2 logs sona-rs --lines 50
curl -s https://<domaine>/health        # « version » = commit compilé, « streaming » = santé de la lecture
```

### Retour arrière

```bash
./deploy/rust.sh disable                # Python seul sur 8000, `sona-rs` supprimé
```

La base n'est jamais migrée par Rust : Python reste propriétaire du schéma (`app/db/database.py`) et Rust n'écrit que dans des tables
existantes avec les mêmes colonnes. Revenir à Python ne demande donc aucune opération sur les données.

## Ce qui est partagé, ce qui ne l'est pas (à connaître avant 7a)

- **Une seule base SQLite, deux processus qui écrivent** (Python et Rust), journal « delete » par défaut, délai d'attente 5 s des deux côtés.
  À cette échelle (quelques comptes) c'est sans histoire ; en cas de « database is locked » répétés, passer la base en WAL est la suite logique.
- **État en mémoire, un seul propriétaire par fonction** : présence, connect, party, device_login, état de lecture (échecs, verrous,
  rapports), mixes du jour sont à Rust ; tv (écrans associés), file karaoké, caches de paroles/aperçus restent à Python et ne sont lus que par lui.
  Les routes sont portées par groupes pour que cela reste vrai (voir `RUST_MIGRATION.md`).
- **Tâches de fond** : tant que Python tourne, il garde ses boucles — sauvegardes quotidiennes, vérification de la session YouTube au
  démarrage, resynchronisation quotidienne des playlists, karaoké de nuit, coffre Drivecord (rattrapage), mise à jour nocturne de yt-dlp (cron).
  Rust ne lance que la surveillance de la lecture ; son rattrapage du coffre est **éteint** (`SONA_RUST_VAULT_BACKFILL=1` pour l'allumer, jamais
  en même temps que Python).
- **Surveillance** : Rust vérifie lui aussi la session YouTube au démarrage et après une panne de lecture due aux cookies (alertes via le jeton du bot s'il existe encore : une même alerte peut donc partir deux fois tant que Python tourne aussi). Les routes admin (`/admin/youtube-cookies`, `selftest`, `use-source`) agissent sur l'état de Rust.
- **Compression** : les réponses JSON natives (≥ 1 Ko) sont compressées en gzip comme `GZipExceptStream` de Python, jamais l'audio ni les images ;
  les réponses relayées gardent celle de Python.
- **En-têtes** : `Host` et `X-Forwarded-*` de Caddy traversent le relais ; Python fabrique donc les mêmes liens (`https://…`).
- **yt-dlp** : Rust utilise celui du `.venv` du dépôt (puis le PATH) : le venv Python reste nécessaire tant que yt-dlp n'est pas installé à part.

## Vérifié / pas vérifié

Vérifié : compilation release et 62 tests sur Linux x86_64 (WSL Ubuntu) ; parité route par route contre Python sur des bases de copie
(historique dans `RUST_MIGRATION.md`) ; relais Python (corps, `Range`, redirections).

Pas vérifié : la compilation sur le VPS lui-même (architecture, mémoire, durée), `deploy/rust.sh` (relu, `bash -n`, jamais exécuté avec PM2),
le comportement avec les deux processus sur la **vraie** base de production, la charge réelle.
