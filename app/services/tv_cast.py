"""« Écouter sur la TV / PS5 » : l'appli YouTube de la PS5 (et des TV
connectées) se pilote à distance, comme quand on « caste » depuis YouTube.

On s'associe une fois avec le code affiché par l'appli (Paramètres →
« Associer un appareil » / « Link with TV code »), puis le serveur envoie
à l'écran la vidéo YouTube de chaque titre — celle que Sona a trouvée pour
le lire (`stream_sources`), sinon la meilleure trouvée par le résolveur.

Protocole « Lounge » de YouTube (le même que les applis mobiles) : un
jeton par écran, une session ouverte à la demande, et des commandes
(`setPlaylist`, `addVideo`, `play`, `pause`, `next`…). Écrit ici avec
httpx plutôt qu'avec pyytlounge, qui imposerait une version d'aiohttp
incompatible avec le bot Telegram.

La file de l'écran est tenue ici : dix titres d'avance, complétés au fil de
la lecture même quand le téléphone dort. Même comportement que
`rust/src/tv_cast.rs`.
"""

from __future__ import annotations

import asyncio
import json
import logging
import re
import time
import uuid
from collections import deque
from dataclasses import dataclass, field

import httpx

from app.providers.base import TrackInfo
from app.services.resolver import ResolutionError, iter_audio_sources

logger = logging.getLogger(__name__)

API = "https://www.youtube.com/api/lounge"
DEVICE_NAME = "Sona"
# Titres gardés d'avance dans la file de l'écran, après celui qui joue.
QUEUE_AHEAD = 10
# Écran injoignable : un essai de reconnexion par intervalle au plus, même
# si l'app demande l'état chaque seconde.
RECONNECT_EVERY = 10.0
# Plus personne ne demande l'état et rien ne joue : l'écoute s'arrête (et de
# toute façon après une demi-journée).
IDLE_AFTER = 15 * 60
FORGOTTEN_AFTER = 12 * 3600
NOT_RESPONDING = "L'écran ne répond pas : ouvre l'appli YouTube sur la TV / PS5."
YOUTUBE_DOWN = "YouTube ne répond pas pour le moment : réessaie dans un instant."
_YOUTUBE_ID = re.compile(r"^[A-Za-z0-9_-]{11}$")
_SID = re.compile(r'\["c","([^"]+)"')
_GSESSION = re.compile(r'\["S","([^"]+)"')
# « stop » a sa propre fonction.
ACTIONS = {"play": "play", "pause": "pause", "next": "next", "previous": "previous", "skip_ad": "skipAd"}
# États annoncés par l'appli YouTube de l'écran (onStateChange).
_STATES = {-1: "idle", 0: "ended", 1: "playing", 2: "paused", 3: "buffering", 5: "idle"}
_AD, _AD_SKIPPED = 1081, 1082


class CastError(Exception):
    pass


def _http(timeout: float = 15) -> httpx.AsyncClient:
    return httpx.AsyncClient(timeout=timeout)


async def _post(path: str, **kwargs) -> httpx.Response:
    try:
        async with _http() as client:
            return await client.post(f"{API}{path}", **kwargs)
    except httpx.HTTPError as exc:
        logger.info("Écran injoignable : %s", type(exc).__name__)
        raise CastError(YOUTUBE_DOWN) from exc


@dataclass
class Screen:
    screen_id: str
    name: str
    lounge_token: str


async def pair(code: str) -> Screen:
    """Associe l'écran qui affiche `code` (chiffres, espaces ignorés)."""
    digits = re.sub(r"\D", "", code)
    if len(digits) < 8:
        raise CastError("Code incomplet : recopie tout le code affiché sur la TV.")
    resp = await _post("/pairing/get_screen", data={"pairing_code": digits})
    if resp.status_code == 429 or resp.status_code >= 500:
        raise CastError(YOUTUBE_DOWN)
    if resp.status_code != 200:
        raise CastError("Code refusé par YouTube : vérifie-le, ou affiches-en un nouveau sur la TV.")
    screen = resp.json().get("screen") or {}
    if not screen.get("screenId") or not screen.get("loungeToken"):
        raise CastError("Code refusé par YouTube.")
    return Screen(screen["screenId"], screen.get("name") or "TV", screen["loungeToken"])


