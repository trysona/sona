"""Génère `fixtures/alignment_cases.json` : (extrait, morceau) -> `alignment_error` calculé par le Python.

Cas : extrait pris dans le morceau avec plus ou moins de bruit, extrait plus long que le morceau (arguments
échangés), empreintes sans rapport, tailles de 5 à 400 valeurs. Graine fixe : le fichier est reproductible.
Usage, depuis la racine du dépôt : `.venv/Scripts/python rust/tests/gen_audio_fixture.py`
"""

import json
import random
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))

from app.services.audio_match import alignment_error  # noqa: E402

rng = random.Random(20261123)


def noisy(values, flips):
    out = []
    for v in values:
        for _ in range(flips):
            v ^= 1 << rng.randrange(32)
        out.append(v)
    return out


cases = []
for size, total, flips in [(5, 20, 0), (10, 60, 1), (40, 120, 2), (40, 400, 4), (60, 90, 8), (120, 400, 3), (8, 8, 0), (30, 31, 1)]:
    for _ in range(3):
        full = [rng.getrandbits(32) for _ in range(total)]
        start = rng.randrange(total - size + 1)
        excerpt = noisy(full[start:start + size], flips)
        cases.append({"excerpt": excerpt, "full": full})
for _ in range(4):  # sans rapport
    cases.append({"excerpt": [rng.getrandbits(32) for _ in range(50)], "full": [rng.getrandbits(32) for _ in range(150)]})
for _ in range(3):  # extrait plus long que le morceau : arguments échangés
    cases.append({"excerpt": [rng.getrandbits(32) for _ in range(80)], "full": [rng.getrandbits(32) for _ in range(30)]})
cases.append({"excerpt": [0xFFFFFFFF] * 10, "full": [0] * 30})  # écart maximal
cases.append({"excerpt": [7] * 10, "full": [7] * 30})  # identiques

for c in cases:
    c["error"] = alignment_error(c["excerpt"], c["full"])

dest = Path(__file__).parent / "fixtures" / "alignment_cases.json"
dest.write_text(json.dumps(cases), encoding="utf-8")
print(len(cases), "cas ->", dest, f"({dest.stat().st_size // 1024} Ko)")
