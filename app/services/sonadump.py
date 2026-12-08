"""Sonadump : le récap de l'année (paliers de minutes, séries, heures, pionnier, titre par mois, sonotype).

Miroir : rust/src/sonadump.rs (mêmes noms de champs, mêmes règles).
Une nouvelle édition = changer RECAP_EDITION et ajouter un thème dans web/sonadump.js et SonadumpTheme (iOS).
"""

from __future__ import annotations

from collections import Counter
from datetime import date, timedelta

from app.db.repository import Play
from app.providers.base import TrackInfo
from app.providers.deezer import DeezerClient, DeezerError
from app.services.preview import complete_preview
from app.services.stats import parse_iso, seconds_of

RECAP_EDITION = {"name": "Sonadump26", "year": 2026}

# 2500 est volontairement absent : le cas de référence (48 213 min) passe de 1000 à 5000.
LADDER_SCALE = (100, 500, 1000, 5000, 10000, 20000, 30000, 40000, 50000, 75000, 100000, 150000)
LADDER_STEPS = 6
SESSION_GAP_SECONDS = 30 * 60
PIONEER_MIN_LISTENERS = 5
PIONEER_PERCENTILE_MIN_LISTENERS = 20
PERCENTILE_MIN_ACCOUNTS = 10

SONOTYPES = {
    "Le fan absolu": "Le Fan absolu",
    "L'obsessionnel": "L'Obsessionnel",
    "L'oiseau de nuit": "Le Noctambule",
    "L'explorateur": "L'Explorateur",
    "Le touche-à-tout": "Le Touche-à-tout",
    "Le lève-tôt": "Le Lève-tôt",
    "Le fidèle": "Le Fidèle",
}
# (trait, seuil, étiquette au-dessus, étiquette en dessous) : les deux sont vraies à leur place.
TAG_RULES = (
    ("nuit", 0.25, "Nocturne", "Diurne"),
    ("fidélité", 0.2, "Fidèle", "Éclectique"),
    ("découverte", 0.25, "Explorateur", "Attaché à ses repères"),
    ("variété", 0.3, "Curieux", "Habitué"),
)


def is_open(open_from: date, today: date, is_admin: bool) -> bool:
    """Le Sonadump de l'année en cours est-il consultable ?"""
    return today.year == RECAP_EDITION["year"] and (today >= open_from or is_admin)


async def preview(deezer: DeezerClient, title: str, artist: str, source: str, source_id: str) -> str | None:
    """L'extrait officiel : celui de la fiche Deezer, sinon celui du même titre cherché chez Deezer
    (mêmes contrôles artiste / titre que le résolveur). None : le Sonadump reste muet sur ce titre."""
    if source == "deezer" and source_id.isdigit():
        try:
            url = (await deezer.get_track(source_id)).preview_url
        except DeezerError:
            url = None
        if url:
            return url
    track = TrackInfo(source="stats", source_id="", title=title, artist=artist, album=None, year=None, duration_seconds=None, cover_url=None)
    return (await complete_preview(deezer, track)).preview_url