async def refresh_token(screen_id: str) -> str:
    resp = await _post("/pairing/get_lounge_token_batch", data={"screen_ids": screen_id})
    if resp.status_code == 429 or resp.status_code >= 500:
        raise CastError(YOUTUBE_DOWN)
    try:
        return resp.json()["screens"][0]["loungeToken"]
    except (ValueError, KeyError, IndexError) as exc:
        raise CastError("L'écran n'est plus associé : refais l'association avec un nouveau code.") from exc


def _number(value) -> float | None:
    try:
        return float(value)
    except (TypeError, ValueError):
        return None


@dataclass
class Sent:
    """Un titre envoyé à l'écran, et la vidéo qui le joue."""

    video: str
    source: str
    source_id: str


@dataclass
class Session:
    screen_id: str
    token: str
    user_id: int = 0
    sid: str | None = None
    gsession: str | None = None
    last_event: str = "0"
    offset: int = 0
    # Une seule commande à la fois ; une seule modification de la file à la fois.
    lock: asyncio.Lock = field(default_factory=asyncio.Lock)
    editing: asyncio.Lock = field(default_factory=asyncio.Lock)
    # Morceau du flux en cours de lecture (il tient souvent sur plusieurs lignes).
    chunk: str = ""
    # L'appli YouTube est-elle ouverte ? (loungeStatus ; None : pas encore dit.)
    present: bool | None = None
    # Publicité en cours (None : non), et si elle peut être passée.
    ad: bool | None = None
    # Ce que l'écran annonce (position, durée, état, vidéo, volume).
    video_id: str | None = None
    position: float = 0.0
    duration: float = 0.0
    state: int = -1
    volume: int | None = None
    updated: float = 0.0
    # Titres envoyés (dans l'ordre de l'écran), celui qui joue, et la suite.
    sent: list[Sent] = field(default_factory=list)
    at: int = 0
    upcoming: deque[TrackInfo] = field(default_factory=deque)
    skipped: set[tuple[str, str]] = field(default_factory=set)
    # Dernière demande de lecture / lecture en cours / dernière modification
    # de la file : ce qui date d'avant s'abandonne.
    asked_play: int = 0
    play: int = 0
    edit: int = 0
    filler: asyncio.Task | None = None
    filling: int = 0
    fill_after: float = 0.0
    generation: int = 0
    listener: asyncio.Task | None = None
    listening: int = 0
    asked: float = field(default_factory=time.monotonic)
    tried: float | None = None

    # ── Ce que dit l'écran ────────────────────────────────────────────────

    def _position_now(self) -> float:
        """Rien n'avance en pause ni pendant une publicité."""
        if self.state != 1 or self.ad is not None or not self.updated:
            return self.position
        position = self.position + time.monotonic() - self.updated
        return min(position, self.duration) if self.duration else position

    def _settle(self) -> None:
        self.position = self._position_now()
        self.updated = time.monotonic()

    def _forget_playback(self) -> None:
        self.video_id, self.state, self.ad, self.position, self.duration = None, -1, None, 0.0, 0.0

    def _now_showing(self, video: str) -> None:
        if video == self.video_id:
            return
        self.video_id, self.position, self.duration = video, 0.0, 0.0
        # La suite d'abord : une même vidéo peut revenir deux fois dans la file.
        for i in [*range(self.at, len(self.sent)), *range(min(self.at, len(self.sent)))]:
            if self.sent[i].video == video:
                self.at = i
                return

    def apply_event(self, name: str, data: dict) -> None:
        if name in ("nowPlaying", "onStateChange"):
            self._settle()
            if name == "nowPlaying" and not data:
                self._forget_playback()
                return
            state = _number(data.get("state"))
            if state == _AD:  # sa position n'est pas celle du titre
                self.ad = self.ad or False
                return
            if data.get("videoId"):
                self._now_showing(data["videoId"])
            if state == _AD_SKIPPED:
                self.ad = None
                return
            if state is not None:
                self.ad, self.state = None, int(state)
            for key, attr in (("currentTime", "position"), ("duration", "duration")):
                value = _number(data.get(key))
                if value is not None:
                    setattr(self, attr, value)
        elif name in ("adPlaying", "onAdStateChange"):
            self._settle()
            playing = _number(data.get("adState")) in (1, 2, 3, _AD)
            self.ad = data.get("isSkipEnabled") in (True, "true") if playing else None
        elif name == "onVolumeChanged":
            volume = _number(data.get("volume"))
            if volume is not None:
                self.volume = int(volume)
        elif name == "loungeStatus":
            devices = data.get("devices")
            try:
                devices = json.loads(devices) if isinstance(devices, str) else devices
            except ValueError:
                return
            if isinstance(devices, list):
                self.present = any(isinstance(d, dict) and d.get("type") == "LOUNGE_SCREEN" for d in devices)
        elif name == "loungeScreenDisconnected":
            # L'appli YouTube s'est fermée : la session ne mène plus nulle
            # part, la prochaine commande en rouvrira une.
            self._settle()
            self.state, self.ad, self.present = -1, None, False
            self.drop()

    def current(self) -> Sent | None:
        """Le titre Sona qui joue (None : l'écran lit autre chose, ou rien)."""
        if self.at < len(self.sent) and self.video_id and self.sent[self.at].video == self.video_id:
            return self.sent[self.at]
        return None

    def ahead(self) -> int:
        return max(0, len(self.sent) - self.at - 1)

    def snapshot(self) -> dict:
        current = self.current()
        return {
            "connected": self.connected,
            "state": "buffering" if self.ad is not None else _STATES.get(self.state, "idle"),
            "position": round(self._position_now(), 1),
            "duration": self.duration,
            "video_id": self.video_id,
            "track": {"source": current.source, "source_id": current.source_id} if current else None,
            "volume": self.volume,
            "screen": self.present,
            "ad": self.ad is not None,
            "ad_skippable": self.ad is True,
            "next": bool(current and self.ahead()),
        }

    def feed(self, text: str) -> None:
        """Des lignes complètes du flux. Chaque envoi est annoncé par sa
        longueur, puis `[[index, ["nom", {...}]], ...]`, le plus souvent sur
        plusieurs lignes : on les rassemble jusqu'à un tableau entier."""
        for line in text.splitlines():
            line = line.strip()
            if not line:
                continue
            if line.isdigit():
                self.chunk = ""
                continue
            if line.startswith("[["):
                self.chunk = ""
            elif not self.chunk:
                continue
            self.chunk += line
            if not line.endswith("]"):
                continue
            try:
                events = json.loads(self.chunk)
            except ValueError:
                continue
            self.chunk = ""
            for event in events:
                try:
                    index, (name, *rest) = event
                except (TypeError, ValueError):
                    continue
                self.last_event = str(index)
                self.apply_event(name, rest[0] if rest and isinstance(rest[0], dict) else {})

    # ── Session ───────────────────────────────────────────────────────────

    def abandoned(self) -> bool:
        since = time.monotonic() - self.asked
        playing = self.ad is not None or self.state in (1, 3)
        return since > FORGOTTEN_AFTER or (since > IDLE_AFTER and not playing)

    async def listen(self) -> None:
        """Écoute l'écran tant que la session vit (longue requête rouverte à
        chaque fin) : c'est ce qui donne le temps de lecture et l'état. Une
        session rouverte a sa propre écoute : celle-ci s'efface."""
        mine = self.generation
        while self.connected and self.generation == mine:
            if self.abandoned():
                self.drop()
                return
            self.chunk = ""
            params = {**self._params(), "RID": "rpc", "CI": 0, "TYPE": "xmlhttp"}
            try:
                async with _http(90) as client:
                    async with client.stream("GET", f"{API}/bc/bind", params=params) as resp:
                        if resp.status_code == 429 or resp.status_code >= 500:
                            await asyncio.sleep(5)
                            continue
                        if resp.status_code != 200:
                            if self.generation == mine:
                                self._settle()
                                self.drop()
                            return
                        # On ne lit que les lignes complètes.
                        async for line in resp.aiter_lines():
                            if self.generation != mine:
                                return
                            self.feed(line)
                await asyncio.sleep(0.5)
            except httpx.TimeoutException:
                continue
            except httpx.HTTPError:
                await asyncio.sleep(2)
            except Exception:
                logger.exception("Écoute de l'écran interrompue")
                return

    def listened(self) -> bool:
        return self.listener is not None and not self.listener.done() and self.listening == self.generation

    def ensure_listener(self) -> None:
        if self.connected and not self.listened():
            self.listening = self.generation
            self.listener = _spawn(self.listen())

    @property
    def connected(self) -> bool:
        return bool(self.sid and self.gsession)

    def drop(self) -> None:
        self.sid = self.gsession = None
        self.chunk = ""

    def _params(self) -> dict:
        return {
            "name": DEVICE_NAME, "loungeIdToken": self.token, "SID": self.sid, "AID": self.last_event,
            "gsessionid": self.gsession, "device": "REMOTE_CONTROL", "app": "youtube-desktop", "VER": 8, "v": 2,
        }

    async def connect(self) -> None:
        body = {
            "app": "web", "mdx-version": "3", "name": DEVICE_NAME,
            # Stable, et différent pour chaque compte : deux télécommandes du
            # même nom se délogeraient l'une l'autre.
            "id": str(uuid.uuid5(uuid.NAMESPACE_URL, f"sona:{self.user_id}:{self.screen_id}")),
            "device": "REMOTE_CONTROL", "capabilities": "que,dsdtr,atp", "magnaKey": "cloudPairedDevice",
            "ui": "false", "theme": "cl", "loungeIdToken": self.token,
        }
        resp = await _post("/bc/bind", params={"RID": 1, "VER": 8, "CVER": 1, "auth_failure_option": "send_error"}, data=body)
        if resp.status_code == 401:
            raise CastError("expired")
        if resp.status_code != 200:
            raise CastError(f"Connexion à l'écran impossible ({resp.status_code}).")
        sid, gsession = _SID.search(resp.text), _GSESSION.search(resp.text)
        if not sid or not gsession:
            raise CastError(NOT_RESPONDING)
        self._settle()
        self.drop()
        self.generation += 1
        self.offset, self.state, self.ad, self.present, self.last_event = 0, -1, None, None, "0"
        # La réponse dit déjà si l'écran est là, et ce qu'il joue.
        self.feed(resp.text)
        self.sid, self.gsession = sid.group(1), gsession.group(1)

    async def check_present(self) -> None:
        """L'écran a-t-il YouTube ouvert ? Sans ça, YouTube accepte les
        commandes et elles se perdent en silence. Dans le doute, on tente."""
        if self.present is not False:
            return
        try:
            resp = await _post("/pairing/get_screen_availability", data={"lounge_token": self.token})
            status = resp.json()["screens"][0]["status"]
        except (CastError, ValueError, KeyError, IndexError, TypeError):
            status = None
        if status is not None and status != "online":
            raise CastError(NOT_RESPONDING)
        self.present = None

    async def command(self, name: str, parameters: dict | None = None) -> None:
        self.offset += 1
        body = {"count": 1, "ofs": self.offset, "req0__sc": name}
        for key, value in (parameters or {}).items():
            body[f"req0_{key}"] = value
        # Le RID 1 a servi à ouvrir la session : le réutiliser ferait passer
        # la première commande pour une répétition.
        resp = await _post("/bc/bind", params={**self._params(), "RID": self.offset + 1}, data=body)
        if resp.status_code in (400, 401, 404, 410):
            self.drop()
            raise CastError("expired" if resp.status_code == 401 else "lost")
        if resp.status_code != 200:
            raise CastError(f"Commande refusée par l'écran ({resp.status_code}).")


