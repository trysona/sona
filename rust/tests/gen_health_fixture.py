"""Génère `fixtures/health_cases.json` : `stream_health` (Python) sur des scénarios d'événements datés.

Pour chaque scénario : une suite d'événements (instant, réussite, cause), des instants de contrôle et l'état
calculé à chacun, plus les messages d'alerte entre états successifs. Le test Rust `stream_health::tests` rejoue
exactement les mêmes événements.
Usage, depuis la racine du dépôt : `.venv/Scripts/python rust/tests/gen_health_fixture.py`
"""

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))

from app.services import stream_health as h  # noqa: E402

MESSAGES = [
    "ERROR: Sign in to confirm you're not a bot", "HTTP Error 403: Forbidden", "Unable to extract player response",
    "Signature solving failed", "Requested format is not available", "The read operation timed out", "Connection reset",
    "Video unavailable", "cookies are no longer valid", "Only images are available for download", "", "titre introuvable",
]
OK, KO = True, False
SCENARIOS = {
    "tout va bien": [(0, OK, None), (60, OK, None), (120, OK, None)],
    "un échec isolé": [(0, OK, None), (100, KO, "network"), (200, OK, None)],
    "deux échecs, dégradé": [(0, OK, None), (10, OK, None), (100, KO, "cookies"), (160, KO, "cookies")],
    "trois d'affilée, panne": [(0, OK, None), (100, KO, "ytdlp"), (150, KO, "ytdlp"), (200, KO, "network")],
    "pannes puis retour": [(0, KO, "cookies"), (30, KO, "cookies"), (60, KO, "cookies"), (500, OK, None), (560, OK, None), (620, OK, None), (680, OK, None)],
    "titres introuvables seuls": [(0, KO, "other"), (10, KO, "other"), (20, KO, "other"), (30, OK, None)],
    "mélange de causes": [(0, KO, "cookies"), (10, KO, "network"), (20, KO, "network"), (30, OK, None), (40, KO, "ytdlp")],
    "fenêtre de 30 min": [(0, KO, "cookies"), (60, KO, "cookies"), (120, KO, "cookies"), (2000, OK, None)],
    "sans cause": [(0, KO, None), (5, KO, None), (10, KO, None)],
}
BASE = 1_000_000.0

out = {"classify": [{"message": m, "bot_wall": b, "cause": h.classify(m, b)} for m in MESSAGES for b in (False, True)], "scenarios": []}
for name, events in SCENARIOS.items():
    h.reset()
    checkpoints = sorted({e[0] for e in events} | {e[0] + 1 for e in events} | {e[0] + 1799 for e in events} | {e[0] + 1801 for e in events} | {3000})
    for at, ok, cause in events:
        h.record(ok, cause, BASE + at)
    states, previous = [], "ok"
    for t in checkpoints:
        s = h.status(BASE + t)
        states.append({"at": t, "status": s, "alert": h.alert_for(previous, s)})
        previous = s["state"]
    out["scenarios"].append({"name": name, "events": [{"at": a, "ok": o, "cause": c} for a, o, c in events], "checks": states})

dest = Path(__file__).parent / "fixtures" / "health_cases.json"
dest.write_text(json.dumps(out, ensure_ascii=False), encoding="utf-8")
print(len(out["classify"]), "messages,", sum(len(s["checks"]) for s in out["scenarios"]), "états ->", dest)
print({st["status"]["state"] for s in out["scenarios"] for st in s["checks"]})
