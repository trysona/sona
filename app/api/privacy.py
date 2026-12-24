"""Artistes privés : un seul passage obligé, devant toutes les routes.

Un artiste privé (table `artist_privacy`) et ses exclus n'existent que pour le propriétaire et les comptes qu'il a
choisis. Plutôt que de filtrer chaque liste une à une (et d'en oublier une), ce middleware :

* refuse toute adresse, tout paramètre et tout corps JSON qui désigne un de ses titres ou l'artiste (404, comme s'il
  n'existait pas) : lecture, fiche, versions, karaoké, analyse, partage… ;
* retire ses titres de TOUTES les réponses JSON : listes, recherche, écoutes, stats, amis, playlists, partages. Dans
  une écoute à plusieurs, où la place compte, il laisse un « Titre privé » vide ;
* ne sert ses pochettes qu'avec une signature (une balise <img> n'envoie pas de jeton), ajoutée aux adresses des
  réponses destinées aux comptes autorisés.

Même règle, même format côté Rust : rust/src/privacy.rs. Changer l'un, c'est changer l'autre.
"""

from __future__ import annotations

import hashlib
import json
import re
from dataclasses import dataclass, field
from urllib.parse import parse_qsl, unquote

from fastapi import HTTPException

SOURCE = "exclusive"
COVER = "/exclusives/cover/"
# Réponses où l'on suit une file à plusieurs : un titre retiré décalerait tout, il est remplacé.
LIVE = ("/party", "/stations", "/soirees", "/connect", "/tv")
PERSON = ("user_id", "account_id", "username", "display_name", "friend", "is_me", "avatar_url")
MAX_BODY = 4 * 1024 * 1024


@dataclass
class Hidden:
    """Ce qui est privé (`mine=False` : tout ce que cet appelant ne doit pas voir)."""

    artists: set[tuple[str, str]] = field(default_factory=set)
    tracks: dict[str, dict] = field(default_factory=dict)

    @property
    def names(self) -> set[str]:
        """Noms à taire : seulement ceux d'artistes qui n'existent que dans les exclus. (Taire le nom d'un artiste de
        Deezer cacherait aussi toute sa discographie publique.)"""
        found = {i.casefold() for s, i in self.artists if s == SOURCE}
        return found | {t["artist"].casefold() for t in self.tracks.values() if t["source"] == SOURCE}

    def only(self, keep) -> Hidden:
        return Hidden({a for a in self.artists if keep(a)}, {i: t for i, t in self.tracks.items() if keep((t["source"], t["source_id"]))})


async def load(repo) -> Hidden:
    artists = await repo.private_artists()
    if not artists:
        return Hidden()
    return Hidden({(a["source"], a["source_id"]) for a in artists}, {t["id"]: t for t in await repo.private_tracks()})


async def is_private_play(repo, source: str | None, source_id: str | None, artist: str) -> bool:
    """Une écoute à ne pas envoyer ailleurs (Last.fm est public)."""
    hidden = await load(repo)
    return (source == SOURCE and source_id in hidden.tracks) or (source in (None, "", SOURCE) and artist.strip().casefold() in hidden.names)


def cover_key(track: dict) -> str:
    # `chunks` (où est rangé le fichier) ne sort jamais du serveur : c'est le secret de la signature.
    return hashlib.sha256(f"cover:{track['id']}:{track['rev']}:{track['chunks']}".encode()).hexdigest()[:20]


def _mentions(text: str, hidden: Hidden) -> bool:
    return any(i in text for i in hidden.tracks)


def targets(path: str, query: str, hidden: Hidden) -> set[tuple[str, str]]:
    """Les artistes privés que cette adresse désigne."""
    found = set()
    parts = [unquote(p) for p in path.split("/")]
    params = parse_qsl(query, keep_blank_values=True)
    for text in [*parts, *(v for _, v in params)]:
        found |= {(t["source"], t["source_id"]) for i, t in hidden.tracks.items() if i in text}
    found |= {a for a in hidden.artists if a in zip(parts, parts[1:])}
    given = dict(params)
    for key in ("artist", "artist_name"):
        name = given.get(key, "").strip().casefold()
        if name and given.get("source") in (None, "", SOURCE):
            found |= {a for a in hidden.artists if name in hidden.only(lambda x, a=a: x == a).names}
    return found