def duration_parts(minutes: int) -> dict:
    return {"days": minutes // 1440, "hours": minutes % 1440 // 60, "minutes": minutes % 60}


def duration_label(minutes: int) -> str:
    d = duration_parts(minutes)
    days, hours, mins = d["days"], d["hours"], d["minutes"]
    if not days and not hours:
        return f"{mins} min"
    parts = [f"{days} j"] if days else []
    if hours or mins:
        parts.append(f"{hours} h" + (f" {mins:02d}" if mins else ""))
    return " ".join(parts)


def phrase_for(minutes: int, final: bool) -> str:
    days = minutes / 1440
    label = duration_label(minutes)
    if final:
        if days >= 30:
            return f"{label}. T’es pas normal."
        if days >= 20:
            return f"{label}. Quelle année, respect."
        if days >= 6:
            return f"{label}. La musique ne t’a pas quitté."
        if days >= 1:
            return f"{label}. Une belle année en musique."
        return f"{label} de son. Chaque minute compte."
    for threshold, text in (
        (60, "Plus de deux mois non-stop."),
        (30, "Plus d’un mois non-stop."),
        (27, "Presque un mois non-stop !"),
        (20, "Là, c’est plus un hobby."),
        (13, "Deux semaines, 24 h sur 24."),
        (7, "Plus d’une semaine sans couper."),
        (6, "Presque une semaine sans couper."),
        (3, "Un long week-end entier."),
    ):
        if days >= threshold:
            return f"{label}. {text}"
    if days >= 1:
        return "Un jour entier de musique."
    return f"{label} de son. Ça commence."


def minutes_ladder(total: int) -> list[dict]:
    values = [v for v in LADDER_SCALE if v < total][-LADDER_STEPS:] if total >= 100 else []
    values.append(total)
    # Les effets montent avec le rang, plafonnés pour les petites années.
    cap = min(1.0, max(0.35, total / 40000))
    return [
        {
            "minutes": v,
            "duration": duration_parts(v),
            "label": duration_label(v),
            "phrase": phrase_for(v, i == len(values) - 1),
            "intensity": round((i + 1) / len(values) * cap, 3),
        }
        for i, v in enumerate(values)
    ]


def _local(plays: list[Play], tz) -> list:
    return [(parse_iso(p.played_at).astimezone(tz), p) for p in plays]


def daily_minutes(plays: list[Play], tz, first: date, last: date) -> list[dict]:
    seconds: Counter = Counter()
    for moment, p in _local(plays, tz):
        seconds[moment.date()] += seconds_of(p)
    out, day = [], first
    while day <= last:
        out.append({"date": day.isoformat(), "minutes": seconds[day] // 60})
        day += timedelta(days=1)
    return out


def longest_streak(plays: list[Play], tz) -> dict:
    days = sorted({moment.date() for moment, _ in _local(plays, tz)})
    best = (0, None, None)
    start = previous = None
    for day in days:
        if previous is None or (day - previous).days != 1:
            start = day
        previous = day
        length = (day - start).days + 1
        if length > best[0]:
            best = (length, start, day)
    return {"days": best[0], "start": best[1] and best[1].isoformat(), "end": best[2] and best[2].isoformat()}


def hour_histogram(plays: list[Play], tz) -> list[int]:
    seconds = [0] * 24
    for moment, p in _local(plays, tz):
        seconds[moment.hour] += seconds_of(p)
    return [s // 60 for s in seconds]


def longest_session(plays: list[Play], tz) -> dict | None:
    """Plus longue suite d'écoutes espacées de moins de 30 minutes (au temps réellement écouté)."""
    best_seconds, best_start = 0, None
    seconds, start, previous = 0, None, None
    for moment, p in sorted(_local(plays, tz), key=lambda row: row[0]):
        if previous is None or (moment - previous).total_seconds() >= SESSION_GAP_SECONDS:
            seconds, start = 0, moment
        previous = moment
        seconds += seconds_of(p)
        if seconds > best_seconds:
            best_seconds, best_start = seconds, start
    if best_start is None:
        return None
    return {"minutes": best_seconds // 60, "date": best_start.date().isoformat()}


def monthly_tracks(plays: list[Play], tz) -> list[dict]:
    months: dict[int, dict] = {}
    for moment, p in _local(plays, tz):
        key = (p.title.casefold(), p.artist.casefold())
        entry = months.setdefault(moment.month, {}).setdefault(key, [0, 0, p, None])
        entry[0] += 1
        entry[1] += seconds_of(p)
        entry[2] = p
        entry[3] = p.cover_url or entry[3]
    out = []
    for month in sorted(months):
        # max() garde le premier rencontré à égalité.
        count, _, play, cover = max(months[month].values(), key=lambda e: (e[0], e[1]))
        out.append({"month": month, "title": play.title, "artist": play.artist, "cover_url": cover, "plays": count})
    return out


def sonotype(personality: dict | None) -> dict | None:
    if not personality:
        return None
    traits = personality["traits"]
    above = [high for key, limit, high, _ in TAG_RULES if traits[key] >= limit]
    below = [low for key, limit, _, low in TAG_RULES if traits[key] < limit]
    tags = above[:3] if len(above) >= 2 else (above + below)[:2]
    return {
        "name": SONOTYPES[personality["title"]],
        "description": personality["description"],
        "traits": traits,
        "tags": tags,
    }


def sql_lower(text: str) -> str:
    """Comme lower() de SQLite : seules les lettres ASCII changent."""
    return "".join(c.lower() if c.isascii() else c for c in text)


def best_pioneer(user_id: int, mine: dict[str, str], others: dict[str, dict[int, str]], names: dict[str, str]):
    """`mine` : artiste découvert → ma première écoute ; `others` : artiste → {compte: première écoute}."""
    best = None
    for artist, first in sorted(mine.items()):
        listeners = {u: f for u, f in others.get(artist, {}).items() if u != user_id}
        total = len(listeners) + 1
        if total < PIONEER_MIN_LISTENERS or artist not in names:
            continue
        rank = 1 + sum(1 for f in listeners.values() if f < first)
        if rank > 1 and rank * 4 > total:  # « bien avant les autres » doit rester vrai
            continue
        key = (rank / total, -total)
        if best is None or key < best[0]:
            best = (key, {"artist": names[artist], "rank": rank, "listeners_now": total, "first_play": first})
    if best is None:
        return None, None
    pioneer = best[1]
    percentile = None
    if pioneer["listeners_now"] >= PIONEER_PERCENTILE_MIN_LISTENERS:
        percentile = -(-100 * pioneer["rank"] // pioneer["listeners_now"])
    return pioneer, percentile


def listeners_percentile(user_id: int, seconds_by_user: dict[int, int]) -> int | None:
    """« Plus que Z % des auditeurs » : part des comptes actifs de la période qui ont écouté moins."""
    mine = seconds_by_user.get(user_id, 0)
    if len(seconds_by_user) < PERCENTILE_MIN_ACCOUNTS:
        return None
    below = sum(1 for u, s in seconds_by_user.items() if u != user_id and s < mine)
    return (100 * below // len(seconds_by_user)) or None


async def build(deps, user_id: int, plays: list[Play], tz, first_day: date, last_day: date,
                start: str, end: str, minutes: int, personality: dict | None) -> dict:
    from app.services import sosie

    first_by_artist = await deps.repo.plays_first_by_artist(user_id)
    discovered = {k: f for k, f in first_by_artist.items() if start <= f < end}
    names = {sql_lower(p.artist): p.artist for p in plays}
    others = await deps.repo.artist_first_plays(sorted(discovered), user_id)
    pioneer, percentile = best_pioneer(user_id, discovered, others, names)
    histogram = hour_histogram(plays, tz)
    days = max(1, (last_day - first_day).days + 1)
    return {
        "name": RECAP_EDITION["name"],
        "year": RECAP_EDITION["year"],
        "minutes_ladder": minutes_ladder(minutes),
        "minutes_per_day": minutes // days,
        "listeners_percentile": listeners_percentile(user_id, await deps.repo.listening_seconds_by_user(start, end)),
        "daily_minutes": daily_minutes(plays, tz, first_day, last_day),
        "streak": longest_streak(plays, tz),
        "hour_histogram": histogram,
        "top_hour": max(range(24), key=lambda h: histogram[h]) if plays else None,
        "longest_session": longest_session(plays, tz),
        "discovered_count": len(discovered),
        "pioneer": pioneer,
        "pioneer_percentile": percentile,
        "monthly_tracks": monthly_tracks(plays, tz),
        "sonotype": sonotype(personality),
        **await sosie.for_recap(deps),
    }
