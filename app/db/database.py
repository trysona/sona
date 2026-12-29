from __future__ import annotations

import asyncio
import logging
import sqlite3
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager
from pathlib import Path

import aiosqlite

logger = logging.getLogger(__name__)

_SCHEMA_PATH = Path(__file__).parent / "schema.sql"

# Colonnes ajoutées après la première mise en production : `CREATE TABLE IF NOT
# EXISTS` ne les ajoute pas à une base déjà créée, il faut un ALTER explicite.
# (table, colonne, définition SQL)
_MIGRATIONS: tuple[tuple[str, str, str], ...] = (
    ("uploads", "chunks", "TEXT"),
    ("allowed_users", "display_name", "TEXT"),
    ("allowed_users", "added_by", "INTEGER"),
    ("invites", "max_uses", "INTEGER NOT NULL DEFAULT 1"),
    ("invites", "uses", "INTEGER NOT NULL DEFAULT 0"),
    ("invites", "revoked", "INTEGER NOT NULL DEFAULT 0"),
    ("users", "autoplay", "INTEGER NOT NULL DEFAULT 1"),
    # Sosie musical : participation et affichage de la zone, désactivés tant qu'on ne les choisit pas.
    ("users", "sosie_enabled", "INTEGER NOT NULL DEFAULT 0"),
    ("users", "sosie_show_location", "INTEGER NOT NULL DEFAULT 0"),
    ("app_accounts", "share_listening", "INTEGER NOT NULL DEFAULT 1"),
    ("playlists", "visibility", "TEXT NOT NULL DEFAULT 'private'"),
    ("library", "data", "TEXT"),
    # Lieu approximatif de l'écoute (carte des écoutes), arrondi à ~1 km.
    ("plays", "lat", "REAL"),
    ("plays", "lon", "REAL"),
    # Appareils : nom choisi, et « oublié » (pas réenregistré tout seul).
    ("connect_saved", "label", "TEXT"),
    ("connect_saved", "hidden", "INTEGER NOT NULL DEFAULT 0"),
    # Rapport d'import et resynchronisation des playlists importées.
    ("playlists", "import_uncertain", "INTEGER NOT NULL DEFAULT 0"),
    ("playlists", "import_added", "INTEGER NOT NULL DEFAULT 0"),
    ("playlists", "synced_at", "TEXT"),
    ("playlists", "custom_cover", "TEXT"),
    # Qualité du fichier d'un exclu (lue dans ses tags à l'ajout).
    ("exclusives", "codec", "TEXT"),
    ("exclusives", "lossless", "INTEGER NOT NULL DEFAULT 0"),
    ("exclusives", "bitrate", "INTEGER"),
    ("exclusives", "sample_rate", "INTEGER"),
    ("exclusives", "bit_depth", "INTEGER"),
    # Identités d'un artiste (page « discographie ») : sous quel nom, dans quel album, quelle piste.
    ("exclusives", "persona", "TEXT"),
    ("exclusives", "album", "TEXT"),
    ("exclusives", "album_kind", "TEXT"),
    ("exclusives", "track_number", "INTEGER"),
    ("exclusives", "release_order", "INTEGER"),
    # Analyse audio : tempo, grille de temps (un temps, un premier temps de mesure),
    # tonalité (code Camelot) et version de l'analyse (voir services/audio_analysis).
    ("track_analysis", "bpm", "REAL"),
    ("track_analysis", "beat_offset", "REAL"),
    ("track_analysis", "downbeat", "REAL"),
    ("track_analysis", "key_camelot", "TEXT"),
    ("track_analysis", "key_name", "TEXT"),
    ("track_analysis", "key_confidence", "REAL"),
    ("track_analysis", "tempo_confidence", "REAL"),
    ("track_analysis", "version", "INTEGER NOT NULL DEFAULT 1"),
)