def _private(o: dict, h: Hidden) -> bool:
    source = o.get("source")
    exclusive = source == SOURCE
    if exclusive and (o.get("source_id") in h.tracks or o.get("id") in h.tracks):
        return True
    if source and (source, o.get("source_id")) in h.artists and exclusive:
        return True
    if (o.get("artist_source") or (SOURCE if exclusive else None), o.get("artist_source_id")) in {a for a in h.artists if a[0] == SOURCE}:
        return True
    if o.get("title") is not None and any(isinstance(v, str) and _mentions(v, h) for v in o.values()):
        return True
    if source in (None, "", SOURCE):
        names = h.names
        said = lambda k: o[k].strip().casefold() if isinstance(o.get(k), str) else ""  # noqa: E731
        if said("artist") in names or said("artist_name") in names:
            return True
        subtitle = re.split(r" [•·] ", said("subtitle"))[0]
        if subtitle in names:
            return True
        if said("name") in names and not any(k in o for k in PERSON):
            return True
    return False


def _carries(v, h: Hidden) -> bool:
    """Une enveloppe autour d'un titre privé (entrée de playlist, « en train d'écouter ») — jamais la personne qui l'écoute."""
    return isinstance(v, dict) and isinstance(v.get("track"), dict) and _private(v["track"], h) and not any(k in v for k in PERSON)


_KEEP = ("entry_id", "item_id", "duration_seconds", "position", "position_seconds", "votes", "voted", "exclusive")


def _placeholder(o: dict) -> dict:
    """Même forme, plus rien dedans : la file garde ses places."""
    blank = {k: (v if k in _KEEP else [] if isinstance(v, list) else None) for k, v in o.items()}
    return {**blank, "source": SOURCE, "source_id": "prive", "title": "Titre privé", "artist": "Sona"}


def scrub(value, h: Hidden, live: bool = False):
    if isinstance(value, dict):
        out = {}
        for k, v in value.items():
            if isinstance(v, dict) and _private(v, h):
                out[k] = _placeholder(v) if live else None
            elif not live and _carries(v, h):
                out[k] = None
            elif isinstance(v, str) and _mentions(v, h):
                out[k] = None
            else:
                out[k] = scrub(v, h, live)
        return out
    if isinstance(value, list):
        out = []
        for v in value:
            if isinstance(v, dict):
                if _private(v, h):
                    if live:
                        out.append(_placeholder(v))
                    continue
                if not live and _carries(v, h):
                    continue
            elif isinstance(v, str) and (_mentions(v, h) or any(n in v.casefold() for n in h.names)):
                continue
            out.append(scrub(v, h, live))
        return out
    return value


def sign_covers(value, visible: Hidden):
    """Ajoute la signature aux pochettes privées d'une réponse destinée à un compte autorisé."""
    if isinstance(value, dict):
        return {k: sign_covers(v, visible) for k, v in value.items()}
    if isinstance(value, list):
        return [sign_covers(v, visible) for v in value]
    if isinstance(value, str) and COVER in value:
        track = visible.tracks.get(value.split(COVER, 1)[1].split("?")[0])
        if track:
            base = re.sub(r"[?&]k=[0-9a-f]*", "", value)
            return f"{base}{'&' if '?' in base else '?'}k={cover_key(track)}"
    return value


class PrivacyMiddleware:
    """ASGI, au plus près des routes (avant la compression)."""

    def __init__(self, app) -> None:
        self.app = app

    async def __call__(self, scope, receive, send) -> None:
        path = scope.get("path", "")
        deps = getattr(scope["app"].state, "deps", None) if scope["type"] == "http" else None
        # `/internal/` : serveur à serveur, protégé par un secret (export et suppression des données de la personne).
        if deps is None or path.startswith(("/internal/", "/web")) or path == "/health":
            return await self.app(scope, receive, send)
        every = await load(deps.repo)
        if not every.artists:
            return await self.app(scope, receive, send)

        who: list = []

        async def hidden() -> Hidden:
            """Ce que cet appelant ne doit pas voir. Identifié seulement si la question se pose."""
            if not who:
                who.append(await _allowed(deps, scope, every))
            return every.only(lambda a: a not in who[0])

        query = scope.get("query_string", b"").decode("latin-1")
        if path.startswith(COVER):
            track = every.tracks.get(path[len(COVER):])
            if track is not None:
                if dict(parse_qsl(query)).get("k") != cover_key(track):
                    return await _refuse(send, 404)
                return await self.app(scope, receive, _short_cache(send))
            return await self.app(scope, receive, send)
        wanted = targets(path, query, every)
        if wanted:
            try:
                left = await hidden()
            except HTTPException as exc:
                return await _refuse(send, exc.status_code, exc.detail)
            if wanted & left.artists:
                return await _refuse(send, 404)

        headers = {k.lower(): v for k, v in scope["headers"]}
        if scope["method"] in ("POST", "PUT", "PATCH") and b"json" in headers.get(b"content-type", b"json"):
            size = int(headers.get(b"content-length", b"0") or 0)
            if size <= MAX_BODY and b"content-type" in headers:
                body, receive = await _read(receive)
                text = _decoded(body)
                asked = {(t["source"], t["source_id"]) for i, t in every.tracks.items() if i in text}
                if asked and asked & (await self._hidden_or_all(hidden, every)).artists:
                    return await _refuse(send, 404)

        await self.app(scope, receive, _Filter(send, every, lambda: self._hidden_or_all(hidden, every), path.startswith(LIVE)))

    @staticmethod
    async def _hidden_or_all(hidden, every: Hidden) -> Hidden:
        try:
            return await hidden()
        except HTTPException:
            return every  # personne d'identifié (page publique, jeton expiré) : rien de privé


