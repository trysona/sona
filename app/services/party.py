"""« Écoute ensemble » : une session où tout le monde entend le même titre au
même moment, chacun sur son téléphone.

Tout est en mémoire (une session ne survit pas à un redémarrage, et n'a pas
à le faire). L'hôte pilote : il envoie le titre en cours, sa position et
l'état lecture/pause ; les autres suivent en relisant l'état toutes les deux
secondes. La position est donnée par une « ancre » : l'heure (serveur) à
laquelle le titre aurait commencé — chacun en déduit où en être maintenant,
quel que soit le moment où il demande.

En plus : discussion, vote pour passer le titre, contrôle partagé (les
invités peuvent mettre en pause ou passer, si l'hôte l'autorise), titres
déjà joués, retrait d'un membre, et passage de la main — à la demande, ou
tout seul si le téléphone de l'hôte ne répond plus (la session continue au
lieu de s'arrêter pour tout le monde).
"""

from __future__ import annotations

import asyncio
import hashlib
import hmac
import random
import secrets
import time
from dataclasses import dataclass, field

CODE_LETTERS = "ABCDEFGHJKLMNPQRSTUVWXYZ"  # sans I ni O (confondus avec 1 et 0)
CODE_LENGTH = 5
# Un membre qui n'a pas relu l'état depuis ce délai n'est plus compté.
MEMBER_TIMEOUT = 30
# Hôte silencieux depuis ce délai : la session est close.
HOST_TIMEOUT = 120
REACTION_TTL = 12
MAX_QUEUE = 100
# Une personne ne remplit pas la file à elle seule ; un titre passé il y a peu n'est pas reproposé.
MAX_PER_USER = 5
RECENT_BLOCK = 5
MAX_MESSAGES = 50
MAX_MESSAGE_LENGTH = 300
HISTORY_SIZE = 30
# Commandes des invités (contrôle partagé) : l'hôte les exécute à sa
# prochaine lecture de l'état ; trop vieilles, elles n'ont plus de sens.
COMMAND_TTL = 20
COMMANDS = ("play", "pause", "next", "previous")

# Règles d'accès. Tout refus d'entrée renvoie le MÊME message : il ne révèle ni un blocage, ni un bannissement,
# ni un verrouillage.
ACCESS_MODES = ("friends", "invite", "link")
NOT_AVAILABLE = "Cette session n'est pas disponible."
DEFAULT_MAX_PARTICIPANTS = 12
MAX_PARTICIPANTS_LIMIT = 50
INVITE_DEFAULT_TTL = 3600
INVITE_MAX_TTL = 7 * 24 * 3600
# Qui peut quoi : `host` (l'hôte seul), `moderators` (hôte + modérateurs), `everyone` (tout membre).
LEVELS = ("host", "moderators", "everyone")
PERMISSIONS = ("add_tracks", "change_track", "pause")
COMMAND_PERMISSION = {"play": "pause", "pause": "pause", "next": "change_track", "previous": "change_track"}


class PartyError(Exception):
    def __init__(self, status: int, message: str) -> None:
        super().__init__(message)
        self.status = status


@dataclass
class Member:
    user_id: int
    name: str
    avatar_url: str | None
    last_seen: float
    # Identifiant du compte (UUID) : pour signaler quelqu'un et pour le blocage.
    uid: str | None = None


@dataclass
class QueueItem:
    id: int
    track: dict
    by: str
    # Soirée : les membres votent pour les propositions ; les plus votées
    # passent devant dans la file de l'hôte.
    votes: set[int] = field(default_factory=set)
    by_user_id: int | None = None


@dataclass
class Message:
    id: int
    user_id: int
    by: str
    avatar_url: str | None
    text: str
    at: float
    uid: str | None = None


@dataclass
class Command:
    id: int
    action: str
    by: str
    at: float


@dataclass
class Reaction:
    id: int
    emoji: str
    by: str
    at: float


