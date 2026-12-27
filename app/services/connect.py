"""Sona Connect : un seul lecteur pour tous les appareils d'un compte
(l'iPhone, Sona web sur un ou plusieurs ordinateurs), comme Spotify Connect.

Chaque appareil se signale toutes les quelques secondes (`sync`) avec son
état de lecture ; il reçoit en retour la liste des appareils, la dernière
lecture du compte (pour reprendre ailleurs) et les commandes qu'un autre
appareil lui a envoyées (pause, suivant, « écoute ici »…).

Réactivité : un appareil peut attendre la nouvelle (`sync_wait`, jusqu'à
une trentaine de secondes) plutôt que redemander sans cesse — il est
réveillé dès qu'une commande l'attend ou que la lecture change ailleurs.

Gardé en mémoire seulement : c'est un état de l'instant.
"""

from __future__ import annotations

import asyncio
import time
from collections.abc import Awaitable, Callable
from dataclasses import dataclass, field

ONLINE_SECONDS = 30        # appareil considéré connecté (l'iPhone au repos se signale toutes les 20 s)
PENDING_SECONDS = 30       # commande ou envoi non relevé : abandonné ensuite
FORGET_SECONDS = 24 * 3600  # appareil oublié
MAX_QUEUE = 150
MAX_COMMANDS = 20
ACTIONS = {"play", "pause", "toggle", "next", "previous", "seek", "volume", "transfer",
           # Télécommande complète (Appareils) : options et file de l'appareil.
           "shuffle", "repeat", "like", "play_index",
           # Lancer une liste de titres sur l'appareil (recherche, album…).
           "play_tracks",
           # Lancer (on) ou quitter le clip du titre en cours.
           "clip"}


@dataclass
class Device:
    id: str
    name: str
    kind: str
    last_seen: float = 0.0
    playing: bool = False
    track: dict | None = None
    volume: float | None = None
    # Position dans le titre au dernier relevé (`at`) : chaque appareil se
    # pilote avec sa propre lecture, pas seulement celle de la session.
    position: float = 0.0
    at: float = 0.0
    # Options de lecture telles que l'appareil les donne (None : inconnues).
    shuffle: bool | None = None
    repeat: str | None = None
    liked: bool | None = None
    clip: int | None = None   # hauteur d'image du clip quand c'est lui qui joue (sa position est celle du clip)
    # Sa file d'attente (pour « À suivre » sur la télécommande).
    queue: list[dict] = field(default_factory=list)
    index: int = 0
    queue_name: str = ""
    # Titre en chargement : la position n'avance pas encore.
    buffering: bool = False
    # Page fermée pendant la lecture : hors ligne tout de suite, jusqu'au prochain signal.
    gone: bool = False
    # Requêtes d'attente ouvertes : tant qu'il y en a, l'appareil écoute, même sans nouvelle depuis 25 s.
    waiting: int = 0
    # Numéro de la dernière attente ouverte : une plus ancienne (téléphone sorti de veille, réseau changé) n'a plus
    # personne au bout, elle ne doit pas emporter les commandes.
    turn: int = 0


@dataclass
class Account:
    devices: dict[str, Device] = field(default_factory=dict)
    commands: dict[str, list[dict]] = field(default_factory=dict)
    # Dernière lecture du compte, sur n'importe quel appareil.
    session: dict | None = None
    # « Écouter sur… » en attente : (cible, titre, heure). La lecture ne change
    # d'appareil qu'une fois la cible en train de jouer.
    handoff: tuple[str, str | None, float] | None = None
    # Appareils à faire taire (qui a pris la main, quand), jusqu'à ce qu'ils se disent en pause : la commande a pu se perdre.
    hushed: dict[str, tuple[str, float]] = field(default_factory=dict)
    # Réveil des appareils qui attendent (voir `sync_wait`).
    event: asyncio.Event | None = None

    def notify(self) -> None:
        if self.event is not None:
            self.event.set()
        self.event = asyncio.Event()

    def waiter(self) -> asyncio.Event:
        if self.event is None:
            self.event = asyncio.Event()
        return self.event