# Une session par compte et par écran.
_sessions: dict[tuple[int, str], Session] = {}
_background: set[asyncio.Task] = set()


def _spawn(work) -> asyncio.Task:
    task = asyncio.create_task(work)
    _background.add(task)
    task.add_done_callback(_background.discard)
    return task


def reset() -> None:
    """Pour les tests."""
    _sessions.clear()


def forget(user_id: int, screen_id: str) -> None:
    """Écran oublié ou associé de nouveau : sa session ne vaut plus rien."""
    session = _sessions.pop((user_id, screen_id), None)
    if session:
        session.drop()
        session.asked_play += 1
        session.play += 1


async def _session(repo, user_id: int, screen_id: str) -> Session:
    stored = await repo.tv_screen_get(user_id, screen_id)
    if stored is None:
        raise CastError("Écran inconnu : associe-le d'abord.")
    # Une fois la session ouverte, son jeton fait foi (il peut être plus
    # récent que celui qu'on vient de lire).
    session = _sessions.setdefault((user_id, screen_id), Session(screen_id, stored["lounge_token"], user_id))
    session.asked = time.monotonic()
    return session


async def _renew(repo, session: Session) -> None:
    session.token = await refresh_token(session.screen_id)
    await repo.tv_screen_set_token(session.user_id, session.screen_id, session.token)


