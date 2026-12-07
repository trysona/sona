"""Enregistre de vraies réponses de YouTube Music (requête `search`, filtres songs/videos) et ce que le
Python (`ytmusicapi` + `resolver._candidate_from_ytmusic`) en tire. Le test Rust `ytmusic::tests` doit
parser les mêmes réponses brutes et retrouver exactement les mêmes candidats.

Usage, depuis la racine du dépôt : `.venv/Scripts/python rust/tests/gen_ytmusic_fixture.py`
Seule la partie `contents` de la réponse est gardée (le reste n'est pas lu par le parseur).
"""

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))

from ytmusicapi import YTMusic  # noqa: E402

from app.services import resolver as r  # noqa: E402

QUERIES = ["Stromae Alors on danse", "PNL Au DD", "Queen Bohemian Rhapsody", "Édith Piaf Café été", "Ibrahim Maalouf Ça ira", "xqzvbn introuvable 8472"]

yt = YTMusic()
recorded: list[dict] = []
original = YTMusic._send_request


def capture(self, endpoint, body, additionalParams=""):
    response = original(self, endpoint, body, additionalParams)
    recorded.append({"body": {k: v for k, v in body.items() if k != "context"}, "contents": response.get("contents")})
    return response


YTMusic._send_request = capture

cases = []
for query in QUERIES:
    for search_filter in ("songs", "videos"):
        start = len(recorded)
        results = yt.search(query, filter=search_filter, limit=r.SEARCH_LIMIT)
        # `search` peut rappeler l'API pour des continuations : on ne garde que la première page.
        first = recorded[start]
        candidates = [r._candidate_from_ytmusic(item) for item in results or []]
        cases.append({
            "query": query,
            "filter": search_filter,
            "request": first["body"],
            "contents": first["contents"],
            "pages": len(recorded) - start,
            "expected": [
                {"video_id": c.video_id, "title": c.title, "artist": c.artist, "album": c.album,
                 "duration": c.duration_seconds, "cover_url": c.cover_url, "is_song": c.is_song,
                 "artist_id": c.artist_id, "video_type": c.video_type}
                for c in candidates if c
            ],
        })

dest = Path(__file__).parent / "fixtures" / "ytmusic_search.json"
dest.write_text(json.dumps({"cases": cases}, ensure_ascii=False), encoding="utf-8")
print(f"{len(cases)} réponses, {dest.stat().st_size // 1024} Ko ->", dest)
for c in cases:
    print(f"  {c['filter']:6} {c['query']!r}: {len(c['expected'])} résultats, {c['pages']} page(s), params={c['request'].get('params')}")