_accounts: dict[int, Account] = {}
# PC déjà inscrits dans « Appareils » par ce processus (voir routers/connect.py).
autosaved: set[tuple[int, str, str]] = set()


def _now() -> float:
    return time.time()


def reset() -> None:
    """Pour les tests."""
    _accounts.clear()
    autosaved.clear()


def wake(user_id: int) -> None:
    """Réveille les appareils du compte qui attendent des nouvelles (sync_wait)."""
    account = _accounts.get(user_id)
    if account is not None:
        account.notify()


def _account(user_id: int) -> Account:
    account = _accounts.setdefault(user_id, Account())
    now = _now()
    for device_id in [d.id for d in account.devices.values() if now - d.last_seen > FORGET_SECONDS]:
        account.devices.pop(device_id, None)
        account.commands.pop(device_id, None)
    return account


def _online(device: Device, now: float) -> bool:
    return not device.gone and (device.waiting > 0 or now - device.last_seen <= ONLINE_SECONDS)


def _position(account: Account, session: dict, now: float) -> float:
    """Position actuelle : elle avance toute seule tant que l'appareil qui
    joue donne des nouvelles, puis se fige."""
    position = session["position"]
    if not session["paused"] and not session.get("buffering"):
        owner = account.devices.get(session["device_id"])
        until = session["at"] if owner is None else now if _online(owner, now) else owner.last_seen
        position += max(0.0, until - session["at"])
    duration = (session.get("track") or {}).get("duration_seconds")
    return max(0.0, min(position, float(duration)) if duration else position)


def bye(user_id: int, device_id: str) -> None:
    """La page qui jouait se ferme : sa lecture se fige ici, sans attendre qu'elle soit portée disparue."""
    now = _now()
    account = _account(user_id)
    device = account.devices.get(device_id)
    if device is None:
        return
    current = account.session
    if current is not None and current["device_id"] == device_id and not current["paused"]:
        account.session = current | {"position": _position(account, current, now), "paused": True, "at": now}
    device.position, device.at = _device_position(device, now), now
    device.playing, device.buffering, device.gone, device.last_seen = False, False, True, now
    account.commands.pop(device_id, None)
    account.notify()


def sync(user_id: int, device_id: str, name: str, kind: str, state: dict | None, claim: bool = False) -> dict:
    """Un appareil se signale. `state` : sa lecture (None s'il ne joue
    rien) ; `claim` : on vient d'y lancer la lecture à la main — les autres
    appareils qui jouent se mettent en pause (un seul lecteur à la fois)."""
    now = _now()
    account = _account(user_id)
    before = _signature(account, now)
    device = account.devices.get(device_id) or Device(id=device_id, name=name, kind=kind)
    device.name, device.kind, device.last_seen, device.gone = name, kind, now, False
    account.devices[device_id] = device

    if state and state.get("queue"):
        queue = state["queue"][:MAX_QUEUE]
        index = max(0, min(int(state.get("index") or 0), len(queue) - 1))
        paused = bool(state.get("paused"))
        buffering = not paused and bool(state.get("buffering"))
        device.playing, device.buffering = not paused, buffering
        device.track = queue[index]
        device.volume = state.get("volume")
        device.position, device.at = float(state.get("position") or 0), now
        device.shuffle, device.repeat, device.liked, device.clip = state.get("shuffle"), state.get("repeat"), state.get("liked"), state.get("clip")
        device.queue, device.index, device.queue_name = queue, index, state.get("name") or ""
        title = queue[index].get("source_id")
        # Un envoi n'est confirmé que quand le son sort : la source ne se tait pas pendant le chargement.
        confirmed = not paused and not buffering and account.handoff is not None and account.handoff[:2] == (device_id, title) \
            and now - account.handoff[2] <= PENDING_SECONDS
        claim = not paused and (claim or confirmed)
        if claim:
            account.handoff = None
        # Un CD n'existe que sur cet appareil : il se pilote à distance, mais ne se reprend pas ailleurs.
        cd = queue[index].get("source") == "cd"
        current = account.session
        mine = current is None or current["device_id"] == device_id
        moved = current is not None and current["device_id"] == device_id and abs(
            _position(account, current, now) - float(state.get("position") or 0)) > 1.5
        # La session suit l'appareil qui joue. Elle ne passe d'un appareil à
        # l'autre que sur une lecture réclamée, ou si le précédent ne joue
        # plus : sinon deux appareils qui jouent se la reprennent sans fin.
        if cd:
            if current is not None and mine and not current["paused"]:
                account.session = current | {"position": _position(account, current, now), "paused": True, "at": now}
        elif mine or (not paused and (claim or not _session_playing(account, now))):
            account.session = {
                "device_id": device_id, "device_name": name, "queue": queue, "index": index,
                "position": float(state.get("position") or 0), "paused": paused, "at": now,
                "name": state.get("name") or "", "track": queue[index], "buffering": buffering,
            }
        hush = account.hushed.get(device_id)
        if claim:
            _pause_others(account, now, device_id, name)
        elif hush and (paused or now - hush[1] > PENDING_SECONDS or not _session_playing(account, now) or account.session["device_id"] == device_id):
            account.hushed.pop(device_id)
        elif hush and not any(c["action"] == "pause" for _, c in account.commands.get(device_id, [])):
            _push(account, device_id, {"action": "pause", "from": hush[0]}, now)
    else:
        account.hushed.pop(device_id, None)
        device.playing = device.buffering = False
        device.track = None
        device.queue, device.index = [], 0

    if _signature(account, now) != before or (state and state.get("queue") and moved):
        account.notify()
    commands = _take(account, device_id, now)
    return snapshot(user_id, device_id) | {"commands": commands}


