"""Sosie musical : le compte Sona qui écoute le plus comme toi.

Confidentialité (à ne pas assouplir) :
- seuls les comptes qui ont activé l'option, des deux côtés, actifs, acceptés, qui partagent leurs écoutes et
  non bloqués ;
- jamais de pseudo, d'identifiant ni de coordonnées dans une réponse tant que les deux ne sont pas amis ;
- la zone n'est montrée que si le sosie l'a choisi, et se limite à la grande ville la plus proche ;
- sans le service de comptes, on ne montre rien.

Le calcul tourne en tâche de fond (Python) ; Python et Rust (rust/src/sonadump.rs) relisent le cache et
revérifient ces règles à chaque lecture.
"""

from __future__ import annotations

import asyncio
import csv
import logging
import math
from collections import Counter
from datetime import datetime, timedelta, timezone
from functools import lru_cache
from pathlib import Path
from statistics import median

from app.db.repository import Play
from app.services.sonadump import RECAP_EDITION
from app.services.stats import seconds_of

logger = logging.getLogger(__name__)

MIN_ACCOUNTS = 20
MIN_COMMON_ARTISTS = 8
MIN_PLAYS = 50
TOP_ARTISTS = 300
STALE_AFTER = timedelta(days=7)
LOOP_SECONDS = 300
AREA_MAX_KM = 150
COUNTRY_MAX_KM = 300
NOT_ENOUGH = "Pas encore assez de monde sur Sona pour trouver ton sosie. Reviens quand plus de monde l'aura activé."
CITIES_PATH = Path(__file__).resolve().parent.parent / "data" / "cities_100k.csv"


def year_bounds() -> tuple[str, str]:
    year = RECAP_EDITION["year"]
    return f"{year}-01-01T00:00:00+00:00", f"{year + 1}-01-01T00:00:00+00:00"


def vector(plays: list[Play]) -> tuple[dict[str, float], dict[str, tuple[str, int]]]:
    """(poids par artiste, nom et secondes par artiste). Clé : identifiant d'artiste, sinon nom normalisé."""
    ids = {p.artist.casefold(): p.artist_source_id for p in plays if p.artist_source_id}
    seconds: Counter = Counter()
    names: dict[str, str] = {}
    for p in plays:
        name = p.artist.casefold()
        key = ids.get(name) or "n:" + " ".join(name.split())
        seconds[key] += seconds_of(p)
        names[key] = p.artist
    top = seconds.most_common(TOP_ARTISTS)
    return {k: math.log1p(s) for k, s in top}, {k: (names[k], s) for k, s in top}


def cosine(a: dict[str, float], b: dict[str, float]) -> float:
    common = a.keys() & b.keys()
    if not common:
        return 0.0
    norm = math.sqrt(sum(v * v for v in a.values())) * math.sqrt(sum(v * v for v in b.values()))
    return sum(a[k] * b[k] for k in common) / norm if norm else 0.0


def percent(score: float) -> int:
    """Jamais 100 : deux comptes différents ne sont pas la même personne."""
    return max(1, min(99, int(score * 100 + 0.5)))


@lru_cache(maxsize=1)
def cities() -> tuple[tuple[str, str, float, float, str], ...]:
    try:
        with CITIES_PATH.open(encoding="utf-8", newline="") as f:
            return tuple((r["name"], r["country"], float(r["lat"]), float(r["lon"]), r["country_name"]) for r in csv.DictReader(f))
    except OSError:
        logger.warning("Fichier des villes absent : le sosie n'aura pas de zone.")
        return ()


def _km(lat1: float, lon1: float, lat2: float, lon2: float) -> float:
    p1, p2 = math.radians(lat1), math.radians(lat2)
    h = math.sin((p2 - p1) / 2) ** 2 + math.cos(p1) * math.cos(p2) * math.sin(math.radians(lon2 - lon1) / 2) ** 2
    return 12742 * math.asin(min(1.0, math.sqrt(h)))


def location(plays: list[Play]) -> tuple[str | None, str | None]:
    """(code pays, « Près de Ville, Pays ») d'après la médiane des lieux d'écoute. Jamais plus précis."""
    points = [(p.lat, p.lon) for p in plays if p.lat is not None and p.lon is not None]
    if len(points) < 5 or not cities():
        return None, None
    lat, lon = median(p[0] for p in points), median(p[1] for p in points)
    distance, name, country, country_name = min((_km(lat, lon, c[2], c[3]), c[0], c[1], c[4]) for c in cities())
    if distance > COUNTRY_MAX_KM:
        return None, None
    area = f"Près de {name}, {country_name}" if len(points) >= 20 and distance <= AREA_MAX_KM else None
    return country, area


async def eligible(deps, user_id: int, uid: str) -> dict[int, tuple[str, bool, object]]:
    """Les autres comptes qui peuvent être mon sosie : user_id → (uid, montre sa zone, relation)."""
    rows = [r for r in await deps.repo.sosie_candidates() if r[0] != user_id and r[1] != uid]
    relations = {}
    for i in range(0, len(rows), 500):
        relations.update(await deps.accounts.relations(uid, [r[1] for r in rows[i:i + 500]]))
    return {
        other: (other_uid, show, rel)
        for other, other_uid, show in rows
        if (rel := relations.get(other_uid)) and rel.visible and not rel.blocked
    }