async def _open(repo, session: Session) -> None:
    """Session ouverte et écoutée. À appeler en tenant `session.lock`."""
    if not session.connected:
        try:
            await session.connect()
        except CastError as exc:
            if str(exc) != "expired":
                raise
            await _renew(repo, session)
            await session.connect()
    session.ensure_listener()


async def _send(repo, session: Session, name: str, parameters: dict | None = None) -> None:
    async with session.lock:
        for attempt in range(2):
            try:
                await _open(repo, session)
                if name != "getNowPlaying":
                    await session.check_present()
                await session.command(name, parameters)
                return
            except CastError as exc:
                reason = str(exc)
                if reason not in ("expired", "lost"):
                    raise
                if attempt:
                    raise CastError(NOT_RESPONDING) from exc
                if reason == "expired":
                    await _renew(repo, session)
                session.drop()


async def send(repo, user_id: int, screen_id: str, name: str, parameters: dict | None = None) -> None:
    """Envoie une commande, en (re)connectant la session au besoin : une
    session expirée ou perdue est rouverte une fois, jeton rafraîchi."""
    await _send(repo, await _session(repo, user_id, screen_id), name, parameters)


async def state(repo, user_id: int, screen_id: str, cookies_file=None) -> dict:
    """Ce que joue l'écran (position, durée, état), sans rien lui envoyer
    sauf une demande d'état à la première connexion."""
    session = await _session(repo, user_id, screen_id)
    now = time.monotonic()
    if not (session.connected and session.listened()) and (session.tried is None or now - session.tried > RECONNECT_EVERY):
        session.tried = now
        try:
            await _send(repo, session, "getNowPlaying")
        except CastError:
            pass  # écran éteint : son dernier état connu
    _ensure_fill(repo, session, cookies_file)
    return session.snapshot()


