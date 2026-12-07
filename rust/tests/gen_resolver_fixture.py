"""Génère `fixtures/resolver_cases.json` : pour chaque (morceau, candidat), la note, la raison de rejet et
le classement calculés par le **Python** (`app/services/resolver.py`). Le test Rust `resolver::tests`
doit retrouver exactement les mêmes valeurs.

Usage, depuis la racine du dépôt : `.venv/Scripts/python rust/tests/gen_resolver_fixture.py`
"""

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))

from app.providers.base import TrackInfo  # noqa: E402
from app.services import resolver as r  # noqa: E402


def track(title, artist, album=None, duration=None):
    return TrackInfo("deezer", "1", title, artist, album, None, duration, None)


TRACKS = [
    track("Alors on danse", "Stromae", "Cheese", 206),
    track("Au DD", "PNL", "Deux frères", 213),
    track("Bohemian Rhapsody (Live Aid)", "Queen", None, 360),
    track("Summer (Calvin Harris Remix)", "Calvin Harris, Rag'n'Bone Man", None, 215),
    track("Hasta la Vista", "MC Solaar", "Prose combat", 236),
    track("Café été", "Édith Piaf", None, 180),
    track("Blinding Lights (feat. X)", "The Weeknd", "After Hours", 200),
    track("Titre sans durée", "Artiste inconnu", None, None),
    track("Menace", "Santana", None, 250),
    track("Tokyo Drift", "Teriyaki Boyz", None, 0),
    track("Dernière danse", "Indila x Kendji", "Mini World", 213),
    track("Ça ira", "Ibrahim Maalouf & Sting", None, 300),
]


def cand(title, artist, duration, *, album=None, song=False, vtype=None):
    return r.Candidate(video_id=title[:8], title=title, artist=artist, album=album, duration_seconds=duration,
                       cover_url=None, is_song=song, video_type=vtype)


CANDIDATES = [
    cand("Alors on danse", "Stromae", 206, song=True, vtype=r.AUDIO_TRACK_TYPE),
    cand("Stromae - Alors On Danse (Clip officiel)", "Stromae", 210, vtype=r.MUSIC_VIDEO_TYPE),
    cand("Stromae - Alors On Danse (Instrumental)", "Beats", 206),
    cand("Alors On Danse (Featuring Erik Hassle)", "Stromae", 206, song=True),
    cand("Alors on danse - Remix", "DJ Truc", 230),
    cand("Alors on danse (Lyrics / Paroles)", "Lyrics Channel", 206),
    cand("Alors on danse", "StromaeVEVO", 207),
    cand("Alors on danse (slowed + reverb)", "Chill", 250),
    cand("Alors on danse (live)", "Stromae", 260, song=True),
    cand("Au DD", "PNL", 213, song=True, vtype=r.AUDIO_TRACK_TYPE),
    cand("PNL - Au DD (Clip Officiel)", "PNL", 216, vtype=r.MUSIC_VIDEO_TYPE),
    cand("AU DIKI - MC LAMA (PNL - AU DD version DZ)", "Parodie", 215),
    cand("PNL - Au DD (INSTRUMENTAL)", "ProdBeats", 213),
    cand("Au DD", "PNL SPAIN", 213),
    cand("Au DD", "PNL - Topic", 214, song=True),
    cand("Bohemian Rhapsody (Live Aid)", "Queen Official", 360),
    cand("Bohemian Rhapsody (Remastered 2011)", "Queen Official", 355, song=True),
    cand("Bohemian Rhapsody", "Queen", 354, song=True, vtype=r.AUDIO_TRACK_TYPE),
    cand("Summer (Calvin Harris Remix)", "Calvin Harris", 215, song=True),
    cand("Summer", "Calvin Harris", 222, song=True),
    cand("Hasta la Vista", "MC Solaar", 236, song=True),
    cand("Hasta la Vista", "Quelqu'un d'autre", 236),
    cand("Hasta la Vista - MC Solaar (Audio)", "Uploader tiers", 237),
    cand("Café été", "Édith Piaf", 180, song=True),
    cand("Cafe ete", "Edith Piaf", 181),
    cand("Édith Piaf - Café été (HD)", "Chaîne x", 182),
    cand("Blinding Lights", "The Weeknd", 200, song=True, vtype=r.AUDIO_TRACK_TYPE),
    cand("The Weeknd - Blinding Lights (Official Video)", "TheWeekndVEVO", 262, vtype=r.MUSIC_VIDEO_TYPE),
    cand("Blinding Lights (Official Audio)", "The Weeknd", 201),
    cand("Titre sans durée", "Quelqu'un", None),
    cand("Titre sans durée", "Quelqu'un", 300),
    cand("Menace - Santana", "Une chaîne", 250),
    cand("Menacesantana", "Une chaîne", 250),
    cand("Tokyo Drift", "Teriyaki Boyz", 240, song=True),
    cand("Tokyo Drift (Fast & Furious)", "Teriyaki Boyz", 0, song=True),
    cand("Dernière danse", "Indila", 213, song=True),
    cand("Dernière danse - Kendji", "Kendji Girac", 213),
    cand("Ça ira", "Ibrahim Maalouf", 300, song=True),
    cand("Ca ira (Reprise)", "Un fan", 300),
    cand("8D Audio - Ça ira", "8D Tunes", 300),
    cand("", "", None),
    cand("Alors on danse " * 6, "Stromae", 206),
    cand("ÅLORS ÖN DANSE", "Strömae", 206, song=True),
]


def label(c):
    return f"{c.title}|{c.artist}|{c.duration_seconds}"


cases = []
for t in TRACKS:
    pairs = []
    for c in CANDIDATES:
        pairs.append({
            "score": r.score_candidate(t, c),
            "reason": r.rejection_reason(t, c),
        })
    cases.append({
        "track": {"title": t.title, "artist": t.artist, "album": t.album, "duration": t.duration_seconds},
        "pairs": pairs,
        "ranked": [CANDIDATES.index(c) for c in r.rank_candidates(t, CANDIDATES)],
        "variants": r._query_variants(t),
    })

out = {
    "candidates": [
        {"title": c.title, "artist": c.artist, "album": c.album, "duration": c.duration_seconds,
         "is_song": c.is_song, "video_type": c.video_type}
        for c in CANDIDATES
    ],
    "cases": cases,
}
dest = Path(__file__).parent / "fixtures" / "resolver_cases.json"
dest.write_text(json.dumps(out, ensure_ascii=False, indent=1), encoding="utf-8")
print(f"{len(cases)} morceaux x {len(CANDIDATES)} candidats -> {dest}")
