#!/usr/bin/env python3
"""Base de démonstration pour voir le Sonadump : une année d'écoutes FICTIVES (exactement 48 213 minutes).

    python scripts/seed_sonadump_demo.py --db demo.db --json demo.json

Ne touche jamais à une base existante : le fichier demandé ne doit pas exister.
`demo.json` est la réponse de /stats/recap : dans la console du site, `openSonadump(<ce JSON>)`.
"""

from __future__ import annotations

import argparse
import asyncio
import json
import random
import sys
from dataclasses import asdict
from datetime import datetime, timedelta, timezone
from pathlib import Path
from types import SimpleNamespace

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from app.db.database import Database  # noqa: E402
from app.db.repository import Repository  # noqa: E402
from app.services import recap  # noqa: E402

TOTAL_MINUTES = 48_213
NOW = datetime(2026, 12, 7, 20, 0, tzinfo=timezone.utc)
ARTISTS = [f"{a} {b}" for a in ("Nova", "Lune", "Orage", "Vitre", "Sable", "Écho", "Néon", "Brume") for b in ("Kite", "Mirage", "Club", "Atlas", "Rivière")]
WORDS = ("Minuit", "Boulevard", "Satellite", "Plein Phare", "Marée Basse", "Faux Départ", "Cuivre", "Dernier Métro", "Paravent", "Soleil Froid")
HOUR_WEIGHTS = [6, 4, 2, 1, 1, 1, 2, 4, 5, 3, 2, 2, 3, 3, 3, 3, 4, 5, 6, 6, 7, 8, 11, 12]


def play_rows(user_id: int, total_seconds: int, rng: random.Random, start: datetime, days: int):
    """Des écoutes jusqu'à `total_seconds` exactement."""
    left, seen = total_seconds, set()
    weights = [1 / (i + 1) for i in range(len(ARTISTS))]
    # Un record : neuf heures d'affilée le 14 juillet.
    marathon = datetime(2026, 7, 14, 12, 0, tzinfo=timezone.utc)
    index = 0
    while left > 0:
        if index < 162 and total_seconds > 1_000_000:
            when, seconds = marathon + timedelta(seconds=200 * index), 200
        else:
            day = start + timedelta(days=rng.randrange(days))
            when = day.replace(hour=rng.choices(range(24), HOUR_WEIGHTS)[0], minute=rng.randrange(60), second=rng.randrange(60))
            seconds = rng.randint(150, 260)
        index += 1
        seconds = left if left - seconds < 150 else seconds
        artist = rng.choices(ARTISTS, weights)[0]
        title = WORDS[min(len(WORDS) - 1, int(rng.expovariate(0.4)))]
        if (when, title, artist) in seen:
            continue
        seen.add((when, title, artist))
        left -= seconds
        yield (user_id, when.isoformat(), title, artist, seconds, seconds)


async def seed(path: Path) -> dict:
    rng = random.Random(2026)
    db = Database(path)
    await db.connect()
    repo = Repository(db)
    sql = "INSERT INTO plays (user_id, played_at, title, artist, duration_seconds, listened_seconds) VALUES (?,?,?,?,?,?)"
    start = datetime(2026, 1, 1, tzinfo=timezone.utc)
    await db.conn.executemany(sql, list(play_rows(1, TOTAL_MINUTES * 60 - 200, rng, start, 340)))
    # Une découverte que d'autres ont suivie plus tard, et assez de comptes pour les pourcentages.
    await db.conn.execute(sql, (1, "2026-02-03T21:00:00+00:00", "Premier Éclat", "Comète Pâle", 200, 200))
    for other in range(2, 14):
        await db.conn.execute(
            "INSERT INTO app_accounts (lastfm_username, status, user_id, created_at) VALUES (?, 'approved', ?, ?)",
            (f"demo{other}", other, start.isoformat()),
        )
        await db.conn.executemany(sql, list(play_rows(other, rng.randint(2_000, 60_000) * 60 // 20, rng, start, 340)))
        if other <= 7:
            await db.conn.execute(sql, (other, f"2026-0{other}-10T10:00:00+00:00", "Premier Éclat", "Comète Pâle", 200, 200))
    await db.conn.commit()
    deps = SimpleNamespace(repo=repo, accounts=None, account=None, user_id=1, deezer=None, apple=None, spotify=None)

    async def no_photos(*args, **kwargs):  # aucune requête vers l'extérieur
        return None

    recap.artist_photos.fix = no_photos
    out = await recap.compute(deps, 1, "year", 0, "Europe/Paris", now=NOW)
    for key in ("top_artists", "top_tracks", "top_albums", "discoveries"):
        out[key] = [asdict(item) for item in out[key]]
    await db.close()
    return out


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--db", required=True, type=Path, help="base à créer (ne doit pas exister)")
    parser.add_argument("--json", type=Path, help="écrit aussi la réponse du récap")
    args = parser.parse_args()
    if args.db.exists():
        sys.exit(f"{args.db} existe déjà : ce script ne remplit qu'une base neuve (jamais une base réelle).")
    out = asyncio.run(seed(args.db))
    assert out["minutes"] == TOTAL_MINUTES, out["minutes"]
    if args.json:
        args.json.write_text(json.dumps(out, ensure_ascii=False), encoding="utf-8")
    print(f"{out['plays']} ecoutes, {out['minutes']} minutes -> {args.db}")


if __name__ == "__main__":
    main()