async def video_id_for(repo, track: TrackInfo, cookies_file=None) -> str | None:
    """Vidéo YouTube d'un titre : celle déjà retenue par Sona pour le lire,
    sinon la première source YouTube proposée par le résolveur."""
    known = await repo.stream_source_get(track.source, track.source_id)
    if known and _YOUTUBE_ID.match(known):
        return known
    excluded = await repo.rejected_sources(track.source, track.source_id)
    try:
        async for candidate in iter_audio_sources(track, cookies_file, excluded):
            if candidate.platform == "youtube" and _YOUTUBE_ID.match(candidate.video_id):
                return candidate.video_id
    except ResolutionError as exc:
        logger.info("Pas de vidéo pour « %s » : %s", track.title, exc)
    return None


async def play(
    repo, user_id: int, screen_id: str, tracks: list[TrackInfo], cookies_file=None, position: float = 0,
) -> str:
    """Lance `tracks[0]` tout de suite (à `position` secondes) ; la suite
    rejoint la file de l'écran en arrière-plan."""
    session = await _session(repo, user_id, screen_id)
    session.asked_play += 1
    mine = session.asked_play
    async with session.lock:
        # Écran éteint : on le dit tout de suite, sans chercher la vidéo.
        try:
            await _open(repo, session)
        except CastError as exc:
            raise CastError(NOT_RESPONDING if str(exc) == "expired" else str(exc)) from exc
        await session.check_present()
    first = await video_id_for(repo, tracks[0], cookies_file)
    if first is None:
        raise CastError("Titre introuvable sur YouTube.")
    async with session.editing:
        if session.asked_play != mine:  # un autre titre a été lancé pendant la recherche
            return first
        before = session.sent, session.at, session.upcoming
        session.play += 1
        session._forget_playback()
        session.position = position
        session.sent, session.at = [Sent(first, tracks[0].source, tracks[0].source_id)], 0
        session.upcoming = deque(tracks[1:])
        session.skipped.clear()
        try:
            await _send(repo, session, "setPlaylist", {"videoId": first, "currentTime": int(position), "currentIndex": 0})
        except CastError:
            session.sent, session.at, session.upcoming = before
            raise
        session.fill_after = 0.0
        _ensure_fill(repo, session, cookies_file)
    return first


