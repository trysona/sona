from __future__ import annotations

import asyncio
import hashlib
import json
import secrets
from dataclasses import asdict, dataclass, field
from datetime import datetime, timedelta, timezone
from enum import Enum

from app.db.database import Database
from app.providers.base import AlbumInfo, ArtistInfo, TrackInfo

VALID_KINDS = ("track", "album", "artist")

QUALITY_CHOICES = {
    "lossless": "Lossless (tes fichiers, sinon meilleure disponible)",
    "best": "Meilleure disponible",
    "standard": "Standard (débit réduit)",
}
FORMAT_CHOICES = {
    "auto": "Automatique",
    "mp3": "MP3",
}


def _now() -> str:
    return datetime.now(timezone.utc).isoformat()


# Une invitation trop courte est la première cause d'échec côté invité :
# le lien est souvent ouvert le lendemain, voire plus tard.
INVITE_TTL_HOURS = 24 * 7


class InviteResult(str, Enum):
    """Issue d'une tentative d'utilisation d'un lien d'invitation."""

    OK = "ok"
    UNKNOWN = "unknown"
    EXPIRED = "expired"
    EXHAUSTED = "exhausted"
    REVOKED = "revoked"
    ALREADY_ALLOWED = "already_allowed"


@dataclass(slots=True)
class UserSettings:
    quality: str
    format: str
    notifications: bool
    # Lecture automatique : choisir un morceau envoie le son dans la foulée.
    # Désactivée, seul le bouton « Écouter » déclenche un envoi.
    autoplay: bool = True
    sosie_enabled: bool = False
    sosie_show_location: bool = False


@dataclass(slots=True)
class AllowedUser:
    user_id: int
    display_name: str | None
    is_admin: bool
    added_at: str


@dataclass(slots=True)
class Invite:
    token: str
    created_by: int
    created_at: str
    expires_at: str
    max_uses: int
    uses: int
    revoked: bool


@dataclass(slots=True)
class AccessRequest:
    user_id: int
    display_name: str | None
    username: str | None
    requested_at: str
    status: str


@dataclass(slots=True)
class LibraryItem:
    kind: str
    source: str
    source_id: str
    title: str
    subtitle: str | None
    cover_url: str | None
    added_at: str
    # Titres ajoutés depuis que la fiche complète est gardée.
    track: TrackInfo | None = None


def _library_item(row) -> LibraryItem:
    d = dict(row)
    data = d.pop("data", None)
    track = None
    if data:
        try:
            track = TrackInfo(**json.loads(data))
        except (ValueError, TypeError):
            track = None
    return LibraryItem(**d, track=track)


@dataclass(slots=True)
class HistoryItem:
    source: str
    source_id: str
    title: str
    subtitle: str | None
    cover_url: str | None
    viewed_at: str


def _item_from_object(obj: TrackInfo | AlbumInfo | ArtistInfo) -> tuple[str, str, str, str | None]:
    if isinstance(obj, TrackInfo):
        subtitle = obj.artist + (f" • {obj.album}" if obj.album else "")
        return obj.source, obj.source_id, obj.title, subtitle
    if isinstance(obj, AlbumInfo):
        return obj.source, obj.source_id, obj.title, obj.artist
    if isinstance(obj, ArtistInfo):
        return obj.source, obj.source_id, obj.name, None
    raise TypeError(f"Type non supporté: {type(obj)!r}")


@dataclass(slots=True)
class Play:
    played_at: str
    title: str
    artist: str
    album: str | None = None
    source: str | None = None
    source_id: str | None = None
    artist_source_id: str | None = None
    album_source_id: str | None = None
    cover_url: str | None = None
    duration_seconds: int | None = None
    listened_seconds: int | None = None
    origin: str = "sona"
    lat: float | None = None
    lon: float | None = None


_PLAY_COLUMNS = (
    "played_at, title, artist, album, source, source_id, artist_source_id, album_source_id, "
    "cover_url, duration_seconds, listened_seconds, origin, lat, lon"
)


@dataclass(slots=True)
class Account:
    id: int
    lastfm_username: str
    display_name: str | None
    avatar_url: str | None
    status: str
    is_admin: bool
    user_id: int
    lastfm_session_key: str | None
    scrobble_to_lastfm: bool
    created_at: str
    decided_at: str | None
    # Visible des autres comptes : « en train d'écouter », écoutes, profil.
    share_listening: bool = True
    # UUID du compte Supabase rattaché (None : ancien compte Last.fm jamais rattaché).
    supabase_uid: str | None = None


PLAYLIST_VISIBILITIES = ("private", "friends", "collaborative")


@dataclass(slots=True)
class Playlist:
    id: int
    user_id: int
    name: str
    description: str | None
    cover_url: str | None
    origin: str | None
    origin_url: str | None
    import_status: str
    import_total: int | None
    import_done: int
    import_missing: int
    import_error: str | None
    # private : pour soi ; friends : visible des amis ; collaborative : les
    # amis peuvent aussi y ajouter / retirer / déplacer des titres.
    visibility: str
    created_at: str
    updated_at: str
    # Rapport d'import : titres retenus mais à vérifier ; ajoutés par la
    # dernière resynchronisation ; date de celle-ci.
    import_uncertain: int = 0
    import_added: int = 0
    synced_at: str | None = None
    # Image choisie par la personne (JSON, voir services/playlist_covers).
    custom_cover: str | None = None
    track_count: int = 0
    duration_seconds: int = 0
    # Pochettes des premiers morceaux : mosaïque quand la playlist n'a pas
    # d'image à elle.
    covers: list[str] = field(default_factory=list)


@dataclass(slots=True)
class ShareLink:
    """Lien de partage public d'un titre, d'un album ou d'une playlist Sona."""

    token: str
    user_id: int
    kind: str  # « track » | « album » | « playlist »
    source: str  # deezer, spotify… ou « sona » (playlist de l'app)
    ref: str
    title: str
    subtitle: str | None
    cover_url: str | None
    created_at: str
    expires_at: str | None = None
    revoked: int = 0
    views: int = 0
    last_viewed_at: str | None = None

    @property
    def active(self) -> bool:
        if self.revoked:
            return False
        return self.expires_at is None or self.expires_at > _now()


@dataclass(slots=True)
class ImportItem:
    """Un titre de la playlist d'origine et ce que l'import en a fait."""

    id: int | None
    playlist_id: int
    position: int
    origin_key: str
    original: TrackInfo
    # « found » : retenu sans doute ; « uncertain » : retenu, à vérifier ;
    # « missing » : introuvable (ou retiré à la main).
    status: str
    reason: str | None = None
    matched: TrackInfo | None = None
    entry_id: int | None = None
    fixed: bool = False
    updated_at: str | None = None


def _track_to_json(track: TrackInfo) -> str:
    return json.dumps(asdict(track), ensure_ascii=False)


def _track_from_json(raw: str) -> TrackInfo:
    data = json.loads(raw)
    known = TrackInfo.__dataclass_fields__.keys()
    return TrackInfo(**{k: v for k, v in data.items() if k in known})


@dataclass(slots=True)
class PlaylistEntry:
    entry_id: int
    track: TrackInfo


_PLAYLIST_COLUMNS = (
    "id, user_id, name, description, cover_url, origin, origin_url, import_status, import_total, "
    "import_done, import_missing, import_error, visibility, created_at, updated_at, "
    "import_uncertain, import_added, synced_at, custom_cover"
)
_PLAYLIST_TRACK_COLUMNS = (
    "source, source_id, title, artist, album, year, duration_seconds, cover_url, "
    "artist_source_id, album_source_id"
)


ACCOUNT_STATUSES = ("pending", "approved", "rejected")
# Espace de données des comptes de l'app, au-delà des identifiants Telegram
# (quelques milliards au plus) : jamais de collision avec un utilisateur du bot.
ACCOUNT_USER_ID_BASE = 100_000_000_000


def _account(row) -> Account:
    d = dict(row)
    d["is_admin"] = bool(d["is_admin"])
    d["scrobble_to_lastfm"] = bool(d["scrobble_to_lastfm"])
    d["share_listening"] = bool(d.get("share_listening", 1))
    d.pop("decided_by", None)
    return Account(**d)


def _hash_token(token: str) -> str:
    return hashlib.sha256(token.encode()).hexdigest()