@dataclass
class Party:
    code: str
    host_user_id: int
    members: dict[int, Member] = field(default_factory=dict)
    track: dict | None = None
    # Heure serveur où la position 0 du titre en cours tombe (lecture), ou
    # position figée (pause).
    anchor: float | None = None
    paused: bool = True
    paused_position: float = 0.0
    # Le pilote regarde le clip du titre : les invités passent dessus.
    clip: bool = False
    queue: list[QueueItem] = field(default_factory=list)
    reactions: list[Reaction] = field(default_factory=list)
    messages: list[Message] = field(default_factory=list)
    commands: list[Command] = field(default_factory=list)
    history: list[dict] = field(default_factory=list)
    # Vote pour passer le titre en cours (remis à zéro à chaque titre).
    skip_votes: set[int] = field(default_factory=set)
    # Contrôle partagé : les invités peuvent mettre en pause, reprendre, passer.
    open_controls: bool = False
    banned: set[int] = field(default_factory=set)
    # Accès et modération (voir docs/INTEGRATION_SERVEUR_MUSIQUE.md §5).
    access: str = "friends"
    locked: bool = False
    chat_enabled: bool = True
    max_participants: int = DEFAULT_MAX_PARTICIPANTS
    permissions: dict = field(default_factory=lambda: {"add_tracks": "everyone", "change_track": "moderators", "pause": "moderators"})
    moderators: set[int] = field(default_factory=set)
    muted: set[int] = field(default_factory=set)
    # Invitation : seule l'empreinte du jeton est gardée ; il expire.
    invite_hash: str | None = None
    invite_expires: float = 0.0
    version: int = 0
    next_id: int = 1
    created_at: float = field(default_factory=time.time)

    @property
    def host(self) -> Member | None:
        return self.members.get(self.host_user_id)

    def position(self, now: float) -> float:
        if self.paused or self.anchor is None:
            return self.paused_position
        return max(0.0, now - self.anchor)

    def bump(self) -> None:
        self.version += 1

    def take_id(self) -> int:
        value = self.next_id
        self.next_id += 1
        return value

    def skip_needed(self) -> int:
        """La moitié des invités (arrondie au-dessus), au moins un."""
        guests = len(self.members) - 1
        return max(1, (guests + 1) // 2)


_parties: dict[str, Party] = {}


def reset() -> None:
    """Pour les tests."""
    _parties.clear()


def _now() -> float:
    return time.time()


def _new_code() -> str:
    while True:
        code = "".join(random.choice(CODE_LETTERS) for _ in range(CODE_LENGTH))
        if code not in _parties:
            return code


def _cleanup(now: float) -> None:
    for code in list(_parties):
        party = _parties[code]
        for user_id in [u for u, m in party.members.items() if u != party.host_user_id and now - m.last_seen > MEMBER_TIMEOUT]:
            del party.members[user_id]
            party.skip_votes.discard(user_id)
            party.bump()
        host = party.host
        if host is None or now - host.last_seen > HOST_TIMEOUT:
            # Téléphone de l'hôte éteint ou hors réseau : le membre le plus
            # présent reprend la main, la musique continue pour les autres.
            others = [m for m in party.members.values() if m.user_id != party.host_user_id]
            if not others:
                del _parties[code]
                continue
            if host is not None:
                del party.members[party.host_user_id]
            _set_host(party, max(others, key=lambda m: m.last_seen).user_id)
        party.reactions = [r for r in party.reactions if now - r.at <= REACTION_TTL]
        party.commands = [c for c in party.commands if now - c.at <= COMMAND_TTL]


def _set_host(party: Party, user_id: int) -> None:
    party.host_user_id = user_id
    party.skip_votes.discard(user_id)
    party.commands = []
    party.bump()


def get(code: str) -> Party:
    _cleanup(_now())
    party = _parties.get(code.upper().strip())
    if party is None:
        raise PartyError(404, "Session introuvable ou terminée.")
    return party


def hosted_by(user_id: int) -> Party | None:
    _cleanup(_now())
    return next((p for p in _parties.values() if p.host_user_id == user_id), None)


def all_parties() -> list[Party]:
    _cleanup(_now())
    return list(_parties.values())


def create(user_id: int, name: str, avatar_url: str | None, uid: str | None = None) -> Party:
    existing = hosted_by(user_id)
    if existing is not None:
        existing.members[user_id].last_seen = _now()
        return existing
    # Un hôte ne peut pas être en même temps invité ailleurs.
    leave_all(user_id)
    party = Party(code=_new_code(), host_user_id=user_id)
    party.members[user_id] = Member(user_id, name, avatar_url, _now(), uid)
    _parties[party.code] = party
    return party


def leave_all(user_id: int) -> None:
    for party in list(_parties.values()):
        if user_id in party.members:
            leave(party, user_id)


def hash_invite(token: str) -> str:
    return hashlib.sha256(token.encode()).hexdigest()


def join(
    code: str, user_id: int, name: str, avatar_url: str | None, uid: str | None = None, *,
    is_friend: bool = False, blocked: bool = False, invite: str | None = None,
) -> Party:
    """Entrée dans une session. `is_friend` : ami accepté de l'hôte ; `blocked` : un blocage existe entre la personne et
    un membre (calculés par le service de comptes). Tout refus a le même message, sans rien révéler."""
    party = get(code)
    if user_id in party.members and user_id not in party.banned:
        party.members[user_id].last_seen = _now()
        return party
    refused = PartyError(404, NOT_AVAILABLE)
    if user_id in party.banned or blocked or party.locked or len(party.members) >= party.max_participants:
        raise refused
    if party.access == "friends" and not is_friend:
        raise refused
    if party.access == "invite" and not _invite_ok(party, invite):
        raise refused
    leave_all(user_id)
    party = get(code)
    party.members[user_id] = Member(user_id, name, avatar_url, _now(), uid)
    party.bump()
    return party


def _invite_ok(party: Party, token: str | None) -> bool:
    if not token or party.invite_hash is None or _now() > party.invite_expires:
        return False
    return hmac.compare_digest(hash_invite(token), party.invite_hash)


def leave(party: Party, user_id: int) -> None:
    if user_id == party.host_user_id:
        _parties.pop(party.code, None)  # l'hôte part : la session s'arrête
        return
    if party.members.pop(user_id, None) is not None:
        party.skip_votes.discard(user_id)
        party.bump()


def touch(party: Party, user_id: int) -> None:
    member = party.members.get(user_id)
    if member is None:
        raise PartyError(403, "Tu ne fais pas partie de cette session.")
    member.last_seen = _now()


def set_state(party: Party, user_id: int, track: dict | None, position: float, paused: bool, clip: bool = False) -> None:
    if user_id != party.host_user_id:
        raise PartyError(403, "Seul l'hôte pilote la lecture.")
    now = _now()
    if _track_key(track) != _track_key(party.track):
        party.skip_votes = set()
        if track is not None:
            party.history = [h for h in party.history if _track_key(h) != _track_key(track)]
            party.history.insert(0, track)
            del party.history[HISTORY_SIZE:]
    party.track = track
    party.clip = clip
    party.paused = paused
    party.paused_position = max(0.0, position)
    party.anchor = None if paused else now - max(0.0, position)
    party.members[user_id].last_seen = now
    party.bump()


def role_of(party: Party, user_id: int) -> str:
    if user_id == party.host_user_id:
        return "host"
    return "moderator" if user_id in party.moderators else "listener"


def may(party: Party, user_id: int, permission: str) -> bool:
    level = party.permissions.get(permission, "moderators")
    role = role_of(party, user_id)
    if level == "everyone":
        return True
    if level == "moderators":
        return role in ("host", "moderator")
    return role == "host"


def is_staff(party: Party, user_id: int) -> bool:
    # Présent dans la session : un modérateur expulsé ou parti ne commande plus rien.
    return user_id in party.members and role_of(party, user_id) in ("host", "moderator")


def propose(party: Party, user_id: int, track: dict) -> QueueItem:
    touch(party, user_id)
    if not may(party, user_id, "add_tracks"):
        raise PartyError(403, "L'hôte n'a pas ouvert l'ajout de titres.")
    if len(party.queue) >= MAX_QUEUE:
        raise PartyError(400, "La file de la session est pleine.")
    if any(_track_key(q.track) == _track_key(track) for q in party.queue):
        raise PartyError(409, "Ce titre est déjà proposé : vote pour lui !")
    if _track_key(track) in [_track_key(h) for h in party.history[:RECENT_BLOCK]]:
        raise PartyError(409, "Ce titre vient de passer : propose-en un autre.")
    if sum(1 for q in party.queue if q.by_user_id == user_id) >= MAX_PER_USER and user_id != party.host_user_id:
        raise PartyError(429, f"Tu as déjà {MAX_PER_USER} propositions en attente : laisse-les passer ou retires-en une.")
    item =QueueItem(party.take_id(), track, party.members[user_id].name, {user_id}, user_id)
    party.queue.append(item)
    party.bump()
    return item


def vote(party: Party, user_id: int, item_id: int) -> None:
    """Vote (ou retire son vote) pour une proposition."""
    touch(party, user_id)
    item = next((q for q in party.queue if q.id == item_id), None)
    if item is None:
        raise PartyError(404, "Proposition introuvable (déjà jouée ?).")
    if user_id in item.votes:
        item.votes.discard(user_id)
    else:
        item.votes.add(user_id)
    party.bump()


def ordered_queue(party: Party) -> list[QueueItem]:
    """Les plus votées d'abord, puis par ordre d'arrivée."""
    return sorted(party.queue, key=lambda q: (-len(q.votes), q.id))


def consume(party: Party, user_id: int, ids: list[int]) -> None:
    """L'hôte a repris ces propositions dans sa file de lecture."""
    if user_id != party.host_user_id:
        raise PartyError(403, "Seul l'hôte gère la file.")
    wanted = set(ids)
    party.queue = [q for q in party.queue if q.id not in wanted]
    party.bump()


def unpropose(party: Party, user_id: int, item_id: int) -> None:
    """Retire une proposition : l'hôte, ou celui qui l'a faite."""
    touch(party, user_id)
    item = next((q for q in party.queue if q.id == item_id), None)
    if item is None:
        raise PartyError(404, "Proposition introuvable (déjà jouée ?).")
    if user_id not in (party.host_user_id, item.by_user_id):
        raise PartyError(403, "Seul l'hôte ou l'auteur retire une proposition.")
    party.queue.remove(item)
    party.bump()


def react(party: Party, user_id: int, emoji: str) -> None:
    touch(party, user_id)
    party.reactions.append(Reaction(party.take_id(), emoji[:8], party.members[user_id].name, _now()))
    party.reactions = party.reactions[-30:]
    party.bump()


def say(party: Party, user_id: int, text: str) -> None:
    touch(party, user_id)
    if not party.chat_enabled:
        raise PartyError(403, "Le chat est désactivé dans cette session.")
    if user_id in party.muted:
        raise PartyError(403, "Ton chat a été coupé dans cette session.")
    text = " ".join(text.split())[:MAX_MESSAGE_LENGTH]
    if not text:
        raise PartyError(400, "Message vide.")
    member = party.members[user_id]
    party.messages.append(Message(party.take_id(), user_id, member.name, member.avatar_url, text, _now(), member.uid))
    del party.messages[:-MAX_MESSAGES]
    party.bump()


def vote_skip(party: Party, user_id: int) -> None:
    """Vote (ou retire son vote) pour passer le titre en cours."""
    touch(party, user_id)
    if party.track is None:
        raise PartyError(409, "Rien à passer pour l'instant.")
    if user_id == party.host_user_id:
        raise PartyError(400, "Tu es l'hôte : passe le titre directement.")
    if user_id in party.skip_votes:
        party.skip_votes.discard(user_id)
    else:
        party.skip_votes.add(user_id)
    party.bump()


def command(party: Party, user_id: int, action: str) -> None:
    """Contrôle partagé : un invité demande lecture, pause ou titre suivant."""
    touch(party, user_id)
    if action not in COMMANDS:
        raise PartyError(400, f"Action inconnue : {action}")
    if user_id != party.host_user_id and not (party.open_controls or may(party, user_id, COMMAND_PERMISSION[action])):
        raise PartyError(403, "L'hôte n'a pas ouvert le contrôle aux invités.")
    party.commands.append(Command(party.take_id(), action, party.members[user_id].name, _now()))
    party.bump()


def configure(
    party: Party, user_id: int, open_controls: bool | None = None, *, access: str | None = None, locked: bool | None = None,
    chat_enabled: bool | None = None, max_participants: int | None = None, permissions: dict | None = None,
) -> None:
    if user_id != party.host_user_id:
        raise PartyError(403, "Seul l'hôte règle la session.")
    if open_controls is not None:
        party.open_controls = open_controls
    if access is not None:
        if access not in ACCESS_MODES:
            raise PartyError(400, f"Accès inconnu : {access}")
        party.access = access
    if locked is not None:
        party.locked = locked
    if chat_enabled is not None:
        party.chat_enabled = chat_enabled
    if max_participants is not None:
        if not 2 <= max_participants <= MAX_PARTICIPANTS_LIMIT:
            raise PartyError(400, f"Entre 2 et {MAX_PARTICIPANTS_LIMIT} participants.")
        party.max_participants = max_participants
    for key, level in (permissions or {}).items():
        if key not in PERMISSIONS or level not in LEVELS:
            raise PartyError(400, f"Droit inconnu : {key}={level}")
        party.permissions[key] = level
    party.bump()


def create_invite(party: Party, user_id: int, ttl_seconds: int = INVITE_DEFAULT_TTL) -> tuple[str, float]:
    """Jeton d'invitation (affiché une seule fois ; seule son empreinte est gardée), valable au plus 7 jours."""
    if not is_staff(party, user_id):
        raise PartyError(403, "Seul l'hôte ou un modérateur invite.")
    ttl = max(60, min(int(ttl_seconds), INVITE_MAX_TTL))
    token = secrets.token_urlsafe(24)
    party.invite_hash = hash_invite(token)
    party.invite_expires = _now() + ttl
    party.bump()
    return token, party.invite_expires


def revoke_invite(party: Party, user_id: int) -> None:
    if not is_staff(party, user_id):
        raise PartyError(403, "Seul l'hôte ou un modérateur révoque.")
    party.invite_hash = None
    party.bump()


def _target(party: Party, user_id: int, member_id: int) -> None:
    """Hôte et modérateurs agissent sur un membre ordinaire ; seul l'hôte agit sur un modérateur ; jamais sur l'hôte."""
    if not is_staff(party, user_id):
        raise PartyError(403, "Seuls l'hôte et les modérateurs peuvent faire ça.")
    if member_id == user_id:
        raise PartyError(400, "Tu ne peux pas faire ça sur toi-même.")
    if member_id == party.host_user_id or (member_id in party.moderators and user_id != party.host_user_id):
        raise PartyError(403, "Tu ne peux pas agir sur ce membre.")
    if member_id not in party.members:
        raise PartyError(404, "Ce membre n'est plus dans la session.")


def ban(party: Party, user_id: int, member_id: int) -> None:
    _target(party, user_id, member_id)
    party.banned.add(member_id)
    party.moderators.discard(member_id)
    leave(party, member_id)


def mute(party: Party, user_id: int, member_id: int, muted: bool) -> None:
    _target(party, user_id, member_id)
    (party.muted.add if muted else party.muted.discard)(member_id)
    party.bump()


def set_moderator(party: Party, user_id: int, member_id: int, moderator: bool) -> None:
    if user_id != party.host_user_id:
        raise PartyError(403, "Seul l'hôte nomme les modérateurs.")
    if member_id == user_id or member_id not in party.members:
        raise PartyError(404, "Ce membre n'est plus dans la session.")
    (party.moderators.add if moderator else party.moderators.discard)(member_id)
    party.bump()


def delete_message(party: Party, user_id: int, message_id: int) -> None:
    if not is_staff(party, user_id):
        raise PartyError(403, "Seuls l'hôte et les modérateurs suppriment un message.")
    before = len(party.messages)
    party.messages = [m for m in party.messages if m.id != message_id]
    if len(party.messages) == before:
        raise PartyError(404, "Message introuvable.")
    party.bump()


def close(code: str) -> None:
    """Fermeture par la modération (ou l'hôte) : la session disparaît pour tout le monde."""
    _parties.pop(code.upper().strip(), None)


def on_block(user_id: int, other_id: int) -> None:
    """Un blocage créé pendant une session retire la personne qui n'est pas l'hôte ; si c'est l'hôte, le bloqué part."""
    for party in list(_parties.values()):
        if user_id in party.members and other_id in party.members:
            leave(party, other_id if user_id == party.host_user_id else user_id)


def transfer(party: Party, user_id: int, new_host: int) -> None:
    """L'hôte passe la main à un autre membre."""
    if user_id != party.host_user_id:
        raise PartyError(403, "Seul l'hôte peut passer la main.")
    if new_host not in party.members or new_host == user_id:
        raise PartyError(404, "Ce membre n'est plus dans la session.")
    _set_host(party, new_host)


def kick(party: Party, user_id: int, member_id: int) -> None:
    """Expulsion : la personne peut revenir (si l'accès le permet). Pour l'en empêcher : `ban`."""
    _target(party, user_id, member_id)
    party.moderators.discard(member_id)
    leave(party, member_id)


def _track_key(track: dict | None) -> tuple | None:
    return (track.get("source"), str(track.get("source_id"))) if track else None


async def wait_change(party: Party, since: int, timeout: float) -> None:
    """Attend un changement de la session (au plus `timeout` s) : les invités
    suivent un changement de titre ou une pause tout de suite, sans relire
    l'état en boucle."""
    deadline = _now() + min(max(timeout, 0.0), 25.0)
    while party.version == since and _now() < deadline and _parties.get(party.code) is party:
        await asyncio.sleep(0.2)


def snapshot(party: Party, viewer_id: int) -> dict:
    now = _now()
    host = party.host
    return {
        "code": party.code,
        "is_host": viewer_id == party.host_user_id,
        "host_name": host.name if host else None,
        "members": [
            {"id": m.user_id, "uid": m.uid, "name": m.name, "avatar_url": m.avatar_url, "is_host": m.user_id == party.host_user_id,
             "is_me": m.user_id == viewer_id, "role": role_of(party, m.user_id), "muted": m.user_id in party.muted}
            for m in sorted(party.members.values(), key=lambda m: (m.user_id != party.host_user_id, m.name))
        ],
        "track": party.track,
        "paused": party.paused,
        "clip": party.clip,
        "position": party.position(now),
        "server_time": now,
        "queue": [
            {"id": q.id, "track": q.track, "by": q.by, "votes": len(q.votes), "voted": viewer_id in q.votes,
             "mine": q.by_user_id == viewer_id}
            for q in ordered_queue(party)
        ],
        "reactions": [{"id": r.id, "emoji": r.emoji, "by": r.by, "age": now - r.at} for r in party.reactions],
        "messages": [
            {"id": m.id, "uid": m.uid, "by": m.by, "avatar_url": m.avatar_url, "text": m.text, "mine": m.user_id == viewer_id, "age": now - m.at}
            for m in party.messages
        ],
        "skip": {"votes": len(party.skip_votes), "needed": party.skip_needed(), "voted": viewer_id in party.skip_votes},
        "open_controls": party.open_controls,
        "access": party.access,
        "locked": party.locked,
        "chat_enabled": party.chat_enabled,
        "max_participants": party.max_participants,
        "permissions": party.permissions,
        "role": role_of(party, viewer_id),
        "per_user": MAX_PER_USER,
        # Seul l'hôte exécute les commandes des invités.
        "commands": [{"id": c.id, "action": c.action, "by": c.by} for c in party.commands] if viewer_id == party.host_user_id else [],
        "history": party.history,
        "version": party.version,
    }