def _signature(account: Account, now: float) -> tuple:
    """Ce qui, en changeant, doit réveiller les appareils qui attendent."""
    session = account.session
    # Options (aléatoire, répéter, j'aime) comprises : la télécommande d'un
    # autre appareil les voit changer tout de suite.
    online = tuple(sorted((d.id, d.playing, d.buffering, d.shuffle, d.repeat, d.liked, d.clip, d.volume)
                          for d in account.devices.values() if _online(d, now)))
    if session is None:
        return (None, online)
    return (session["device_id"], session["paused"], session["index"], (session["track"] or {}).get("source_id"), online)


async def sync_wait(user_id: int, device_id: str, name: str, kind: str, state: dict | None,
                    claim: bool = False, wait: float = 0, dropped: Callable[[], Awaitable[bool]] | None = None) -> dict:
    """`sync`, puis, s'il n'y a rien de neuf pour cet appareil, attente
    (au plus `wait` secondes) d'une commande ou d'un changement de lecture.
    `dropped` : l'appareil a-t-il raccroché ? Ses commandes attendent alors sa prochaine requête."""
    result = sync(user_id, device_id, name, kind, state, claim)
    if wait <= 0 or result["commands"]:
        return result
    account = _account(user_id)
    event = account.waiter()
    device = account.devices[device_id]
    device.waiting += 1
    device.turn += 1
    turn = device.turn
    try:
        await asyncio.wait_for(event.wait(), timeout=wait)
    except asyncio.TimeoutError:
        pass
    finally:
        device.waiting -= 1
        device.last_seen = _now()
    account = _account(user_id)
    lost = turn != device.turn or (dropped is not None and await dropped())
    return snapshot(user_id, device_id) | {"commands": [] if lost else _take(account, device_id, _now())}


def _device_position(device: Device, now: float) -> float:
    until = now if _online(device, now) else device.last_seen
    position = device.position + (max(0.0, until - device.at) if device.playing and not device.buffering else 0)
    duration = (device.track or {}).get("duration_seconds")
    return max(0.0, min(position, float(duration)) if duration else position)


def _device_dict(device: Device, now: float, me: str | None = None) -> dict:
    online = _online(device, now)
    return {
        "id": device.id, "name": device.name, "kind": device.kind, "is_me": device.id == me,
        "playing": device.playing and online, "track": device.track, "volume": device.volume,
        "position": round(_device_position(device, now), 2), "online": online,
        "seen_seconds": round(now - device.last_seen, 1),
        "shuffle": device.shuffle, "repeat": device.repeat, "liked": device.liked, "clip": device.clip, "buffering": device.buffering,
    }