class Repository:
    def __init__(self, db: Database) -> None:
        self._db = db
        # Création de compte : vérifier puis écrire, une personne à la fois (l'interface envoie
        # plusieurs requêtes d'un coup à la première connexion).
        self._accounts_lock = asyncio.Lock()

    async def _next_account_number(self, conn=None) -> int:
        """Jamais réutilisé, même après une suppression : sinon le compte suivant héritait des
        données laissées sous ce numéro. `sqlite_sequence` garde le plus grand jamais attribué."""
        cursor = await (conn or self._db.conn).execute(
            """SELECT MAX(COALESCE((SELECT seq FROM sqlite_sequence WHERE name='app_accounts'), 0),
                          COALESCE((SELECT MAX(id) FROM app_accounts), 0)) + 1 AS n"""
        )
        return (await cursor.fetchone())["n"]

    async def ensure_user(self, user_id: int) -> None:
        await self._db.conn.execute(
            "INSERT OR IGNORE INTO users (user_id, created_at) VALUES (?, ?)",
            (user_id, _now()),
        )
        await self._db.conn.commit()

    async def get_settings(self, user_id: int) -> UserSettings:
        await self.ensure_user(user_id)
        cursor = await self._db.conn.execute(
            "SELECT quality, format, notifications, autoplay, sosie_enabled, sosie_show_location FROM users WHERE user_id = ?",
            (user_id,),
        )
        row = await cursor.fetchone()
        return UserSettings(
            row["quality"], row["format"], bool(row["notifications"]), bool(row["autoplay"]),
            bool(row["sosie_enabled"]), bool(row["sosie_show_location"]),
        )

    async def set_sosie(self, user_id: int, column: str, value: bool) -> None:
        if column not in ("sosie_enabled", "sosie_show_location"):
            raise ValueError(column)
        await self.ensure_user(user_id)
        await self._db.conn.execute(f"UPDATE users SET {column} = ? WHERE user_id = ?", (int(value), user_id))
        await self._db.conn.commit()
        if column == "sosie_enabled" and not value:
            await self.sosie_purge(user_id)

    # -- Préférences du compte ---------------------------------------------

    async def prefs_get(self, user_id: int) -> dict[str, dict]:
        cursor = await self._db.conn.execute("SELECT key, value, updated_at FROM account_prefs WHERE user_id = ?", (user_id,))
        return {r["key"]: {"value": json.loads(r["value"]), "updated_at": r["updated_at"]} for r in await cursor.fetchall()}

    async def prefs_set(self, user_id: int, key: str, value: object, now_ms: int) -> int:
        """Écrit la valeur ; l'horodatage ne recule jamais (deux écritures dans la même milliseconde restent ordonnées)."""
        cursor = await self._db.conn.execute("SELECT updated_at FROM account_prefs WHERE user_id = ? AND key = ?", (user_id, key))
        row = await cursor.fetchone()
        at = max(now_ms, (row["updated_at"] + 1) if row else 0)
        await self._db.conn.execute(
            "INSERT INTO account_prefs (user_id, key, value, updated_at) VALUES (?, ?, ?, ?) "
            "ON CONFLICT(user_id, key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            (user_id, key, json.dumps(value, ensure_ascii=False, separators=(",", ":")), at),
        )
        await self._db.conn.commit()
        return at

    # -- Annonces ---------------------------------------------------------

    async def announcements(self, limit: int = 20) -> list[dict]:
        cursor = await self._db.conn.execute(
            "SELECT id, title, body, style, link, created_at FROM announcements ORDER BY id DESC LIMIT ?", (limit,)
        )
        return [dict(row) for row in await cursor.fetchall()]

    async def add_announcement(self, title: str, body: str, style: str, link: str) -> dict:
        created_at = _now()
        cursor = await self._db.conn.execute(
            "INSERT INTO announcements (title, body, style, link, created_at) VALUES (?, ?, ?, ?, ?)",
            (title, body, style, link, created_at),
        )
        await self._db.conn.commit()
        return {"id": cursor.lastrowid, "title": title, "body": body, "style": style, "link": link, "created_at": created_at}

    async def delete_announcement(self, announcement_id: int) -> bool:
        cursor = await self._db.conn.execute("DELETE FROM announcements WHERE id = ?", (announcement_id,))
        await self._db.conn.commit()
        return cursor.rowcount > 0

    # -- Sosie musical et Sonadump ----------------------------------------

    async def sosie_candidates(self) -> list[tuple[int, str, bool]]:
        """(user_id, uid, montre sa zone) des comptes qui participent : acceptés et partageant leurs écoutes."""
        cursor = await self._db.conn.execute(
            "SELECT u.user_id, l.uid, u.sosie_show_location FROM users u "
            "JOIN app_accounts a ON a.user_id = u.user_id JOIN supabase_links l ON l.account_id = a.id "
            "WHERE u.sosie_enabled = 1 AND a.status = 'approved' AND a.share_listening = 1 ORDER BY u.user_id, l.uid"
        )
        seen: dict[int, tuple[int, str, bool]] = {}
        for r in await cursor.fetchall():
            seen.setdefault(r["user_id"], (r["user_id"], r["uid"], bool(r["sosie_show_location"])))
        return list(seen.values())

    async def sosie_row(self, user_id: int):
        cursor = await self._db.conn.execute("SELECT * FROM sosie_matches WHERE user_id = ?", (user_id,))
        return await cursor.fetchone()

    async def sosie_save(self, user_id: int, match_user_id: int | None, score: float, plays: int) -> None:
        # Pas d'écriture si la personne s'est retirée pendant le calcul.
        await self._db.conn.execute(
            "INSERT OR REPLACE INTO sosie_matches (user_id, match_user_id, score, plays, computed_at) "
            "SELECT ?, ?, ?, ?, ? WHERE EXISTS (SELECT 1 FROM users WHERE user_id = ? AND sosie_enabled = 1)",
            (user_id, match_user_id, score, plays, _now(), user_id),
        )
        await self._db.conn.commit()

    async def sosie_forget(self, user_id: int) -> None:
        await self._db.conn.execute("DELETE FROM sosie_matches WHERE user_id = ?", (user_id,))
        await self._db.conn.commit()

    async def sosie_purge(self, user_id: int) -> None:
        """Retrait : mon résultat et ceux où j'apparais."""
        await self._db.conn.execute("DELETE FROM sosie_matches WHERE user_id = ? OR match_user_id = ?", (user_id, user_id))
        await self._db.conn.commit()

    async def plays_count(self, user_id: int, start: str, end: str) -> int:
        cursor = await self._db.conn.execute(
            "SELECT COUNT(*) AS n FROM plays WHERE user_id=? AND played_at >= ? AND played_at < ?", (user_id, start, end)
        )
        return (await cursor.fetchone())["n"]

    async def listening_seconds_by_user(self, start: str, end: str) -> dict[int, int]:
        """Temps d'écoute de chaque compte actif sur la période (même règle que stats.seconds_of)."""
        cursor = await self._db.conn.execute(
            "SELECT user_id, SUM(COALESCE(NULLIF(listened_seconds, 0), NULLIF(duration_seconds, 0), 210)) AS s "
            "FROM plays WHERE played_at >= ? AND played_at < ? GROUP BY user_id", (start, end)
        )
        return {r["user_id"]: r["s"] for r in await cursor.fetchall()}

    async def artist_first_plays(self, artists: list[str], user_id: int) -> dict[str, dict[int, str]]:
        """Première écoute de ces artistes (clés lower()) par chaque compte accepté qui partage ses écoutes."""
        out: dict[str, dict[int, str]] = {}
        for i in range(0, len(artists), 400):
            chunk = artists[i:i + 400]
            marks = ",".join("?" for _ in chunk)
            cursor = await self._db.conn.execute(
                f"SELECT lower(artist) AS k, user_id, MIN(played_at) AS first FROM plays "
                f"WHERE lower(artist) IN ({marks}) AND (user_id = ? OR user_id IN "
                f"(SELECT user_id FROM app_accounts WHERE status='approved' AND share_listening=1)) "
                f"GROUP BY lower(artist), user_id",
                (*chunk, user_id),
            )
            for r in await cursor.fetchall():
                out.setdefault(r["k"], {})[r["user_id"]] = r["first"]
        return out

    async def set_quality(self, user_id: int, quality: str) -> None:
        # Sans ligne existante, l'UPDATE ne toucherait rien : le réglage
        # choisi depuis l'app était perdu en silence.
        await self.ensure_user(user_id)
        await self._db.conn.execute(
            "UPDATE users SET quality = ? WHERE user_id = ?", (quality, user_id)
        )
        await self._db.conn.commit()

    async def set_format(self, user_id: int, fmt: str) -> None:
        # Sans ligne existante, l'UPDATE ne toucherait rien : le réglage
        # choisi depuis l'app était perdu en silence.
        await self.ensure_user(user_id)
        await self._db.conn.execute(
            "UPDATE users SET format = ? WHERE user_id = ?", (fmt, user_id)
        )
        await self._db.conn.commit()

    async def toggle_notifications(self, user_id: int) -> bool:
        settings = await self.get_settings(user_id)
        new_value = not settings.notifications
        await self._db.conn.execute(
            "UPDATE users SET notifications = ? WHERE user_id = ?",
            (int(new_value), user_id),
        )
        await self._db.conn.commit()
        return new_value

    async def toggle_autoplay(self, user_id: int) -> bool:
        settings = await self.get_settings(user_id)
        new_value = not settings.autoplay
        await self._db.conn.execute(
            "UPDATE users SET autoplay = ? WHERE user_id = ?",
            (int(new_value), user_id),
        )
        await self._db.conn.commit()
        return new_value

    # -- Bibliothèque ------------------------------------------------

    async def library_contains(self, user_id: int, kind: str, source: str, source_id: str) -> bool:
        cursor = await self._db.conn.execute(
            "SELECT 1 FROM library WHERE user_id=? AND kind=? AND source=? AND source_id=?",
            (user_id, kind, source, source_id),
        )
        return (await cursor.fetchone()) is not None

    async def library_add(
        self, user_id: int, kind: str, obj: TrackInfo | AlbumInfo | ArtistInfo, added_at: str | None = None
    ) -> bool:
        """Ajoute à la bibliothèque ; False si l'élément y était déjà."""
        source, source_id, title, subtitle = _item_from_object(obj)
        cover_url = getattr(obj, "cover_url", None) or getattr(obj, "picture_url", None)
        data = json.dumps(asdict(obj)) if isinstance(obj, TrackInfo) else None
        cursor = await self._db.conn.execute(
            """INSERT OR IGNORE INTO library
               (user_id, kind, source, source_id, title, subtitle, cover_url, added_at, data)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)""",
            (user_id, kind, source, source_id, title, subtitle, cover_url, added_at or _now(), data),
        )
        await self._db.conn.commit()
        return bool(cursor.rowcount)

    async def library_get(self, user_id: int, kind: str, source: str, source_id: str) -> LibraryItem | None:
        cursor = await self._db.conn.execute(
            """SELECT kind, source, source_id, title, subtitle, cover_url, added_at, data
               FROM library WHERE user_id=? AND kind=? AND source=? AND source_id=?""",
            (user_id, kind, source, source_id),
        )
        row = await cursor.fetchone()
        return _library_item(row) if row else None

    async def library_fill_track(self, user_id: int, track: TrackInfo) -> None:
        """Complète la fiche d'un titre ajouté avant qu'on la garde."""
        await self._db.conn.execute(
            "UPDATE library SET data=? WHERE user_id=? AND kind='track' AND source=? AND source_id=? AND data IS NULL",
            (json.dumps(asdict(track)), user_id, track.source, track.source_id),
        )
        await self._db.conn.commit()

    async def library_has_title(self, user_id: int, title: str, artist: str) -> bool:
        """Un titre de même nom et même artiste est-il déjà dans la
        bibliothèque (quelle que soit sa source) ?"""
        cursor = await self._db.conn.execute(
            """SELECT 1 FROM library WHERE user_id=? AND kind='track'
               AND lower(title)=lower(?) AND lower(subtitle) LIKE lower(?) || '%' LIMIT 1""",
            (user_id, title, artist),
        )
        return (await cursor.fetchone()) is not None

    async def library_remove(self, user_id: int, kind: str, source: str, source_id: str) -> None:
        await self._db.conn.execute(
            "DELETE FROM library WHERE user_id=? AND kind=? AND source=? AND source_id=?",
            (user_id, kind, source, source_id),
        )
        await self._db.conn.commit()

    async def library_list(
        self, user_id: int, kind: str, offset: int = 0, limit: int = 5
    ) -> tuple[list[LibraryItem], int]:
        cursor = await self._db.conn.execute(
            "SELECT COUNT(*) AS c FROM library WHERE user_id=? AND kind=?", (user_id, kind)
        )
        total = (await cursor.fetchone())["c"]
        cursor = await self._db.conn.execute(
            """SELECT kind, source, source_id, title, subtitle, cover_url, added_at, data
               FROM library WHERE user_id=? AND kind=?
               ORDER BY added_at DESC LIMIT ? OFFSET ?""",
            (user_id, kind, limit, offset),
        )
        rows = await cursor.fetchall()
        items = [_library_item(r) for r in rows]
        return items, total

    # -- Historique --------------------------------------------------

    async def history_add(self, user_id: int, obj: TrackInfo | AlbumInfo | ArtistInfo) -> None:
        source, source_id, title, subtitle = _item_from_object(obj)
        cover_url = getattr(obj, "cover_url", None) or getattr(obj, "picture_url", None)
        await self._db.conn.execute(
            """INSERT INTO history (user_id, source, source_id, title, subtitle, cover_url, viewed_at)
               VALUES (?, ?, ?, ?, ?, ?, ?)
               ON CONFLICT(user_id, source, source_id)
               DO UPDATE SET viewed_at=excluded.viewed_at, title=excluded.title,
                              subtitle=excluded.subtitle, cover_url=excluded.cover_url""",
            (user_id, source, source_id, title, subtitle, cover_url, _now()),
        )
        await self._db.conn.commit()

    async def history_list(
        self, user_id: int, offset: int = 0, limit: int = 5
    ) -> tuple[list[HistoryItem], int]:
        cursor = await self._db.conn.execute(
            "SELECT COUNT(*) AS c FROM history WHERE user_id=?", (user_id,)
        )
        total = (await cursor.fetchone())["c"]
        cursor = await self._db.conn.execute(
            """SELECT source, source_id, title, subtitle, cover_url, viewed_at
               FROM history WHERE user_id=? ORDER BY viewed_at DESC LIMIT ? OFFSET ?""",
            (user_id, limit, offset),
        )
        rows = await cursor.fetchall()
        return [HistoryItem(**dict(r)) for r in rows], total

    async def history_clear(self, user_id: int) -> None:
        await self._db.conn.execute("DELETE FROM history WHERE user_id=?", (user_id,))
        await self._db.conn.commit()

    # -- Écoutes (stats) ---------------------------------------------

    async def plays_add(self, user_id: int, plays: list[Play]) -> list[Play]:
        """Ajoute des écoutes ; les doublons exacts (même instant, titre,
        artiste) sont ignorés — un import relancé ou une écoute renvoyée par
        l'app après une coupure réseau ne compte pas deux fois. Renvoie les
        écoutes réellement ajoutées."""
        added: list[Play] = []
        for p in plays:
            cursor = await self._db.conn.execute(
                f"INSERT OR IGNORE INTO plays (user_id, {_PLAY_COLUMNS}) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                (
                    user_id, p.played_at, p.title, p.artist, p.album, p.source, p.source_id,
                    p.artist_source_id, p.album_source_id, p.cover_url, p.duration_seconds,
                    p.listened_seconds, p.origin, p.lat, p.lon,
                ),
            )
            if cursor.rowcount:
                added.append(p)
        await self._db.conn.commit()
        return added

    async def plays_timestamps(self, user_id: int, origin: str) -> set[str]:
        cursor = await self._db.conn.execute(
            "SELECT played_at FROM plays WHERE user_id=? AND origin=?", (user_id, origin)
        )
        return {r["played_at"] for r in await cursor.fetchall()}

    async def plays_between(self, user_id: int, start: str | None, end: str | None) -> list[Play]:
        """Écoutes de [start, end[ (horodatages ISO UTC), ordre chronologique."""
        clauses, params = ["user_id=?"], [user_id]
        if start:
            clauses.append("played_at >= ?")
            params.append(start)
        if end:
            clauses.append("played_at < ?")
            params.append(end)
        cursor = await self._db.conn.execute(
            f"SELECT {_PLAY_COLUMNS} FROM plays WHERE {' AND '.join(clauses)} ORDER BY played_at",
            params,
        )
        return [Play(**dict(r)) for r in await cursor.fetchall()]

    async def plays_recent(self, user_id: int, limit: int = 50) -> list[Play]:
        cursor = await self._db.conn.execute(
            f"SELECT {_PLAY_COLUMNS} FROM plays WHERE user_id=? ORDER BY played_at DESC LIMIT ?",
            (user_id, limit),
        )
        return [Play(**dict(r)) for r in await cursor.fetchall()]

    async def plays_top_tracks(self, since: str, limit: int) -> list[tuple[str, str]]:
        """Titres les plus écoutés depuis `since`, tous comptes confondus
        (karaoké préparé la nuit)."""
        cursor = await self._db.conn.execute(
            "SELECT source, source_id FROM plays WHERE source IS NOT NULL AND source_id IS NOT NULL "
            "AND played_at >= ? GROUP BY source, source_id ORDER BY COUNT(*) DESC, MAX(played_at) DESC LIMIT ?",
            (since, limit),
        )
        return [(r[0], r[1]) for r in await cursor.fetchall()]

    async def plays_trending(self, since: str, limit: int) -> list[dict]:
        """Les titres du catalogue les plus écoutés depuis `since`, tous comptes confondus et sans dire par qui (page Clips)."""
        cursor = await self._db.conn.execute(
            "SELECT source, source_id, title, artist, album, cover_url, duration_seconds, artist_source_id, album_source_id "
            "FROM plays WHERE source IN ('deezer', 'apple', 'spotify', 'youtube', 'soundcloud') AND source_id IS NOT NULL "
            "AND played_at >= ? GROUP BY source, source_id ORDER BY COUNT(*) DESC, MAX(played_at) DESC LIMIT ?",
            (since, limit),
        )
        return [dict(r) for r in await cursor.fetchall()]

    async def plays_first_by_artist(self, user_id: int) -> dict[str, str]:
        """Première écoute de chaque artiste (clé : nom en minuscules) — pour
        repérer les découvertes d'une période."""
        cursor = await self._db.conn.execute(
            "SELECT lower(artist) AS k, MIN(played_at) AS first FROM plays WHERE user_id=? GROUP BY lower(artist)",
            (user_id,),
        )
        return {r["k"]: r["first"] for r in await cursor.fetchall()}

    async def plays_days(self, user_id: int) -> list[str]:
        """Horodatages de toutes les écoutes (pour la série de jours)."""
        cursor = await self._db.conn.execute(
            "SELECT played_at FROM plays WHERE user_id=? ORDER BY played_at", (user_id,)
        )
        return [r["played_at"] for r in await cursor.fetchall()]

    async def plays_latest(self, user_id: int, origin: str) -> str | None:
        cursor = await self._db.conn.execute(
            "SELECT MAX(played_at) AS m FROM plays WHERE user_id=? AND origin=?", (user_id, origin)
        )
        row = await cursor.fetchone()
        return row["m"] if row else None

    # -- Comptes de l'app (connexion Last.fm) ---------------------------

    async def account_by_username(self, username: str) -> Account | None:
        cursor = await self._db.conn.execute(
            "SELECT * FROM app_accounts WHERE lastfm_username=? COLLATE NOCASE", (username,)
        )
        row = await cursor.fetchone()
        return _account(row) if row else None

    async def account_by_id(self, account_id: int) -> Account | None:
        cursor = await self._db.conn.execute("SELECT * FROM app_accounts WHERE id=?", (account_id,))
        row = await cursor.fetchone()
        return _account(row) if row else None

    async def upsert_account(
        self,
        username: str,
        display_name: str | None,
        avatar_url: str | None,
        session_key: str | None,
        is_admin: bool,
        legacy_user_id: int,
    ) -> tuple[Account, bool]:
        """Crée le compte à la première connexion (en attente, sauf admin),
        ou met à jour son profil et sa clé Last.fm. Renvoie (compte, créé)."""
        existing = await self.account_by_username(username)
        if existing is not None:
            await self._db.conn.execute(
                """UPDATE app_accounts SET display_name=?, avatar_url=?, lastfm_session_key=COALESCE(?, lastfm_session_key),
                   is_admin=MAX(is_admin, ?), status=CASE WHEN ? THEN 'approved' ELSE status END WHERE id=?""",
                (display_name, avatar_url, session_key, int(is_admin), int(is_admin), existing.id),
            )
            await self._db.conn.commit()
            return await self.account_by_id(existing.id), False

        # Le premier admin garde les données de l'ancien jeton unique.
        cursor = await self._db.conn.execute("SELECT 1 FROM app_accounts WHERE user_id=?", (legacy_user_id,))
        takes_legacy = is_admin and await cursor.fetchone() is None
        next_id = await self._next_account_number()
        user_id = legacy_user_id if takes_legacy else ACCOUNT_USER_ID_BASE + next_id
        now = _now()
        cursor = await self._db.conn.execute(
            """INSERT INTO app_accounts (lastfm_username, display_name, avatar_url, status, is_admin, user_id,
                                         lastfm_session_key, created_at, decided_at)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)""",
            (username, display_name, avatar_url, "approved" if is_admin else "pending", int(is_admin),
             user_id, session_key, now, now if is_admin else None),
        )
        await self._db.conn.commit()
        return await self.account_by_id(cursor.lastrowid), True

    async def list_accounts(self) -> list[Account]:
        cursor = await self._db.conn.execute(
            """SELECT * FROM app_accounts
               ORDER BY CASE status WHEN 'pending' THEN 0 WHEN 'approved' THEN 1 ELSE 2 END, created_at DESC"""
        )
        return [_account(r) for r in await cursor.fetchall()]

    async def set_account_status(self, account_id: int, status: str, decided_by: int | None) -> None:
        await self._db.conn.execute(
            "UPDATE app_accounts SET status=?, decided_at=?, decided_by=? WHERE id=?",
            (status, _now(), decided_by, account_id),
        )
        if status != "approved":
            await self._db.conn.execute("DELETE FROM app_sessions WHERE account_id=?", (account_id,))
        await self._db.conn.commit()

    async def set_account_admin(self, account_id: int, is_admin: bool) -> None:
        await self._db.conn.execute("UPDATE app_accounts SET is_admin=? WHERE id=?", (int(is_admin), account_id))
        await self._db.conn.commit()

    async def account_by_user_id(self, user_id: int) -> Account | None:
        cursor = await self._db.conn.execute("SELECT * FROM app_accounts WHERE user_id=?", (user_id,))
        row = await cursor.fetchone()
        return _account(row) if row else None

    async def set_account_sharing(self, account_id: int, enabled: bool) -> None:
        await self._db.conn.execute(
            "UPDATE app_accounts SET share_listening=? WHERE id=?", (int(enabled), account_id)
        )
        await self._db.conn.commit()

    async def set_account_scrobbling(self, account_id: int, enabled: bool) -> None:
        await self._db.conn.execute(
            "UPDATE app_accounts SET scrobble_to_lastfm=? WHERE id=?", (int(enabled), account_id)
        )
        await self._db.conn.commit()

    async def create_session(self, account_id: int) -> str:
        token = secrets.token_urlsafe(32)
        now = _now()
        await self._db.conn.execute(
            "INSERT INTO app_sessions (token_hash, account_id, created_at, last_used_at) VALUES (?, ?, ?, ?)",
            (_hash_token(token), account_id, now, now),
        )
        await self._db.conn.commit()
        return token

    async def account_for_session(self, token: str) -> Account | None:
        cursor = await self._db.conn.execute(
            """SELECT a.*, (SELECT uid FROM supabase_links WHERE account_id = a.id) AS supabase_uid
               FROM app_sessions s JOIN app_accounts a ON a.id = s.account_id
               WHERE s.token_hash=?""",
            (_hash_token(token),),
        )
        row = await cursor.fetchone()
        return _account(row) if row else None

    async def delete_sessions_of(self, account_id: int) -> None:
        await self._db.conn.execute("DELETE FROM app_sessions WHERE account_id=?", (account_id,))
        await self._db.conn.commit()

    async def delete_session(self, token: str) -> None:
        await self._db.conn.execute("DELETE FROM app_sessions WHERE token_hash=?", (_hash_token(token),))
        await self._db.conn.commit()

    # -- Comptes Supabase ------------------------------------------------

    async def account_for_uid(self, uid: str) -> Account | None:
        cursor = await self._db.conn.execute(
            "SELECT a.*, l.uid AS supabase_uid FROM supabase_links l JOIN app_accounts a ON a.id = l.account_id WHERE l.uid=?",
            (uid,),
        )
        row = await cursor.fetchone()
        return _account(row) if row else None

    async def accounts_for_uids(self, uids: list[str]) -> list[Account]:
        if not uids:
            return []
        marks = ",".join("?" for _ in uids)
        cursor = await self._db.conn.execute(
            f"SELECT a.*, l.uid AS supabase_uid FROM supabase_links l JOIN app_accounts a ON a.id = l.account_id WHERE l.uid IN ({marks})",
            uids,
        )
        return [_account(r) for r in await cursor.fetchall()]

    async def ensure_account_for_uid(
        self, uid: str, username: str, display_name: str | None, avatar_url: str | None, is_admin: bool
    ) -> Account:
        async with self._accounts_lock:
            return await self._ensure_account_for_uid(uid, username, display_name, avatar_url, is_admin)

    async def _ensure_account_for_uid(
        self, uid: str, username: str, display_name: str | None, avatar_url: str | None, is_admin: bool
    ) -> Account:
        """Compte de données d'une personne Supabase, créé à sa première requête (accepté d'office : la modération
        est faite par sona-accounts). Le pseudo Last.fm (obligatoire dans l'ancienne table) devient `sb:<uuid>`."""
        existing = await self.account_for_uid(uid)
        if existing is not None:
            if (existing.display_name, existing.avatar_url, existing.is_admin) != (display_name, avatar_url, is_admin):
                await self._db.conn.execute(
                    "UPDATE app_accounts SET display_name=?, avatar_url=?, is_admin=? WHERE id=?",
                    (display_name, avatar_url, int(is_admin), existing.id),
                )
                await self._db.conn.commit()
                return await self.account_for_uid(uid)
            return existing
        async with self._db.transaction() as conn:
            next_id = await self._next_account_number(conn)
            now = _now()
            cursor = await conn.execute(
                """INSERT INTO app_accounts (lastfm_username, display_name, avatar_url, status, is_admin, user_id, created_at, decided_at)
                   VALUES (?, ?, ?, 'approved', ?, ?, ?, ?)""",
                (f"sb:{uid}", display_name or username, avatar_url, int(is_admin), ACCOUNT_USER_ID_BASE + next_id, now, now),
            )
            await conn.execute(
                "INSERT INTO supabase_links (uid, account_id, created_at) VALUES (?, ?, ?)", (uid, cursor.lastrowid, now)
            )
        return await self.account_for_uid(uid)

    async def relink_uid(self, uid: str, account_id: int) -> None:
        """Rattache un compte Supabase à un ancien compte (et donc à toutes ses données). Ce qui a été fait avec
        le compte provisoire créé à la première requête passe sur l'ancien, puis le provisoire est supprimé."""
        async with self._db.transaction() as conn:
            cursor = await conn.execute("SELECT account_id FROM supabase_links WHERE uid=?", (uid,))
            row = await cursor.fetchone()
            await conn.execute("DELETE FROM supabase_links WHERE uid=?", (uid,))
            await conn.execute(
                "INSERT INTO supabase_links (uid, account_id, created_at) VALUES (?, ?, ?)", (uid, account_id, _now())
            )
            if row is not None and row["account_id"] != account_id:
                ids = await (await conn.execute(
                    "SELECT (SELECT user_id FROM app_accounts WHERE id=? AND lastfm_username LIKE 'sb:%') AS old,"
                    " (SELECT user_id FROM app_accounts WHERE id=?) AS kept", (row["account_id"], account_id))).fetchone()
                if ids["old"] is not None and ids["kept"] is not None:
                    for table in self._USER_TABLES:
                        # En cas de doublon (même favori des deux côtés), celui de l'ancien compte reste.
                        await conn.execute(f"UPDATE OR IGNORE {table} SET user_id=? WHERE user_id=?", (ids["kept"], ids["old"]))
                        await conn.execute(f"DELETE FROM {table} WHERE user_id=?", (ids["old"],))
                await conn.execute("DELETE FROM app_accounts WHERE id=? AND lastfm_username LIKE 'sb:%'", (row["account_id"],))
                await conn.execute("DELETE FROM app_sessions WHERE account_id=?", (row["account_id"],))

    # -- Fichiers envoyés (« Mes fichiers ») -----------------------------

    async def upload_usage(self, user_id: int) -> tuple[int, int]:
        cursor = await self._db.conn.execute("SELECT COUNT(*) AS n, COALESCE(SUM(size), 0) AS s FROM uploads WHERE user_id=?", (user_id,))
        row = await cursor.fetchone()
        return row["n"], row["s"]

    async def upload_add(self, row: dict, max_files: int, max_bytes: int) -> bool:
        """Enregistre le fichier si la place le permet (vérification et écriture en une instruction)."""
        cursor = await self._db.conn.execute(
            """INSERT INTO uploads (id, user_id, title, artist, album, duration_seconds, mime, size, path, chunks, created_at)
               SELECT :id, :user_id, :title, :artist, :album, :duration_seconds, :mime, :size, :path, :chunks, :created_at
               WHERE (SELECT COUNT(*) FROM uploads WHERE user_id=:user_id) < :max_files
                 AND (SELECT COALESCE(SUM(size), 0) FROM uploads WHERE user_id=:user_id) + :size <= :max_bytes""",
            {"chunks": None, **row, "created_at": _now(), "max_files": max_files, "max_bytes": max_bytes},
        )
        await self._db.conn.commit()
        return cursor.rowcount > 0

    async def upload_list(self, user_id: int) -> list[dict]:
        cursor = await self._db.conn.execute("SELECT * FROM uploads WHERE user_id=? ORDER BY created_at DESC, rowid DESC", (user_id,))
        return [dict(r) for r in await cursor.fetchall()]

    async def upload_get(self, user_id: int, upload_id: str) -> dict | None:
        cursor = await self._db.conn.execute("SELECT * FROM uploads WHERE id=? AND user_id=?", (upload_id, user_id))
        row = await cursor.fetchone()
        return dict(row) if row else None

    async def upload_delete(self, user_id: int, upload_id: str) -> dict | None:
        """Retire le fichier, ses favoris et ses places dans les playlists ; rend sa fiche."""
        row = await self.upload_get(user_id, upload_id)
        if row is None:
            return None
        async with self._db.transaction() as conn:
            await conn.execute("DELETE FROM library WHERE source='upload' AND source_id=?", (upload_id,))
            await conn.execute("DELETE FROM playlist_tracks WHERE source='upload' AND source_id=?", (upload_id,))
            await conn.execute("DELETE FROM uploads WHERE id=?", (upload_id,))
        return row

    # -- Export et suppression d'un compte (RGPD) -----------------------

    _USER_TABLES = ("uploads", "users", "library", "history", "plays", "playlists", "track_moments", "tv_screens", "public_links", "connect_saved", "share_links")
    _SECRET_COLUMNS = {"tv_screens": ("lounge_token",), "uploads": ("path", "chunks")}

    async def export_user_data(self, user_id: int) -> dict:
        """Toutes les données musicales de la personne, en JSON (sans jetons ni clés)."""
        out: dict[str, list] = {}
        for table in self._USER_TABLES:
            cursor = await self._db.conn.execute(f"SELECT * FROM {table} WHERE user_id=?", (user_id,))
            hidden = self._SECRET_COLUMNS.get(table, ())
            out[table] = [{k: v for k, v in dict(r).items() if k not in hidden} for r in await cursor.fetchall()]
        cursor = await self._db.conn.execute(
            "SELECT t.* FROM playlist_tracks t JOIN playlists p ON p.id = t.playlist_id WHERE p.user_id=? ORDER BY t.playlist_id, t.position",
            (user_id,),
        )
        out["playlist_tracks"] = [dict(r) for r in await cursor.fetchall()]
        return out

    async def delete_user_data(self, user_id: int) -> None:
        """Supprime TOUT ce que le serveur musique garde sur la personne (le compte lui-même compris)."""
        async with self._db.transaction() as conn:
            await conn.execute("DELETE FROM sosie_matches WHERE user_id=? OR match_user_id=?", (user_id, user_id))
            await conn.execute("DELETE FROM playlist_import_items WHERE playlist_id IN (SELECT id FROM playlists WHERE user_id=?)", (user_id,))
            await conn.execute("DELETE FROM playlist_tracks WHERE playlist_id IN (SELECT id FROM playlists WHERE user_id=?)", (user_id,))
            for table in self._USER_TABLES:
                await conn.execute(f"DELETE FROM {table} WHERE user_id=?", (user_id,))
            cursor = await conn.execute("SELECT id FROM app_accounts WHERE user_id=?", (user_id,))
            for row in await cursor.fetchall():
                await conn.execute("DELETE FROM app_sessions WHERE account_id=?", (row["id"],))
                await conn.execute("DELETE FROM supabase_links WHERE account_id=?", (row["id"],))
            await conn.execute("DELETE FROM app_accounts WHERE user_id=?", (user_id,))

    async def playlist_set_visibility(self, playlist_id: int, owner_user_id: int, visibility: str) -> bool:
        cursor = await self._db.conn.execute(
            "UPDATE playlists SET visibility=? WHERE id=? AND user_id=?", (visibility, playlist_id, owner_user_id)
        )
        await self._db.conn.commit()
        return cursor.rowcount > 0

    async def uid_linked_to(self, account_id: int) -> str | None:
        cursor = await self._db.conn.execute("SELECT uid FROM supabase_links WHERE account_id=?", (account_id,))
        row = await cursor.fetchone()
        return row["uid"] if row else None

    # -- Cache audio Telegram -----------------------------------------

    async def cache_get(self, source: str, source_id: str, fmt: str, quality: str) -> str | None:
        cursor = await self._db.conn.execute(
            """SELECT telegram_file_id FROM audio_cache
               WHERE source=? AND source_id=? AND format=? AND quality=?""",
            (source, source_id, fmt, quality),
        )
        row = await cursor.fetchone()
        return row["telegram_file_id"] if row else None

    async def cache_get_many(
        self, keys: list[tuple[str, str]], fmt: str, quality: str
    ) -> dict[tuple[str, str], str]:
        """Cherche plusieurs morceaux d'un coup dans le cache audio.

        Sert au panneau de suggestions (mode inline), qui est interrogé à
        chaque frappe : une requête par résultat serait du gaspillage."""
        if not keys:
            return {}
        placeholders = ",".join("?" for _ in keys)
        cursor = await self._db.conn.execute(
            f"""SELECT source, source_id, telegram_file_id FROM audio_cache
                WHERE format=? AND quality=? AND source_id IN ({placeholders})""",
            (fmt, quality, *(source_id for _, source_id in keys)),
        )
        rows = await cursor.fetchall()
        found = {(r["source"], r["source_id"]): r["telegram_file_id"] for r in rows}
        # Le filtre SQL ne porte que sur source_id : on recoupe la source ici.
        return {key: found[key] for key in keys if key in found}

    async def cache_set(
        self,
        source: str,
        source_id: str,
        fmt: str,
        quality: str,
        file_id: str,
        file_unique_id: str | None,
    ) -> None:
        await self._db.conn.execute(
            """INSERT INTO audio_cache
               (source, source_id, format, quality, telegram_file_id, telegram_file_unique_id, created_at)
               VALUES (?, ?, ?, ?, ?, ?, ?)
               ON CONFLICT(source, source_id, format, quality)
               DO UPDATE SET telegram_file_id=excluded.telegram_file_id,
                              telegram_file_unique_id=excluded.telegram_file_unique_id""",
            (source, source_id, fmt, quality, file_id, file_unique_id, _now()),
        )
        await self._db.conn.commit()

    # -- Cache audio persistant (API / app iOS) ------------------------

    async def stream_cache_get(
        self, source: str, source_id: str, fmt: str, quality: str
    ) -> tuple[str, str] | None:
        """Renvoie `(file_path, content_type)` si le morceau est déjà sur
        disque pour ce format/cette qualité, sinon None."""
        cursor = await self._db.conn.execute(
            """SELECT file_path, content_type FROM stream_cache
               WHERE source=? AND source_id=? AND format=? AND quality=?""",
            (source, source_id, fmt, quality),
        )
        row = await cursor.fetchone()
        return (row["file_path"], row["content_type"]) if row else None

    async def stream_cache_set(
        self, source: str, source_id: str, fmt: str, quality: str, file_path: str, content_type: str
    ) -> None:
        await self._db.conn.execute(
            """INSERT INTO stream_cache (source, source_id, format, quality, file_path, content_type, created_at)
               VALUES (?, ?, ?, ?, ?, ?, ?)
               ON CONFLICT(source, source_id, format, quality)
               DO UPDATE SET file_path=excluded.file_path, content_type=excluded.content_type""",
            (source, source_id, fmt, quality, file_path, content_type, _now()),
        )
        await self._db.conn.commit()

    async def stream_cache_delete(self, source: str, source_id: str) -> list[str]:
        """Oublie les fichiers en cache d'un morceau (tous formats) ; renvoie
        leurs chemins, à supprimer du disque."""
        cursor = await self._db.conn.execute(
            "SELECT file_path FROM stream_cache WHERE source=? AND source_id=?", (source, source_id)
        )
        paths = [r["file_path"] for r in await cursor.fetchall()]
        await self._db.conn.execute("DELETE FROM stream_cache WHERE source=? AND source_id=?", (source, source_id))
        await self._db.conn.commit()
        return paths

    # -- Coffre audio Drivecord (services/audio_vault.py) ---------------

    async def vault_get(self, source: str, source_id: str, fmt: str, quality: str) -> dict | None:
        cursor = await self._db.conn.execute(
            """SELECT filename, size, chunks, content_type FROM audio_vault
               WHERE source=? AND source_id=? AND format=? AND quality=?""",
            (source, source_id, fmt, quality),
        )
        row = await cursor.fetchone()
        return dict(row) if row else None

    async def vault_set(
        self, source: str, source_id: str, fmt: str, quality: str, filename: str, size: int,
        chunks: str, content_type: str,
    ) -> None:
        await self._db.conn.execute(
            """INSERT INTO audio_vault (source, source_id, format, quality, filename, size, chunks, content_type, created_at)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
               ON CONFLICT(source, source_id, format, quality)
               DO UPDATE SET filename=excluded.filename, size=excluded.size, chunks=excluded.chunks,
                             content_type=excluded.content_type""",
            (source, source_id, fmt, quality, filename, size, chunks, content_type, _now()),
        )
        await self._db.conn.commit()

    async def vault_delete(self, source: str, source_id: str) -> list[dict]:
        """Oublie les copies d'un titre (tous formats) ; renvoie leurs morceaux, à effacer de Discord."""
        cursor = await self._db.conn.execute(
            "SELECT chunks FROM audio_vault WHERE source=? AND source_id=?", (source, source_id)
        )
        rows = [dict(r) for r in await cursor.fetchall()]
        await self._db.conn.execute("DELETE FROM audio_vault WHERE source=? AND source_id=?", (source, source_id))
        await self._db.conn.commit()
        return rows

    async def vault_missing(self, limit: int) -> list[dict]:
        """Titres du cache disque pas encore dans le coffre, les plus récents d'abord (rattrapage)."""
        cursor = await self._db.conn.execute(
            """SELECT s.source, s.source_id, s.format, s.quality, s.file_path, s.content_type
               FROM stream_cache s
               LEFT JOIN audio_vault v ON v.source=s.source AND v.source_id=s.source_id
                                      AND v.format=s.format AND v.quality=s.quality
               WHERE v.source IS NULL
               ORDER BY s.created_at DESC LIMIT ?""",
            (limit,),
        )
        return [dict(r) for r in await cursor.fetchall()]

    async def vault_stats(self) -> dict:
        cursor = await self._db.conn.execute("SELECT COUNT(*) AS n, COALESCE(SUM(size), 0) AS bytes FROM audio_vault")
        row = await cursor.fetchone()
        return {"files": row["n"], "bytes": row["bytes"]}

    async def stream_source_set(self, source: str, source_id: str, video_id: str) -> None:
        await self._db.conn.execute(
            """INSERT INTO stream_sources (source, source_id, video_id, updated_at) VALUES (?, ?, ?, ?)
               ON CONFLICT(source, source_id) DO UPDATE SET video_id=excluded.video_id, updated_at=excluded.updated_at""",
            (source, source_id, video_id, _now()),
        )
        await self._db.conn.commit()

    async def stream_source_forget(self, source: str, source_id: str, video_id: str) -> None:
        """Oublie la source retenue pour ce morceau, si c'est bien `video_id`."""
        await self._db.conn.execute(
            "DELETE FROM stream_sources WHERE source=? AND source_id=? AND video_id=?", (source, source_id, video_id)
        )
        await self._db.conn.commit()

    # -- Écrans TV / PS5 ------------------------------------------------------

    async def tv_screens(self, user_id: int) -> list[dict]:
        cursor = await self._db.conn.execute(
            "SELECT screen_id, name, linked_at FROM tv_screens WHERE user_id=? ORDER BY linked_at DESC", (user_id,)
        )
        return [dict(r) for r in await cursor.fetchall()]

    async def tv_screen_get(self, user_id: int, screen_id: str) -> dict | None:
        cursor = await self._db.conn.execute(
            "SELECT screen_id, name, lounge_token FROM tv_screens WHERE user_id=? AND screen_id=?",
            (user_id, screen_id),
        )
        row = await cursor.fetchone()
        return dict(row) if row else None

    async def tv_screen_add(self, user_id: int, screen_id: str, name: str, lounge_token: str) -> None:
        await self._db.conn.execute(
            """INSERT INTO tv_screens (user_id, screen_id, name, lounge_token, linked_at) VALUES (?, ?, ?, ?, ?)
               ON CONFLICT (user_id, screen_id) DO UPDATE SET name=excluded.name, lounge_token=excluded.lounge_token""",
            (user_id, screen_id, name, lounge_token, _now()),
        )
        await self._db.conn.commit()

    async def tv_screen_set_token(self, user_id: int, screen_id: str, lounge_token: str) -> None:
        await self._db.conn.execute(
            "UPDATE tv_screens SET lounge_token=? WHERE user_id=? AND screen_id=?", (lounge_token, user_id, screen_id)
        )
        await self._db.conn.commit()

    async def tv_screen_remove(self, user_id: int, screen_id: str) -> None:
        await self._db.conn.execute("DELETE FROM tv_screens WHERE user_id=? AND screen_id=?", (user_id, screen_id))
        await self._db.conn.commit()

    async def public_link(self, user_id: int) -> str | None:
        cursor = await self._db.conn.execute("SELECT token FROM public_links WHERE user_id=?", (user_id,))
        row = await cursor.fetchone()
        return row["token"] if row else None

    async def public_link_set(self, user_id: int, token: str) -> None:
        await self._db.conn.execute(
            """INSERT INTO public_links (user_id, token, created_at) VALUES (?, ?, ?)
               ON CONFLICT (user_id) DO UPDATE SET token=excluded.token, created_at=excluded.created_at""",
            (user_id, token, _now()),
        )
        await self._db.conn.commit()

    async def public_link_delete(self, user_id: int) -> None:
        await self._db.conn.execute("DELETE FROM public_links WHERE user_id=?", (user_id,))
        await self._db.conn.commit()

    async def public_link_user(self, token: str) -> int | None:
        cursor = await self._db.conn.execute("SELECT user_id FROM public_links WHERE token=?", (token,))
        row = await cursor.fetchone()
        return row["user_id"] if row else None

    async def connect_saved(self, user_id: int) -> list[dict]:
        cursor = await self._db.conn.execute(
            """SELECT device_id, name, kind, saved_at, label FROM connect_saved
               WHERE user_id=? AND hidden=0 ORDER BY saved_at""",
            (user_id,),
        )
        return [dict(r) for r in await cursor.fetchall()]

    async def connect_save(self, user_id: int, device_id: str, name: str, kind: str) -> None:
        await self._db.conn.execute(
            """INSERT INTO connect_saved (user_id, device_id, name, kind, saved_at) VALUES (?, ?, ?, ?, ?)
               ON CONFLICT (user_id, device_id) DO UPDATE SET name=excluded.name, kind=excluded.kind, hidden=0""",
            (user_id, device_id, name, kind, _now()),
        )
        await self._db.conn.commit()

    async def connect_autosave(self, user_id: int, device_id: str, name: str, kind: str) -> None:
        """Enregistre un appareil s'il ne l'est pas déjà — jamais un appareil oublié."""
        await self._db.conn.execute(
            """INSERT INTO connect_saved (user_id, device_id, name, kind, saved_at) SELECT ?1, ?2, ?3, ?4, ?5
               WHERE (SELECT COUNT(*) FROM connect_saved WHERE user_id=?1 AND hidden=0) < 20
                  OR EXISTS (SELECT 1 FROM connect_saved WHERE user_id=?1 AND device_id=?2)
               ON CONFLICT (user_id, device_id) DO UPDATE SET name=excluded.name""",
            (user_id, device_id, name, kind, _now()),
        )
        await self._db.conn.commit()

    async def connect_rename(self, user_id: int, device_id: str, label: str | None) -> bool:
        cursor = await self._db.conn.execute(
            "UPDATE connect_saved SET label=? WHERE user_id=? AND device_id=? AND hidden=0", (label, user_id, device_id)
        )
        await self._db.conn.commit()
        return cursor.rowcount > 0

    async def connect_forget(self, user_id: int, device_id: str) -> None:
        await self._db.conn.execute(
            "UPDATE connect_saved SET hidden=1, label=NULL WHERE user_id=? AND device_id=?", (user_id, device_id)
        )
        await self._db.conn.commit()

    async def known_track(self, source: str, source_id: str) -> TrackInfo | None:
        """Fiche d'un titre déjà rencontré (playlist, écoutes) : de quoi le
        lire quand sa source d'origine ne le retrouve plus."""
        cursor = await self._db.conn.execute(
            f"SELECT {_PLAYLIST_TRACK_COLUMNS} FROM playlist_tracks WHERE source=? AND source_id=? LIMIT 1",
            (source, source_id),
        )
        row = await cursor.fetchone()
        if row:
            return TrackInfo(**dict(row))
        cursor = await self._db.conn.execute(
            """SELECT title, artist, album, duration_seconds, cover_url, artist_source_id, album_source_id
               FROM plays WHERE source=? AND source_id=? ORDER BY played_at DESC LIMIT 1""",
            (source, source_id),
        )
        row = await cursor.fetchone()
        if row:
            d = dict(row)
            return TrackInfo(source, source_id, d["title"], d["artist"], d["album"], None,
                             d["duration_seconds"], d["cover_url"], d["artist_source_id"], d["album_source_id"])
        return None

    async def stream_source_get(self, source: str, source_id: str) -> str | None:
        cursor = await self._db.conn.execute(
            "SELECT video_id FROM stream_sources WHERE source=? AND source_id=?", (source, source_id)
        )
        row = await cursor.fetchone()
        return row["video_id"] if row else None

    async def reject_source(self, source: str, source_id: str, video_id: str) -> None:
        await self._db.conn.execute(
            """INSERT OR IGNORE INTO rejected_sources (source, source_id, video_id, rejected_at)
               VALUES (?, ?, ?, ?)""",
            (source, source_id, video_id, _now()),
        )
        await self._db.conn.execute(
            "DELETE FROM stream_sources WHERE source=? AND source_id=? AND video_id=?", (source, source_id, video_id)
        )
        await self._db.conn.commit()

    async def unreject_source(self, source: str, source_id: str, video_id: str) -> None:
        await self._db.conn.execute(
            "DELETE FROM rejected_sources WHERE source=? AND source_id=? AND video_id=?", (source, source_id, video_id)
        )
        await self._db.conn.commit()

    async def unreject_sources(self, source: str, source_id: str) -> int:
        """Réautorise les sources écartées par « Mauvaise version ? » pour un
        morceau. Renvoie leur nombre."""
        cursor = await self._db.conn.execute(
            "DELETE FROM rejected_sources WHERE source=? AND source_id=?", (source, source_id)
        )
        await self._db.conn.commit()
        return cursor.rowcount

    async def rejected_sources(self, source: str, source_id: str) -> set[str]:
        cursor = await self._db.conn.execute(
            "SELECT video_id FROM rejected_sources WHERE source=? AND source_id=?", (source, source_id)
        )
        return {r["video_id"] for r in await cursor.fetchall()}

    # -- Clips vidéo (services/clips.py) -------------------------------

    async def clip_get(self, source: str, source_id: str) -> dict | None:
        cursor = await self._db.conn.execute(
            """SELECT video_id, title, channel, kind, duration_seconds
               FROM clip_sources WHERE source=? AND source_id=?""",
            (source, source_id),
        )
        row = await cursor.fetchone()
        return dict(row) if row else None

    async def clip_set(
        self, source: str, source_id: str, video_id: str, title: str, channel: str, kind: str,
        duration_seconds: int | None,
    ) -> None:
        """Retient ce clip pour le morceau."""
        await self._db.conn.execute(
            """INSERT INTO clip_sources
                   (source, source_id, video_id, title, channel, kind, duration_seconds, updated_at)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?)
               ON CONFLICT(source, source_id) DO UPDATE SET
                   video_id=excluded.video_id, title=excluded.title, channel=excluded.channel, kind=excluded.kind,
                   duration_seconds=excluded.duration_seconds, updated_at=excluded.updated_at""",
            (source, source_id, video_id, title, channel, kind, duration_seconds, _now()),
        )
        await self._db.conn.commit()

    async def clip_reject(self, source: str, source_id: str, video_id: str) -> None:
        await self._db.conn.execute(
            "INSERT OR IGNORE INTO rejected_clips (source, source_id, video_id, rejected_at) VALUES (?, ?, ?, ?)",
            (source, source_id, video_id, _now()),
        )
        await self._db.conn.execute(
            "DELETE FROM clip_sources WHERE source=? AND source_id=? AND video_id=?", (source, source_id, video_id)
        )
        await self._db.conn.commit()

    async def clip_rejected(self, source: str, source_id: str) -> set[str]:
        cursor = await self._db.conn.execute(
            "SELECT video_id FROM rejected_clips WHERE source=? AND source_id=?", (source, source_id)
        )
        return {r["video_id"] for r in await cursor.fetchall()}

    async def clip_unreject_all(self, source: str, source_id: str) -> None:
        await self._db.conn.execute("DELETE FROM rejected_clips WHERE source=? AND source_id=?", (source, source_id))
        await self._db.conn.commit()

    # -- Accès (whitelist + invitations) -------------------------------

    async def bootstrap_admins(self, user_ids: list[int]) -> None:
        """Assure que les IDs configurés via .env existent en base comme admins.

        Idempotent : n'écrase jamais un utilisateur déjà présent (ex: un admin
        rétrogradé/retiré manuellement en base ne serait pas ré-ajouté... en
        fait si, par design : .env reste la source de vérité de démarrage).
        """
        for user_id in user_ids:
            await self._db.conn.execute(
                """INSERT INTO allowed_users (user_id, is_admin, added_by, added_at)
                   VALUES (?, 1, NULL, ?)
                   ON CONFLICT(user_id) DO UPDATE SET is_admin=1""",
                (user_id, _now()),
            )
        await self._db.conn.commit()

    async def is_allowed(self, user_id: int) -> bool:
        cursor = await self._db.conn.execute(
            "SELECT 1 FROM allowed_users WHERE user_id=?", (user_id,)
        )
        return (await cursor.fetchone()) is not None

    async def is_admin(self, user_id: int) -> bool:
        cursor = await self._db.conn.execute(
            "SELECT is_admin FROM allowed_users WHERE user_id=?", (user_id,)
        )
        row = await cursor.fetchone()
        return bool(row and row["is_admin"])

    async def set_admin(self, user_id: int, is_admin: bool) -> None:
        await self._db.conn.execute(
            "UPDATE allowed_users SET is_admin=? WHERE user_id=?", (int(is_admin), user_id)
        )
        await self._db.conn.commit()

    async def touch_display_name(self, user_id: int, display_name: str | None) -> None:
        if not display_name:
            return
        await self._db.conn.execute(
            "UPDATE allowed_users SET display_name=? WHERE user_id=?",
            (display_name, user_id),
        )
        await self._db.conn.commit()

    async def list_allowed_users(self) -> list[AllowedUser]:
        cursor = await self._db.conn.execute(
            "SELECT user_id, display_name, is_admin, added_at FROM allowed_users ORDER BY added_at ASC"
        )
        rows = await cursor.fetchall()
        return [
            AllowedUser(r["user_id"], r["display_name"], bool(r["is_admin"]), r["added_at"])
            for r in rows
        ]

    async def add_allowed_user(
        self, user_id: int, added_by: int | None, display_name: str | None = None
    ) -> None:
        await self._db.conn.execute(
            """INSERT OR IGNORE INTO allowed_users (user_id, display_name, is_admin, added_by, added_at)
               VALUES (?, ?, 0, ?, ?)""",
            (user_id, display_name, added_by, _now()),
        )
        await self._db.conn.commit()

    async def remove_allowed_user(self, user_id: int) -> None:
        await self._db.conn.execute(
            "DELETE FROM allowed_users WHERE user_id=? AND is_admin=0", (user_id,)
        )
        await self._db.conn.commit()

    async def list_admins(self) -> list[int]:
        cursor = await self._db.conn.execute(
            "SELECT user_id FROM allowed_users WHERE is_admin=1 ORDER BY added_at ASC"
        )
        return [row["user_id"] for row in await cursor.fetchall()]

    # -- Invitations ---------------------------------------------------

    async def create_invite(self, created_by: int, max_uses: int = 1) -> str:
        token = secrets.token_urlsafe(12)
        expires_at = (datetime.now(timezone.utc) + timedelta(hours=INVITE_TTL_HOURS)).isoformat()
        await self._db.conn.execute(
            """INSERT INTO invites (token, created_by, created_at, expires_at, max_uses, uses, revoked)
               VALUES (?, ?, ?, ?, ?, 0, 0)""",
            (token, created_by, _now(), expires_at, max(1, max_uses)),
        )
        await self._db.conn.commit()
        return token

    async def get_invite(self, token: str) -> Invite | None:
        cursor = await self._db.conn.execute(
            """SELECT token, created_by, created_at, expires_at, max_uses, uses, revoked
               FROM invites WHERE token=?""",
            (token,),
        )
        row = await cursor.fetchone()
        if row is None:
            return None
        return Invite(
            token=row["token"],
            created_by=row["created_by"],
            created_at=row["created_at"],
            expires_at=row["expires_at"],
            max_uses=row["max_uses"],
            uses=row["uses"],
            revoked=bool(row["revoked"]),
        )

    async def revoke_invite(self, token: str) -> None:
        await self._db.conn.execute("UPDATE invites SET revoked=1 WHERE token=?", (token,))
        await self._db.conn.commit()

    async def consume_invite(
        self, token: str, user_id: int, display_name: str | None
    ) -> tuple[InviteResult, int | None]:
        """Tente d'utiliser une invitation.

        Retourne `(résultat, id de l'auteur de l'invitation)`. L'id permet à
        l'appelant de prévenir l'admin que son lien vient de servir. Le
        résultat détaillé (expiré / épuisé / inconnu) est indispensable :
        répondre « bot privé » à quelqu'un qui présente un lien périmé lui
        laisse croire que le bot est cassé.
        """
        invite = await self.get_invite(token)
        if invite is None:
            return InviteResult.UNKNOWN, None
        if invite.revoked:
            return InviteResult.REVOKED, invite.created_by
        if invite.expires_at < _now():
            return InviteResult.EXPIRED, invite.created_by
        if await self.is_allowed(user_id):
            return InviteResult.ALREADY_ALLOWED, invite.created_by
        if invite.uses >= invite.max_uses:
            return InviteResult.EXHAUSTED, invite.created_by

        # `uses < max_uses` dans le UPDATE : deux invités qui cliquent en même
        # temps sur le même lien à usage unique ne peuvent pas passer tous les deux.
        cursor = await self._db.conn.execute(
            "UPDATE invites SET uses = uses + 1, used_by=?, used_at=? WHERE token=? AND uses < max_uses",
            (user_id, _now(), token),
        )
        if cursor.rowcount == 0:
            await self._db.conn.commit()
            return InviteResult.EXHAUSTED, invite.created_by

        await self._db.conn.execute(
            """INSERT OR IGNORE INTO allowed_users (user_id, display_name, is_admin, added_by, added_at)
               VALUES (?, ?, 0, ?, ?)""",
            (user_id, display_name, invite.created_by, _now()),
        )
        await self._db.conn.commit()
        return InviteResult.OK, invite.created_by

    # -- Demandes d'accès ----------------------------------------------

    async def record_access_request(
        self, user_id: int, display_name: str | None, username: str | None
    ) -> bool:
        """Enregistre (ou rafraîchit) une demande d'accès.

        Retourne True si c'est une nouvelle demande à notifier, False si une
        demande est déjà en attente (pour ne pas spammer les admins)."""
        cursor = await self._db.conn.execute(
            "SELECT status FROM access_requests WHERE user_id=?", (user_id,)
        )
        row = await cursor.fetchone()
        is_new = row is None or row["status"] != "pending"
        await self._db.conn.execute(
            """INSERT INTO access_requests (user_id, display_name, username, requested_at, status)
               VALUES (?, ?, ?, ?, 'pending')
               ON CONFLICT(user_id) DO UPDATE SET
                   display_name=excluded.display_name,
                   username=excluded.username,
                   requested_at=excluded.requested_at,
                   status='pending',
                   resolved_by=NULL,
                   resolved_at=NULL""",
            (user_id, display_name, username, _now()),
        )
        await self._db.conn.commit()
        return is_new

    async def list_access_requests(self, status: str = "pending") -> list[AccessRequest]:
        cursor = await self._db.conn.execute(
            """SELECT user_id, display_name, username, requested_at, status
               FROM access_requests WHERE status=? ORDER BY requested_at ASC""",
            (status,),
        )
        rows = await cursor.fetchall()
        return [
            AccessRequest(
                user_id=r["user_id"],
                display_name=r["display_name"],
                username=r["username"],
                requested_at=r["requested_at"],
                status=r["status"],
            )
            for r in rows
        ]

    async def get_access_request(self, user_id: int) -> AccessRequest | None:
        cursor = await self._db.conn.execute(
            """SELECT user_id, display_name, username, requested_at, status
               FROM access_requests WHERE user_id=?""",
            (user_id,),
        )
        row = await cursor.fetchone()
        if row is None:
            return None
        return AccessRequest(
            user_id=row["user_id"],
            display_name=row["display_name"],
            username=row["username"],
            requested_at=row["requested_at"],
            status=row["status"],
        )

    async def resolve_access_request(self, user_id: int, status: str, admin_id: int) -> None:
        await self._db.conn.execute(
            "UPDATE access_requests SET status=?, resolved_by=?, resolved_at=? WHERE user_id=?",
            (status, admin_id, _now(), user_id),
        )
        await self._db.conn.commit()

    # -- Playlists ---------------------------------------------------

    async def playlist_create(
        self,
        user_id: int,
        name: str,
        description: str | None = None,
        *,
        origin: str | None = None,
        origin_url: str | None = None,
        import_status: str = "done",
    ) -> int:
        now = _now()
        cursor = await self._db.conn.execute(
            """INSERT INTO playlists
               (user_id, name, description, origin, origin_url, import_status, created_at, updated_at)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?)""",
            (user_id, name, description, origin, origin_url, import_status, now, now),
        )
        await self._db.conn.commit()
        return cursor.lastrowid

    async def _playlist_extras(self, playlist: Playlist) -> Playlist:
        cursor = await self._db.conn.execute(
            """SELECT COUNT(*) AS c, COALESCE(SUM(duration_seconds), 0) AS d
               FROM playlist_tracks WHERE playlist_id=?""",
            (playlist.id,),
        )
        row = await cursor.fetchone()
        playlist.track_count, playlist.duration_seconds = row["c"], row["d"]
        cursor = await self._db.conn.execute(
            """SELECT cover_url FROM playlist_tracks
               WHERE playlist_id=? AND cover_url IS NOT NULL
               ORDER BY position LIMIT 12""",
            (playlist.id,),
        )
        covers: list[str] = []
        for r in await cursor.fetchall():
            if r["cover_url"] not in covers:
                covers.append(r["cover_url"])
        playlist.covers = covers[:4]
        return playlist

    async def playlist_get(self, user_id: int, playlist_id: int) -> Playlist | None:
        cursor = await self._db.conn.execute(
            f"SELECT {_PLAYLIST_COLUMNS} FROM playlists WHERE id=? AND user_id=?",
            (playlist_id, user_id),
        )
        row = await cursor.fetchone()
        return await self._playlist_extras(Playlist(**dict(row))) if row else None

    async def playlist_list(self, user_id: int, include_collaborative: bool = False) -> list[Playlist]:
        """Playlists du compte ; avec `include_collaborative`, aussi celles que
        les autres ont ouvertes à tous (playlists à plusieurs)."""
        if include_collaborative:
            cursor = await self._db.conn.execute(
                f"""SELECT {_PLAYLIST_COLUMNS} FROM playlists
                    WHERE user_id=? OR visibility='collaborative' ORDER BY updated_at DESC""",
                (user_id,),
            )
        else:
            cursor = await self._db.conn.execute(
                f"SELECT {_PLAYLIST_COLUMNS} FROM playlists WHERE user_id=? ORDER BY updated_at DESC",
                (user_id,),
            )
        return [await self._playlist_extras(Playlist(**dict(r))) for r in await cursor.fetchall()]

    async def playlist_by_id(self, playlist_id: int) -> Playlist | None:
        """Playlist quel que soit son propriétaire (droits vérifiés par l'appelant)."""
        cursor = await self._db.conn.execute(
            f"SELECT {_PLAYLIST_COLUMNS} FROM playlists WHERE id=?", (playlist_id,)
        )
        row = await cursor.fetchone()
        return await self._playlist_extras(Playlist(**dict(row))) if row else None

    async def playlists_shared_by(self, user_id: int) -> list[Playlist]:
        cursor = await self._db.conn.execute(
            f"""SELECT {_PLAYLIST_COLUMNS} FROM playlists
                WHERE user_id=? AND visibility IN ('friends', 'collaborative') ORDER BY updated_at DESC""",
            (user_id,),
        )
        return [await self._playlist_extras(Playlist(**dict(r))) for r in await cursor.fetchall()]

    async def playlist_update(self, playlist_id: int, **fields) -> None:
        """Met à jour les colonnes données (nom, description, pochette, état
        d'import...) et la date de modification."""
        allowed = {
            "name", "description", "cover_url", "import_status", "import_total",
            "import_done", "import_missing", "import_error", "visibility",
            "import_uncertain", "import_added", "synced_at", "custom_cover",
        }
        unknown = set(fields) - allowed
        if unknown:
            raise ValueError(f"Colonnes inconnues : {sorted(unknown)}")
        fields["updated_at"] = _now()
        assignments = ", ".join(f"{k}=?" for k in fields)
        await self._db.conn.execute(
            f"UPDATE playlists SET {assignments} WHERE id=?", (*fields.values(), playlist_id)
        )
        await self._db.conn.commit()

    async def playlist_delete(self, user_id: int, playlist_id: int) -> None:
        async with self._db.transaction() as conn:
            await conn.execute(
                "DELETE FROM playlist_tracks WHERE playlist_id IN (SELECT id FROM playlists WHERE id=? AND user_id=?)",
                (playlist_id, user_id),
            )
            gone = await conn.execute("DELETE FROM playlists WHERE id=? AND user_id=?", (playlist_id, user_id))
            if gone.rowcount:
                await conn.execute("UPDATE share_links SET revoked=1 WHERE kind='playlist' AND ref=?", (str(playlist_id),))

    async def playlist_tracks(self, playlist_id: int) -> list[PlaylistEntry]:
        cursor = await self._db.conn.execute(
            f"SELECT id, {_PLAYLIST_TRACK_COLUMNS} FROM playlist_tracks WHERE playlist_id=? ORDER BY position, id",
            (playlist_id,),
        )
        entries = []
        for r in await cursor.fetchall():
            d = dict(r)
            entry_id = d.pop("id")
            entries.append(PlaylistEntry(entry_id=entry_id, track=TrackInfo(**d)))
        return entries

    async def playlist_add_tracks(self, playlist_id: int, tracks: list[TrackInfo]) -> list[int]:
        """Ajoute des morceaux à la fin de la playlist, dans l'ordre donné ;
        renvoie les identifiants des entrées créées (même ordre)."""
        if not tracks:
            return []
        async with self._db.transaction() as conn:
            cursor = await conn.execute(
                "SELECT COALESCE(MAX(position), -1) AS p FROM playlist_tracks WHERE playlist_id=?",
                (playlist_id,),
            )
            position = (await cursor.fetchone())["p"] + 1
            now = _now()
            entry_ids: list[int] = []
            for i, t in enumerate(tracks):
                cursor = await conn.execute(
                    f"""INSERT INTO playlist_tracks (playlist_id, position, {_PLAYLIST_TRACK_COLUMNS}, added_at)
                        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)""",
                    (
                        playlist_id, position + i, t.source, t.source_id, t.title, t.artist, t.album,
                        t.year, t.duration_seconds, t.cover_url, t.artist_source_id, t.album_source_id, now,
                    ),
                )
                entry_ids.append(cursor.lastrowid)
            await conn.execute("UPDATE playlists SET updated_at=? WHERE id=?", (now, playlist_id))
        return entry_ids

    async def playlist_replace_entry(self, playlist_id: int, entry_id: int, track: TrackInfo) -> bool:
        """Remplace le morceau d'une entrée, à la même place (correction d'un
        titre importé). Faux si l'entrée n'existe plus."""
        cursor = await self._db.conn.execute(
            """UPDATE playlist_tracks SET source=?, source_id=?, title=?, artist=?, album=?, year=?,
               duration_seconds=?, cover_url=?, artist_source_id=?, album_source_id=?
               WHERE playlist_id=? AND id=?""",
            (
                track.source, track.source_id, track.title, track.artist, track.album, track.year,
                track.duration_seconds, track.cover_url, track.artist_source_id, track.album_source_id,
                playlist_id, entry_id,
            ),
        )
        await self._db.conn.execute("UPDATE playlists SET updated_at=? WHERE id=?", (_now(), playlist_id))
        await self._db.conn.commit()
        return cursor.rowcount > 0

    async def playlist_clear_tracks(self, playlist_id: int) -> None:
        await self._db.conn.execute("DELETE FROM playlist_tracks WHERE playlist_id=?", (playlist_id,))
        await self._db.conn.commit()

    async def playlist_remove_entry(self, playlist_id: int, entry_id: int) -> None:
        await self._db.conn.execute(
            "DELETE FROM playlist_tracks WHERE playlist_id=? AND id=?", (playlist_id, entry_id)
        )
        await self._db.conn.execute("UPDATE playlists SET updated_at=? WHERE id=?", (_now(), playlist_id))
        await self._db.conn.commit()

    async def playlist_reorder(self, playlist_id: int, entry_ids: list[int]) -> None:
        """Nouvel ordre : `entry_ids` d'abord, dans cet ordre ; les entrées
        absentes de la liste (ajoutées entre-temps) gardent leur ordre, à la
        suite."""
        current = [e.entry_id for e in await self.playlist_tracks(playlist_id)]
        known = set(current)
        ordered = [e for e in dict.fromkeys(entry_ids) if e in known]
        ordered += [e for e in current if e not in set(ordered)]
        await self._db.conn.executemany(
            "UPDATE playlist_tracks SET position=? WHERE id=? AND playlist_id=?",
            [(i, e, playlist_id) for i, e in enumerate(ordered)],
        )
        await self._db.conn.execute("UPDATE playlists SET updated_at=? WHERE id=?", (_now(), playlist_id))
        await self._db.conn.commit()

    # -- Rapport d'import (playlist_import_items) -------------------------

    @staticmethod
    def _import_item(row) -> ImportItem:
        return ImportItem(
            id=row["id"], playlist_id=row["playlist_id"], position=row["position"],
            origin_key=row["origin_key"], original=_track_from_json(row["original"]),
            status=row["status"], reason=row["reason"],
            matched=_track_from_json(row["matched"]) if row["matched"] else None,
            entry_id=row["entry_id"], fixed=bool(row["fixed"]), updated_at=row["updated_at"],
        )

    async def import_items_add(self, playlist_id: int, items: list[ImportItem]) -> None:
        now = _now()
        await self._db.conn.executemany(
            """INSERT INTO playlist_import_items
               (playlist_id, position, origin_key, original, status, reason, matched, entry_id, fixed, updated_at)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)""",
            [
                (
                    playlist_id, item.position, item.origin_key, _track_to_json(item.original), item.status,
                    item.reason, _track_to_json(item.matched) if item.matched else None, item.entry_id,
                    int(item.fixed), now,
                )
                for item in items
            ],
        )
        await self._db.conn.commit()

    async def import_items(self, playlist_id: int, status: str | None = None) -> list[ImportItem]:
        if status:
            cursor = await self._db.conn.execute(
                "SELECT * FROM playlist_import_items WHERE playlist_id=? AND status=? ORDER BY position, id",
                (playlist_id, status),
            )
        else:
            cursor = await self._db.conn.execute(
                "SELECT * FROM playlist_import_items WHERE playlist_id=? ORDER BY position, id", (playlist_id,)
            )
        return [self._import_item(r) for r in await cursor.fetchall()]

    async def import_item(self, playlist_id: int, item_id: int) -> ImportItem | None:
        cursor = await self._db.conn.execute(
            "SELECT * FROM playlist_import_items WHERE playlist_id=? AND id=?", (playlist_id, item_id)
        )
        row = await cursor.fetchone()
        return self._import_item(row) if row else None

    async def import_item_update(
        self, item_id: int, *, status: str, reason: str | None, matched: TrackInfo | None,
        entry_id: int | None, fixed: bool,
    ) -> None:
        await self._db.conn.execute(
            """UPDATE playlist_import_items SET status=?, reason=?, matched=?, entry_id=?, fixed=?, updated_at=?
               WHERE id=?""",
            (status, reason, _track_to_json(matched) if matched else None, entry_id, int(fixed), _now(), item_id),
        )
        await self._db.conn.commit()

    async def import_items_clear(self, playlist_id: int) -> None:
        await self._db.conn.execute("DELETE FROM playlist_import_items WHERE playlist_id=?", (playlist_id,))
        await self._db.conn.commit()

    async def import_counts(self, playlist_id: int) -> dict[str, int]:
        cursor = await self._db.conn.execute(
            "SELECT status, COUNT(*) AS n FROM playlist_import_items WHERE playlist_id=? GROUP BY status",
            (playlist_id,),
        )
        return {r["status"]: r["n"] for r in await cursor.fetchall()}

    async def playlists_to_sync(self, synced_before: str) -> list[Playlist]:
        """Playlists importées depuis un lien, pas resynchronisées depuis
        `synced_before` (ni en cours d'import) : la resynchronisation
        automatique."""
        cursor = await self._db.conn.execute(
            f"""SELECT {_PLAYLIST_COLUMNS} FROM playlists
                WHERE origin_url IS NOT NULL AND import_status != 'importing'
                  AND COALESCE(synced_at, created_at) < ? ORDER BY COALESCE(synced_at, created_at)""",
            (synced_before,),
        )
        return [Playlist(**dict(r)) for r in await cursor.fetchall()]

    async def playlists_fail_interrupted_imports(self) -> None:
        """Au démarrage : un import resté « en cours » a été coupé par un
        redémarrage du serveur, il ne reprendra pas."""
        await self._db.conn.execute(
            """UPDATE playlists SET import_status='failed',
               import_error='Import interrompu (redémarrage du serveur) : relance-le.'
               WHERE import_status='importing'"""
        )
        # Les playlists neuves qu'un import raté a laissées vides sont retirées.
        cursor = await self._db.conn.execute("SELECT id FROM playlists WHERE import_status='failed'")
        for row in await cursor.fetchall():
            await self.playlist_delete_if_empty(row["id"])
        await self._db.conn.commit()

    async def playlist_delete_if_empty(self, playlist_id: int) -> bool:
        """Retire une playlist dont l'import n'a jamais abouti et n'a rien donné ; `False` si elle est gardée."""
        gone = await self._db.conn.execute(
            """DELETE FROM playlists WHERE id=? AND import_status IN ('importing', 'failed') AND synced_at IS NULL
               AND NOT EXISTS (SELECT 1 FROM playlist_tracks t WHERE t.playlist_id=playlists.id)
               AND NOT EXISTS (SELECT 1 FROM playlist_import_items i WHERE i.playlist_id=playlists.id)""",
            (playlist_id,),
        )
        await self._db.conn.commit()
        return gone.rowcount > 0

    # -- Moments (réactions à un instant d'un titre) -------------------------

    async def moment_add(self, user_id: int, source: str, source_id: str, position: float, emoji: str, text: str | None) -> int:
        cursor = await self._db.conn.execute(
            """INSERT INTO track_moments (user_id, source, source_id, position, emoji, text, created_at)
               VALUES (?, ?, ?, ?, ?, ?, ?)""",
            (user_id, source, source_id, position, emoji, text, _now()),
        )
        await self._db.conn.commit()
        return cursor.lastrowid

    async def moments_for(self, source: str, source_id: str, user_ids: list[int]) -> list[dict]:
        if not user_ids:
            return []
        marks = ",".join("?" * len(user_ids))
        cursor = await self._db.conn.execute(
            f"""SELECT id, user_id, position, emoji, text, created_at FROM track_moments
                WHERE source=? AND source_id=? AND user_id IN ({marks}) ORDER BY position""",
            (source, source_id, *user_ids),
        )
        return [dict(r) for r in await cursor.fetchall()]

    async def moment_delete(self, user_id: int, moment_id: int) -> None:
        await self._db.conn.execute("DELETE FROM track_moments WHERE id=? AND user_id=?", (moment_id, user_id))
        await self._db.conn.commit()

    # -- Analyse audio (AutoMix) ----------------------------------------

    async def analysis_get(self, source: str, source_id: str) -> dict | None:
        cursor = await self._db.conn.execute(
            """SELECT loudness, start, mix_out, end_time, duration, bpm, beat_offset, downbeat,
                      key_camelot, key_name, key_confidence, tempo_confidence, version
               FROM track_analysis WHERE source=? AND source_id=?""",
            (source, source_id),
        )
        row = await cursor.fetchone()
        return dict(row) if row else None

    async def analysis_set(
        self, source: str, source_id: str, loudness: float, start: float, mix_out: float, end: float, duration: float,
        *, bpm: float | None = None, beat_offset: float | None = None, downbeat: float | None = None,
        key: str | None = None, key_name: str | None = None, key_confidence: float | None = None,
        tempo_confidence: float | None = None, version: int = 1,
    ) -> None:
        await self._db.conn.execute(
            """INSERT INTO track_analysis (source, source_id, loudness, start, mix_out, end_time, duration, analyzed_at,
                   bpm, beat_offset, downbeat, key_camelot, key_name, key_confidence, tempo_confidence, version)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
               ON CONFLICT(source, source_id) DO UPDATE SET loudness=excluded.loudness, start=excluded.start,
               mix_out=excluded.mix_out, end_time=excluded.end_time, duration=excluded.duration,
               analyzed_at=excluded.analyzed_at, bpm=excluded.bpm, beat_offset=excluded.beat_offset,
               downbeat=excluded.downbeat, key_camelot=excluded.key_camelot, key_name=excluded.key_name,
               key_confidence=excluded.key_confidence, tempo_confidence=excluded.tempo_confidence,
               version=excluded.version""",
            (source, source_id, loudness, start, mix_out, end, duration, _now(),
             bpm, beat_offset, downbeat, key, key_name, key_confidence, tempo_confidence, version),
        )
        await self._db.conn.commit()

    async def analysis_delete(self, source: str, source_id: str) -> None:
        await self._db.conn.execute("DELETE FROM track_analysis WHERE source=? AND source_id=?", (source, source_id))
        await self._db.conn.commit()

    # -- Liens de partage (routers/share.py) ----------------------------------

    async def share_create(self, link: ShareLink) -> None:
        await self._db.conn.execute(
            """INSERT INTO share_links (token, user_id, kind, source, ref, title, subtitle, cover_url,
                                        created_at, expires_at)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)""",
            (link.token, link.user_id, link.kind, link.source, link.ref, link.title, link.subtitle,
             link.cover_url, link.created_at, link.expires_at),
        )
        await self._db.conn.commit()

    async def share_get(self, token: str) -> ShareLink | None:
        """Lien de partage, même révoqué ou expiré (l'appelant décide)."""
        cursor = await self._db.conn.execute("SELECT * FROM share_links WHERE token=?", (token,))
        row = await cursor.fetchone()
        return ShareLink(**{k: row[k] for k in row.keys()}) if row else None

    async def share_list(self, user_id: int) -> list[ShareLink]:
        cursor = await self._db.conn.execute(
            "SELECT * FROM share_links WHERE user_id=? AND revoked=0 ORDER BY created_at DESC", (user_id,)
        )
        return [ShareLink(**{k: r[k] for k in r.keys()}) for r in await cursor.fetchall()]

    async def share_find_active(self, user_id: int, kind: str, source: str, ref: str) -> ShareLink | None:
        """Lien sans expiration déjà créé pour ce contenu : on le redonne
        plutôt que d'en multiplier."""
        cursor = await self._db.conn.execute(
            """SELECT * FROM share_links WHERE user_id=? AND kind=? AND source=? AND ref=?
               AND revoked=0 AND expires_at IS NULL ORDER BY created_at DESC LIMIT 1""",
            (user_id, kind, source, ref),
        )
        row = await cursor.fetchone()
        return ShareLink(**{k: row[k] for k in row.keys()}) if row else None

    async def share_revoke(self, user_id: int, token: str) -> bool:
        cursor = await self._db.conn.execute(
            "UPDATE share_links SET revoked=1 WHERE token=? AND user_id=? AND revoked=0", (token, user_id)
        )
        await self._db.conn.commit()
        return cursor.rowcount > 0

    async def share_revoke_playlist(self, playlist_id: int) -> None:
        """Tous les liens publics d'une playlist (supprimée, ou masquée par la modération)."""
        await self._db.conn.execute("UPDATE share_links SET revoked=1 WHERE kind='playlist' AND ref=?", (str(playlist_id),))
        await self._db.conn.commit()

    async def share_viewed(self, token: str) -> None:
        await self._db.conn.execute(
            "UPDATE share_links SET views=views+1, last_viewed_at=? WHERE token=?", (_now(), token)
        )
        await self._db.conn.commit()

    # -- Paroles en cache (services/lyrics.py) ---------------------------------

    async def lyrics_cache_get(self, key: str) -> tuple[dict | None, str | None, str | None] | None:
        """(paroles, source, langue) encore valables — paroles None : on sait
        qu'il n'y en a pas. None : rien en cache (ou expiré)."""
        cursor = await self._db.conn.execute(
            "SELECT payload, source, language FROM lyrics_cache WHERE cache_key=? AND expires_at > ?",
            (key, _now()),
        )
        row = await cursor.fetchone()
        if row is None:
            return None
        return (json.loads(row["payload"]) if row["payload"] else None), row["source"], row["language"]

    async def lyrics_cache_peek(self, key: str) -> tuple[dict | None, str | None, str | None, bool] | None:
        """Comme `lyrics_cache_get`, mais rend aussi une entrée expirée, avec
        `expired` à vrai : de quoi afficher les paroles déjà connues pendant
        qu'on en cherche de meilleures."""
        cursor = await self._db.conn.execute(
            "SELECT payload, source, language, expires_at FROM lyrics_cache WHERE cache_key=?", (key,)
        )
        row = await cursor.fetchone()
        if row is None:
            return None
        payload = json.loads(row["payload"]) if row["payload"] else None
        return payload, row["source"], row["language"], row["expires_at"] <= _now()

    async def lyrics_cache_set(
        self, key: str, payload: dict | None, source: str | None, language: str | None, ttl: timedelta
    ) -> None:
        now = datetime.now(timezone.utc)
        await self._db.conn.execute(
            """INSERT INTO lyrics_cache (cache_key, payload, source, language, fetched_at, expires_at)
               VALUES (?, ?, ?, ?, ?, ?)
               ON CONFLICT(cache_key) DO UPDATE SET payload=excluded.payload, source=excluded.source,
               language=excluded.language, fetched_at=excluded.fetched_at, expires_at=excluded.expires_at""",
            (key, json.dumps(payload, ensure_ascii=False) if payload else None, source, language,
             now.isoformat(), (now + ttl).isoformat()),
        )
        await self._db.conn.commit()

    async def lyrics_cache_delete(self, key: str) -> None:
        await self._db.conn.execute("DELETE FROM lyrics_cache WHERE cache_key=?", (key,))
        await self._db.conn.commit()

    # ── Musique locale (services/local_library.py) ──────────────────────

    async def local_known(self) -> dict[str, tuple[int, float]]:
        """chemin relatif -> (taille, mtime) : de quoi ne relire que ce qui a changé."""
        cursor = await self._db.conn.execute("SELECT path, size, mtime FROM local_tracks")
        return {r["path"]: (r["size"], r["mtime"]) for r in await cursor.fetchall()}

    async def local_upsert(self, rows: list[dict]) -> None:
        cols = ("id", "path", "title", "artist", "album", "year", "duration_seconds", "track_number", "disc_number",
                "codec", "lossless", "bitrate", "sample_rate", "bit_depth", "size", "mtime", "norm", "isrc")
        await self._db.conn.executemany(
            f"INSERT OR REPLACE INTO local_tracks ({', '.join(cols)}) VALUES ({', '.join('?' * len(cols))})",
            [tuple(r.get(c) for c in cols) for r in rows],
        )
        await self._db.conn.commit()

    async def local_delete_paths(self, paths: list[str]) -> None:
        await self._db.conn.executemany("DELETE FROM local_tracks WHERE path=?", [(p,) for p in paths])
        await self._db.conn.commit()

    async def local_get(self, track_id: str) -> dict | None:
        cursor = await self._db.conn.execute("SELECT * FROM local_tracks WHERE id=?", (track_id,))
        row = await cursor.fetchone()
        return dict(row) if row else None

    async def local_find(self, norm: str, isrc: str | None = None) -> dict | None:
        """Meilleure version locale d'un titre : ISRC d'abord, sinon nom normalisé ; lossless avant le reste."""
        if isrc:
            cursor = await self._db.conn.execute(
                "SELECT * FROM local_tracks WHERE isrc=? ORDER BY lossless DESC, bitrate DESC LIMIT 1", (isrc.upper(),)
            )
            row = await cursor.fetchone()
            if row:
                return dict(row)
        cursor = await self._db.conn.execute(
            "SELECT * FROM local_tracks WHERE norm=? ORDER BY lossless DESC, bitrate DESC LIMIT 1", (norm,)
        )
        row = await cursor.fetchone()
        return dict(row) if row else None

    async def local_list(self, q: str = "", offset: int = 0, limit: int = 50) -> tuple[list[dict], int]:
        like = f"%{q.strip().casefold()}%" if q.strip() else "%"
        cursor = await self._db.conn.execute("SELECT COUNT(*) AS c FROM local_tracks WHERE norm LIKE ? OR LOWER(COALESCE(album,'')) LIKE ?", (like, like))
        total = (await cursor.fetchone())["c"]
        cursor = await self._db.conn.execute(
            """SELECT * FROM local_tracks WHERE norm LIKE ? OR LOWER(COALESCE(album,'')) LIKE ?
               ORDER BY artist COLLATE NOCASE, COALESCE(album,'') COLLATE NOCASE, disc_number, track_number, title COLLATE NOCASE
               LIMIT ? OFFSET ?""",
            (like, like, limit, offset),
        )
        return [dict(r) for r in await cursor.fetchall()], total

    # -- Exclus (titres inédits stockés sur Discord) ---------------------------

    async def exclusive_add(self, row: dict) -> None:
        cols = ("id", "title", "artist", "artist_source", "artist_source_id", "year", "kind", "duration_seconds",
                "mime", "filename", "size", "chunks", "codec", "lossless", "bitrate", "sample_rate", "bit_depth",
                "cover_chunks", "cover_mime", "persona", "album", "album_kind", "track_number", "release_order")
        await self._db.conn.execute(
            f"INSERT INTO exclusives ({', '.join(cols)}) VALUES ({', '.join('?' * len(cols))})",
            tuple(row.get(c) for c in cols),
        )
        await self._db.conn.commit()

    async def exclusive_get(self, exclusive_id: str) -> dict | None:
        cursor = await self._db.conn.execute("SELECT * FROM exclusives WHERE id=?", (exclusive_id,))
        row = await cursor.fetchone()
        return dict(row) if row else None

    async def exclusive_list(self, artist_source: str | None = None, artist_source_id: str | None = None,
                             artist_name: str | None = None) -> list[dict]:
        """Tous les exclus, ou ceux d'un artiste (par fiche, sinon par nom exact sans casse)."""
        if artist_source_id:
            cursor = await self._db.conn.execute(
                """SELECT * FROM exclusives WHERE (artist_source=? AND artist_source_id=?)
                   OR (artist_source_id IS NULL AND artist=? COLLATE NOCASE)
                   ORDER BY COALESCE(year,'') DESC, created_at DESC""",
                (artist_source, artist_source_id, artist_name or ""),
            )
        else:
            cursor = await self._db.conn.execute("SELECT * FROM exclusives ORDER BY created_at DESC")
        return [dict(r) for r in await cursor.fetchall()]

    async def private_artists(self) -> list[dict]:
        cursor = await self._db.conn.execute("SELECT source, source_id, rev FROM artist_privacy WHERE private=1")
        return [dict(r) for r in await cursor.fetchall()]

    async def private_tracks(self) -> list[dict]:
        """Les exclus des artistes privés, y compris ceux saisis sans fiche mais au même nom."""
        cursor = await self._db.conn.execute(
            """SELECT e.id, e.artist, e.chunks, p.source, p.source_id, p.rev FROM exclusives e JOIN artist_privacy p ON p.private=1 AND (
                 (e.artist_source=p.source AND e.artist_source_id=p.source_id)
                 OR (e.artist_source_id IS NULL AND (e.artist=p.source_id COLLATE NOCASE OR EXISTS (
                     SELECT 1 FROM exclusives x WHERE x.artist_source=p.source AND x.artist_source_id=p.source_id AND x.artist=e.artist COLLATE NOCASE))))"""
        )
        return [dict(r) for r in await cursor.fetchall()]

    async def artist_access(self, uid: str | None = None) -> list[dict]:
        where, args = ("", ()) if uid is None else (" WHERE uid=?", (uid,))
        cursor = await self._db.conn.execute(f"SELECT source, source_id, uid, name FROM artist_access{where} ORDER BY name", args)
        return [dict(r) for r in await cursor.fetchall()]

    async def artist_privacy_set(self, source: str, source_id: str, private: bool, accounts: list[tuple[str, str]]) -> None:
        db = self._db.conn
        await db.execute(
            """INSERT INTO artist_privacy (source, source_id, private) VALUES (?, ?, ?)
               ON CONFLICT (source, source_id) DO UPDATE SET private=excluded.private, rev=rev+1""", (source, source_id, int(private)))
        await db.execute("DELETE FROM artist_access WHERE source=? AND source_id=?", (source, source_id))
        await db.executemany("INSERT OR IGNORE INTO artist_access (source, source_id, uid, name) VALUES (?, ?, ?, ?)",
                             [(source, source_id, uid, name) for uid, name in accounts])
        await db.commit()

    async def persona_list(self, source: str, source_id: str) -> list[str]:
        cursor = await self._db.conn.execute(
            "SELECT name FROM artist_personas WHERE source=? AND source_id=? ORDER BY position, name", (source, source_id)
        )
        return [r["name"] for r in await cursor.fetchall()]

    async def archive_artists(self) -> tuple[set[tuple[str, str]], set[str]]:
        """Les artistes à identités (archives) et tous leurs noms : leur fiche ne vient que des fichiers ajoutés,
        jamais d'une source externe (Deezer…)."""
        cursor = await self._db.conn.execute("SELECT source, source_id, name FROM artist_personas")
        rows = await cursor.fetchall()
        return {(r["source"], r["source_id"]) for r in rows}, {r["name"] for r in rows}

    async def persona_set(self, source: str, source_id: str, names: list[str]) -> None:
        """Remplace les identités d'un artiste (l'ordre donné est celui de la page)."""
        async with self._db.transaction() as conn:
            await conn.execute("DELETE FROM artist_personas WHERE source=? AND source_id=?", (source, source_id))
            await conn.executemany(
                "INSERT INTO artist_personas (source, source_id, name, position) VALUES (?, ?, ?, ?)",
                [(source, source_id, name, i) for i, name in enumerate(names)],
            )

    async def exclusive_update(self, exclusive_id: str, fields: dict) -> None:
        allowed = ("title", "artist", "artist_source", "artist_source_id", "year", "kind", "cover_chunks", "cover_mime",
                   "persona", "album", "album_kind", "track_number", "release_order")
        items = [(k, v) for k, v in fields.items() if k in allowed]
        if not items:
            return
        await self._db.conn.execute(
            f"UPDATE exclusives SET {', '.join(f'{k}=?' for k, _ in items)} WHERE id=?",
            (*[v for _, v in items], exclusive_id),
        )
        await self._db.conn.commit()

    async def exclusive_delete(self, exclusive_id: str) -> None:
        async with self._db.transaction() as conn:
            await conn.execute("DELETE FROM exclusive_versions WHERE exclusive_id=?", (exclusive_id,))
            await conn.execute("DELETE FROM exclusives WHERE id=?", (exclusive_id,))
            # Plus de fichier à lire : il sort aussi des playlists, comme un envoi supprimé.
            await conn.execute("DELETE FROM playlist_tracks WHERE source='exclusive' AND source_id=?", (exclusive_id,))
            await conn.execute("DELETE FROM library WHERE kind='track' AND source='exclusive' AND source_id=?", (exclusive_id,))

    async def exclusive_versions(self, exclusive_id: str | None = None) -> dict[str, list[dict]]:
        """Versions supplémentaires, rangées par exclu (toutes, ou celles d'un seul)."""
        if exclusive_id:
            cursor = await self._db.conn.execute(
                "SELECT * FROM exclusive_versions WHERE exclusive_id=? ORDER BY created_at", (exclusive_id,))
        else:
            cursor = await self._db.conn.execute("SELECT * FROM exclusive_versions ORDER BY created_at")
        grouped: dict[str, list[dict]] = {}
        for r in await cursor.fetchall():
            grouped.setdefault(r["exclusive_id"], []).append(dict(r))
        return grouped

    async def exclusive_version_add(self, row: dict) -> None:
        cols = ("id", "exclusive_id", "codec", "lossless", "bitrate", "sample_rate", "bit_depth", "mime", "filename",
                "size", "chunks")
        await self._db.conn.execute(
            f"INSERT INTO exclusive_versions ({', '.join(cols)}) VALUES ({', '.join('?' * len(cols))})",
            tuple(row.get(c) for c in cols),
        )
        await self._db.conn.commit()

    async def exclusive_version_delete(self, exclusive_id: str, version_id: str) -> None:
        await self._db.conn.execute(
            "DELETE FROM exclusive_versions WHERE id=? AND exclusive_id=?", (version_id, exclusive_id))
        await self._db.conn.commit()
