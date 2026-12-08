"""Jeu d'essai de parité Sonadump : les attentes sont calculées par le code Python.

    python rust/tests/gen_sonadump_fixture.py
"""

from __future__ import annotations

import json
import sys
from dataclasses import asdict
from datetime import date, datetime, timedelta, timezone
from pathlib import Path
from zoneinfo import ZoneInfo

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))

from app.db.repository import Play  # noqa: E402
from app.services import recap, sonadump, sosie  # noqa: E402

PARIS = ZoneInfo("Europe/Paris")

plays = []
moment = datetime(2026, 1, 1, 23, 30, tzinfo=timezone.utc)
for i in range(240):
    # Des séries, des trous, des nuits, et quelques égalités.
    moment += timedelta(minutes=(3, 4, 29, 31, 5, 600, 3, 2880)[i % 8])
    plays.append(Play(
        played_at=moment.isoformat(), title=f"Titre {i % 13}", artist=("Ziak", "Gazo", "Étoile", "Nuit Blanche")[i % 4 if i % 9 else 0],
        album=None, cover_url=f"https://x/{i}.jpg" if i % 5 else None, duration_seconds=180 + i % 40,
        listened_seconds=None if i % 7 == 0 else 100 + i % 90, lat=45.76 + (i % 3) / 100, lon=4.84,
    ))
plays = [p for p in plays if p.played_at < "2026-04-01"]

mine = {"neuf": "2026-02-01", "vieux": "2026-03-01", "seul": "2026-01-01"}
others = {
    "neuf": {u: f"2026-02-{u:02d}" for u in range(2, 25)},
    "vieux": {u: "2026-01-01" for u in range(2, 8)},
}
names = {"neuf": "Neuf", "vieux": "Vieux", "seul": "Seul"}

profile = recap.personality(plays, 3, PARIS)
data = {
    "plays": [asdict(p) for p in plays],
    "pioneer": {"mine": mine, "others": others, "names": names},
    "expected": {
        "ladders": {str(t): sonadump.minutes_ladder(t) for t in (0, 42, 101, 1500, 9000, 48213, 200000)},
        "daily_minutes": sonadump.daily_minutes(plays, PARIS, date(2026, 1, 1), date(2026, 3, 31)),
        "streak": sonadump.longest_streak(plays, PARIS),
        "hour_histogram": sonadump.hour_histogram(plays, PARIS),
        "longest_session": sonadump.longest_session(plays, PARIS),
        "monthly_tracks": sonadump.monthly_tracks(plays, PARIS),
        "sonotype": sonadump.sonotype(profile),
        "location": list(sosie.location(plays)),
        "pioneer": list(sonadump.best_pioneer(1, mine, others, names)),
    },
}
out = Path(__file__).parent / "fixtures" / "sonadump_cases.json"
out.write_text(json.dumps(data, ensure_ascii=False, separators=(",", ":")), encoding="utf-8", newline="\n")
print(len(plays), "écoutes ->", out.name)