def device_info(user_id: int, device_id: str) -> dict | None:
    """Ce qu'on sait d'un appareil du compte (vu dans les dernières 24 h)."""
    device = _account(user_id).devices.get(device_id)
    return None if device is None else _device_dict(device, _now())


def device_queue(user_id: int, device_id: str) -> dict | None:
    """File d'attente d'un appareil allumé : titre en cours et suivants."""
    device = _account(user_id).devices.get(device_id)
    if device is None or not _online(device, _now()):
        return None
    return {"index": device.index, "name": device.queue_name, "queue": device.queue}


def _session_playing(account: Account, now: float) -> bool:
    session = account.session
    if not session or session["paused"]:
        return False
    device = account.devices.get(session["device_id"])
    return device is not None and _online(device, now) and device.playing


def snapshot(user_id: int, device_id: str | None = None) -> dict:
    now = _now()
    account = _account(user_id)
    session = account.session
    active = session["device_id"] if session and _session_playing(account, now) else None
    devices = sorted(
        (d for d in account.devices.values() if _online(d, now) or d.id == device_id),
        key=lambda d: (d.id != device_id, d.name.casefold()),
    )
    return {
        "devices": [_device_dict(d, now, device_id) for d in devices],
        "active_device_id": active,
        "session": None if session is None else {
            "device_id": session["device_id"], "device_name": session["device_name"],
            "queue": session["queue"], "index": session["index"], "name": session["name"],
            "track": session["track"], "position": round(_position(account, session, now), 2),
            "paused": not active, "age_seconds": round(now - session["at"], 1),
            "buffering": bool(active and session.get("buffering")),
        },
    }


def _push(account: Account, device_id: str, command: dict, now: float) -> None:
    queue = account.commands.setdefault(device_id, [])
    queue.append((now, command))
    del queue[:-MAX_COMMANDS]


def _take(account: Account, device_id: str, now: float) -> list[dict]:
    """Commandes à remettre à cet appareil, sans celles qui ont trop attendu."""
    return [c for at, c in account.commands.pop(device_id, []) if now - at <= PENDING_SECONDS]


def _pause_others(account: Account, now: float, keep: str, sender: str) -> None:
    """Les autres appareils qui jouent se mettent en pause : un seul lecteur."""
    account.hushed.pop(keep, None)
    account.commands[keep] = [(at, c) for at, c in account.commands.get(keep, []) if c["action"] != "pause"]
    for other in account.devices.values():
        if other.id != keep and other.playing and _online(other, now):
            _push(account, other.id, {"action": "pause", "from": sender}, now)
            other.playing = False
            account.hushed[other.id] = (sender, now)


class NothingToPlay(Exception):
    """« Écouter sur… » alors que rien n'a encore été lancé sur le compte."""


def command(user_id: int, from_device: str, target: str, action: str, payload: dict | None = None) -> bool:
    """Commande envoyée à un autre appareil ; relevée à son prochain `sync`.
    `transfer` : « écoute sur cet appareil » — la cible reçoit la session
    (file, titre, position) ; les autres ne se mettent en pause que
    lorsqu'elle joue (voir `sync`)."""
    if action not in ACTIONS:
        raise ValueError(action)
    now = _now()
    account = _account(user_id)
    device = account.devices.get(target)
    if device is None or not _online(device, now):
        return False
    sender = account.devices.get(from_device)
    body = {"action": action, "from": sender.name if sender else "", **(payload or {})}
    if action == "pause":
        del body["from"]  # simple pause à distance : « Lecture passée sur… » n'est que pour une reprise
    if action == "transfer":
        session = account.session
        if not session:
            raise NothingToPlay
        body.update({
            "queue": session["queue"], "index": session["index"], "name": session["name"],
            "position": round(_position(account, session, now), 2),
        })
        account.handoff = (target, (session["track"] or {}).get("source_id"), now)
    # Une liste lancée à distance se confirme pareil : les autres s'arrêtent quand la cible joue.
    if action == "play_tracks" and body.get("queue"):
        account.handoff = (target, body["queue"][body.get("index") or 0].get("source_id"), now)
    _push(account, target, body, now)
    account.notify()
    return True