async def queue(repo, user_id: int, screen_id: str, wanted: list[TrackInfo], cookies_file=None) -> None:
    """La suite de la file a changé (ajout, retrait, ordre) : ce que l'écran a
    déjà et qui reste bon ne bouge pas."""
    session = await _session(repo, user_id, screen_id)
    async with session.editing:
        if not session.sent:
            raise CastError("Rien n'est diffusé sur cet écran.")
        wanted = [t for t in wanted if (t.source, t.source_id) not in session.skipped]
        keep = session.at + 1
        same = 0
        for there, track in zip(session.sent[keep:], wanted):
            if (there.source, there.source_id) != (track.source, track.source_id):
                break
            same += 1
        extra = session.sent[keep + same :]
        del session.sent[keep + same :]
        session.upcoming = deque(wanted[same:])
        session.edit += 1
        # Une vidéo encore utile plus haut dans la file ne se retire pas :
        # l'écran les enlèverait toutes.
        seen = {s.video for s in session.sent}
        for video in dict.fromkeys(s.video for s in extra):
            if video not in seen:
                await _send(repo, session, "removeVideo", {"videoId": video})
        session.fill_after = 0.0
        _ensure_fill(repo, session, cookies_file)


async def stop(repo, user_id: int, screen_id: str) -> None:
    """Fin de la diffusion : la vidéo s'arrête et l'écran voit la
    télécommande partir."""
    session = await _session(repo, user_id, screen_id)
    session.asked_play += 1
    session.play += 1
    session.sent, session.at, session.upcoming = [], 0, deque()
    try:
        await _send(repo, session, "stopVideo")
    finally:
        async with session.lock:
            params = {**session._params(), "CVER": 1, "RID": session.offset + 2, "auth_failure_option": "send_error"}
            was_open = session.connected
            session.drop()
            session._forget_playback()
            if was_open:
                try:
                    await _post("/bc/bind", params=params, data={
                        "ui": "", "TYPE": "terminate",
                        "clientDisconnectReason": "MDX_SESSION_DISCONNECT_REASON_DISCONNECTED_BY_USER",
                    })
                except CastError:
                    pass


def _ensure_fill(repo, session: Session, cookies_file) -> None:
    """Complète la file de l'écran s'il en reste et que personne ne s'en
    occupe déjà."""
    busy = session.filler is not None and not session.filler.done() and session.filling == session.play
    if not session.upcoming or busy or not session.connected or time.monotonic() < session.fill_after:
        return
    session.filling = session.play
    session.filler = _spawn(_fill(repo, session, cookies_file))


async def _fill(repo, session: Session, cookies_file) -> None:
    play, lost, refused = session.play, 0, 0
    while session.upcoming and session.play == play:
        if not session.connected:
            # Session perdue, téléphone peut-être en veille : personne
            # d'autre ne la rouvrira.
            lost += 1
            if lost > 5 or session.present is False:
                return
            try:
                await _send(repo, session, "getNowPlaying")
            except CastError:
                pass
            await asyncio.sleep(RECONNECT_EVERY)
            continue
        lost = 0
        if session.ahead() >= QUEUE_AHEAD:
            await asyncio.sleep(1)
            continue
        track, edit = session.upcoming[0], session.edit
        try:
            video = await video_id_for(repo, track, cookies_file)
        except Exception:  # un titre qui échoue n'arrête pas la file
            logger.exception("Vidéo introuvable pour la file de l'écran")
            video = None
        async with session.editing:
            if session.play != play:
                return
            if session.edit != edit:
                continue  # la file a changé pendant la recherche
            session.upcoming.popleft()
            if not video:
                session.skipped.add((track.source, track.source_id))
                continue
            session.sent.append(Sent(video, track.source, track.source_id))
            try:
                await _send(repo, session, "addVideo", {"videoId": video})
                refused = 0
            except CastError as exc:
                logger.info("Ajout à la file de l'écran refusé : %s", exc)
                if session.play != play:
                    return
                session.sent.pop()
                session.upcoming.appendleft(track)
                refused += 1
                if refused >= 2:
                    session.fill_after = time.monotonic() + 30
                    return