async def _vector_of(deps, user_id: int, cache: dict) -> tuple[dict[str, float], int]:
    if user_id not in cache:
        plays = await deps.repo.plays_between(user_id, *year_bounds())
        cache[user_id] = (vector(plays)[0], len(plays))
    return cache[user_id]


async def refresh(deps, user_id: int, uid: str, cache: dict | None = None) -> None:
    """Recalcule et met en cache le sosie d'une personne."""
    cache = {} if cache is None else cache
    others = await eligible(deps, user_id, uid)
    if len(others) + 1 < MIN_ACCOUNTS:
        await deps.repo.sosie_forget(user_id)
        return
    mine, count = await _vector_of(deps, user_id, cache)
    best: tuple[float, int] | None = None
    if count >= MIN_PLAYS:
        for other in sorted(others):
            theirs, other_count = await _vector_of(deps, other, cache)
            if other_count < MIN_PLAYS or len(mine.keys() & theirs.keys()) < MIN_COMMON_ARTISTS:
                continue
            score = cosine(mine, theirs)
            if best is None or score > best[0]:
                best = (score, other)
    await deps.repo.sosie_save(user_id, best and best[1], best[0] if best else 0.0, count)


def _stale(row, count: int) -> bool:
    computed = datetime.fromisoformat(row["computed_at"])
    return datetime.now(timezone.utc) - computed > STALE_AFTER or abs(count - row["plays"]) >= max(25, row["plays"] // 20)


async def refresh_stale(deps) -> int:
    """Un passage de la tâche de fond : seuls les résultats absents ou périmés sont recalculés."""
    cache: dict = {}
    done = 0
    for user_id, uid, _ in await deps.repo.sosie_candidates():
        row = await deps.repo.sosie_row(user_id)
        if row is not None and not _stale(row, await deps.repo.plays_count(user_id, *year_bounds())):
            continue
        await refresh(deps, user_id, uid, cache)
        done += 1
        await asyncio.sleep(0)
    return done


async def background_loop(deps) -> None:
    while True:
        await asyncio.sleep(LOOP_SECONDS)
        if deps.accounts is None:
            continue
        try:
            await refresh_stale(deps)
        except Exception:  # service de comptes injoignable… on réessaiera
            logger.warning("Calcul des sosies reporté", exc_info=True)


def _answer(status: str, sosie: dict | None = None, message: str | None = None) -> dict:
    return {"sosie": sosie, "sosie_status": status, "sosie_message": message}


async def _current(deps) -> tuple[str, dict | None, str | None]:
    """(état, bloc public, uid du sosie). L'uid ne sort jamais du serveur."""
    me = deps.account
    if deps.accounts is None or me is None or not me.supabase_uid:
        return "unavailable", None, None
    if not (await deps.repo.get_settings(deps.user_id)).sosie_enabled:
        return "disabled", None, None
    try:
        others = await eligible(deps, deps.user_id, me.supabase_uid)
        if len(others) + 1 < MIN_ACCOUNTS:
            return "not_enough_people", None, None
        row = await deps.repo.sosie_row(deps.user_id)
        if row is None:
            return "computing", None, None
        if row["match_user_id"] is None:
            return "no_match", None, None
        if row["match_user_id"] not in others:  # retiré, bloqué ou banni depuis le calcul
            await deps.repo.sosie_forget(deps.user_id)
            return "computing", None, None
        uid, show_location, relation = others[row["match_user_id"]]
        mine = await deps.repo.plays_between(deps.user_id, *year_bounds())
        theirs = await deps.repo.plays_between(row["match_user_id"], *year_bounds())
        my_vector, names = vector(mine)
        common = my_vector.keys() & vector(theirs)[0].keys()
        if len(common) < MIN_COMMON_ARTISTS:
            await deps.repo.sosie_forget(deps.user_id)
            return "computing", None, None
        shared = [names[k][0] for k in sorted(common, key=lambda k: (-names[k][1], k))[:3]]
        country, area = location(theirs) if show_location else (None, None)
        state = "friends" if relation.friend else await deps.accounts.sosie_state(me.supabase_uid, uid)
        block = {
            "percent": percent(row["score"]),
            "shared_artists": shared,
            "country": country,
            "area": area,
            "can_say_hello": state == "none",
            "state": state,
        }
        if state == "friends":
            profile = await deps.accounts.profile(uid)
            block["display_name"] = profile.get("display_name") or profile.get("username")
        return "ready", block, uid
    except Exception:  # service injoignable : on ne montre rien plutôt que trop
        logger.warning("Sosie indisponible", exc_info=True)
        return "unavailable", None, None


async def for_recap(deps) -> dict:
    status, block, _ = await _current(deps)
    return _answer(status, block, NOT_ENOUGH if status == "not_enough_people" else None)


async def say_hello(deps) -> str | None:
    """« Lui dire coucou » : demande d'ami anonyme, par le service de comptes. None : pas de sosie."""
    status, block, uid = await _current(deps)
    if status != "ready" or uid is None:
        return None
    if not block["can_say_hello"]:
        return block["state"]
    return await deps.accounts.sosie_hello(deps.account.supabase_uid, uid)