def _decoded(body: bytes) -> str:
    """Le corps en clair : un identifiant écrit « \\u0061bc » reste le même identifiant."""
    try:
        return json.dumps(json.loads(body), ensure_ascii=False)
    except ValueError:
        return body.decode("utf-8", "replace")


async def _allowed(deps, scope, every: Hidden) -> set[tuple[str, str]]:
    from starlette.requests import Request

    from app.api.auth import bearer_token, identify, is_owner

    request = Request(scope)
    header = request.headers.get("authorization", "")
    scheme, _, token = header.partition(" ")
    me = await identify(deps, token.strip() if scheme.lower() == "bearer" and token.strip() else bearer_token(request, None))
    if is_owner(me):
        return set(every.artists)
    uid = me.account.supabase_uid if me.account else None
    return {(a["source"], a["source_id"]) for a in await deps.repo.artist_access(uid.lower())} if uid else set()


async def _read(receive):
    chunks, more = [], True
    while more:
        message = await receive()
        if message["type"] != "http.request":
            break
        chunks.append(message.get("body", b""))
        more = message.get("more_body", False)
    body = b"".join(chunks)
    sent = False

    async def replay():
        nonlocal sent
        if sent:
            return await receive()
        sent = True
        return {"type": "http.request", "body": body, "more_body": False}

    return body, replay


async def _refuse(send, status: int, detail: object = "Introuvable.") -> None:
    body = json.dumps({"detail": detail}, ensure_ascii=False).encode()
    await send({"type": "http.response.start", "status": status, "headers": [
        (b"content-type", b"application/json"), (b"content-length", str(len(body)).encode()), (b"cache-control", b"no-store")]})
    await send({"type": "http.response.body", "body": body})


def _short_cache(send):
    async def wrapped(message):
        if message["type"] == "http.response.start":
            message = {**message, "headers": [(k, v) for k, v in message["headers"] if k.lower() != b"cache-control"] + [(b"cache-control", b"private, max-age=3600")]}
        await send(message)
    return wrapped


class _Filter:
    """Retient une réponse JSON le temps d'en retirer ce qui est privé ; le reste (audio, images) passe tel quel."""

    def __init__(self, send, every: Hidden, hidden, live: bool) -> None:
        self.send, self.every, self.hidden, self.live = send, every, hidden, live
        self.start: dict | None = None
        self.body: list[bytes] = []

    async def __call__(self, message) -> None:
        if message["type"] == "http.response.start":
            kind = next((v for k, v in message["headers"] if k.lower() == b"content-type"), b"")
            if b"json" in kind:
                self.start = message
                return
        if self.start is None or message["type"] != "http.response.body":
            return await self.send(message)
        self.body.append(message.get("body", b""))
        if message.get("more_body"):
            return
        body = b"".join(self.body)
        start = self.start
        status, body = await self._clean(start["status"], body)
        headers = [(k, v) for k, v in start["headers"] if k.lower() != b"content-length"]
        await self.send({**start, "status": status, "headers": [*headers, (b"content-length", str(len(body)).encode())]})
        await self.send({"type": "http.response.body", "body": body})

    async def _clean(self, status: int, body: bytes) -> tuple[int, bytes]:
        text = body.decode("utf-8", "replace").casefold()
        if not (any(i.casefold() in text for i in self.every.tracks) or any(n in text for n in self.every.names)):
            return status, body
        value = json.loads(body)
        hidden = await self.hidden()
        if isinstance(value, dict) and hidden.artists and _private(value, hidden):
            return 404, json.dumps({"detail": "Introuvable."}).encode()
        if hidden.artists:
            value = scrub(value, hidden, self.live)
        value = sign_covers(value, self.every.only(lambda a: a not in hidden.artists))
        return status, json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode()