# Index qui reposent sur des colonnes ajoutées par les migrations : créés une fois
# celles-ci faites (le schéma, lui, s'exécute avant).
_POST_MIGRATION: tuple[str, ...] = (
    # Un titre n'existe qu'une fois par identité et par album.
    """CREATE UNIQUE INDEX IF NOT EXISTS idx_exclusives_release_unique
       ON exclusives (artist_source_id, persona COLLATE NOCASE, album COLLATE NOCASE, title COLLATE NOCASE)
       WHERE persona IS NOT NULL""",
    # Pareil pour les artistes sans identité (Strano, Zecki…) : un même fichier envoyé deux fois est refusé.
    """CREATE UNIQUE INDEX IF NOT EXISTS idx_exclusives_plain_unique
       ON exclusives (COALESCE(artist_source_id, ''), artist COLLATE NOCASE, COALESCE(album, '') COLLATE NOCASE, title COLLATE NOCASE)
       WHERE persona IS NULL""",
)


class Database:
    def __init__(self, path: Path) -> None:
        self._path = path
        self._conn: aiosqlite.Connection | None = None
        self._writing = asyncio.Lock()

    @asynccontextmanager
    async def transaction(self) -> AsyncIterator[aiosqlite.Connection]:
        """Écriture en plusieurs étapes : tout est enregistré, ou rien. Sur une connexion à part, car sur la
        connexion partagée le `commit` d'une autre requête validerait une opération à moitié faite."""
        async with self._writing, aiosqlite.connect(self._path, timeout=15) as conn:
            conn.row_factory = aiosqlite.Row
            await conn.execute("PRAGMA foreign_keys = ON")
            await self._begin(conn)
            try:
                yield conn
            except BaseException:
                await conn.rollback()
                raise
            await conn.commit()

    async def _begin(self, conn: aiosqlite.Connection) -> None:
        """Réserve la base. Une requête interrompue ou refusée avant son `commit` peut la laisser réservée par la
        connexion partagée : passé une seconde, on valide ce qui y traîne, comme le ferait la requête suivante."""
        await conn.execute("PRAGMA busy_timeout = 1000")
        try:
            await conn.execute("BEGIN IMMEDIATE")
        except sqlite3.OperationalError:
            if self._conn is not None and self._conn.in_transaction:
                await self._conn.commit()
            await conn.execute("PRAGMA busy_timeout = 15000")
            await conn.execute("BEGIN IMMEDIATE")
        await conn.execute("PRAGMA busy_timeout = 15000")

    async def connect(self) -> None:
        self._conn = await aiosqlite.connect(self._path)
        self._conn.row_factory = aiosqlite.Row
        await self._conn.execute("PRAGMA foreign_keys = ON")
        schema = _SCHEMA_PATH.read_text(encoding="utf-8")
        await self._conn.executescript(schema)
        await self._migrate()
        await self._conn.commit()

    async def _migrate(self) -> None:
        """Ajoute les colonnes manquantes sur une base créée par une version
        antérieure. Sans ça, une requête sur une colonne récente échoue avec
        « no such column » — et côté Telegram, l'action de l'utilisateur ne
        produit simplement rien."""
        assert self._conn is not None
        for table, column, definition in _MIGRATIONS:
            cursor = await self._conn.execute(f"PRAGMA table_info({table})")
            existing = {row["name"] for row in await cursor.fetchall()}
            if not existing or column in existing:
                continue
            logger.info("Migration base : ajout de %s.%s", table, column)
            await self._conn.execute(
                f"ALTER TABLE {table} ADD COLUMN {column} {definition}"
            )
        for statement in _POST_MIGRATION:
            await self._conn.execute(statement)

    async def close(self) -> None:
        if self._conn:
            await self._conn.close()
            self._conn = None

    @property
    def conn(self) -> aiosqlite.Connection:
        if self._conn is None:
            raise RuntimeError("Base de données non connectée.")
        return self._conn
