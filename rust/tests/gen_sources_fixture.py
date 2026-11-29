"""Génère `fixtures/sources_cases.json` : la suite d'identifiants proposés par `resolver.iter_audio_sources` (Python)
avec des moteurs de recherche factices, pour plusieurs morceaux et scénarios. Le test Rust `sources::tests` rejoue
les mêmes moteurs factices et doit proposer exactement la même suite.

Usage, depuis la racine du dépôt : `.venv/Scripts/python rust/tests/gen_sources_fixture.py`
"""

import asyncio
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))

from app.providers.base import TrackInfo  # noqa: E402
from app.services import resolver as r  # noqa: E402


def track(source, source_id, title, artist, album=None, duration=None):
    return TrackInfo(source, source_id, title, artist, album, None, duration, None)


TRACKS = [
    track("deezer", "1", "Alors on danse", "Stromae", "Cheese", 206),
    track("deezer", "2", "Au DD", "PNL", "Deux frères", 213),
    track("spotify", "3", "Bohemian Rhapsody (Live Aid)", "Queen", None, 360),
    track("deezer", "4", "Café été", "Édith Piaf", None, 180),
    track("apple", "5", "Titre sans durée", "Artiste inconnu", None, None),
    track("soundcloud", "777", "Un titre SoundCloud", "Un artiste", None, 200),
    track("youtube", "abcdefghijk", "Un titre YouTube", "Une chaîne", None, 210),
]


def cand(cid, title, artist, duration, *, song=False, vtype=None, platform="youtube", album=None):
    url = f"https://soundcloud.com/x/{cid}" if platform == "soundcloud" else None
    return r.Candidate(video_id=cid, title=title, artist=artist, album=album, duration_seconds=duration, cover_url=None,
                       is_song=song, platform=platform, url=url, video_type=vtype)


# Résultats que renvoie chaque moteur, par morceau (indexés par rang de formulation pour YouTube Music).
def engines_for(t):
    base = t.title.split(" (")[0]
    ytm = [
        [cand("m1", t.title, t.artist, t.duration_seconds, song=True, vtype=r.AUDIO_TRACK_TYPE),
         cand("m2", f"{t.artist} - {base} (Clip officiel)", t.artist, (t.duration_seconds or 200) + 4, vtype=r.MUSIC_VIDEO_TYPE)],
        [cand("m3", base, t.artist + " Official", t.duration_seconds, song=True),
         cand("m4", f"{base} (Instrumental)", "Beats", t.duration_seconds)],
        [cand("m5", base, "Un repost", (t.duration_seconds or 200) + 1),
         cand("m6", f"{base} - remix", "DJ", (t.duration_seconds or 200) + 30)],
        [cand("m7", base, "Autre chaîne", t.duration_seconds), cand("m1", t.title, t.artist, t.duration_seconds, song=True)],
    ]
    soundcloud = [
        cand("soundcloud:11", base, t.artist, t.duration_seconds, platform="soundcloud"),
        cand("soundcloud:12", f"{base} (slowed)", "Chill", t.duration_seconds, platform="soundcloud"),
        cand("soundcloud:13", base, "Un fan", t.duration_seconds, platform="soundcloud"),
    ]
    ytdlp = [
        cand("y1", f"{t.artist} - {base}", t.artist, t.duration_seconds),
        cand("y2", base, "Quelqu'un", (t.duration_seconds or 200) + 2),
    ]
    return ytm, soundcloud, ytdlp


def dump(c):
    return {"id": c.video_id, "title": c.title, "artist": c.artist, "duration": c.duration_seconds, "is_song": c.is_song,
            "platform": c.platform, "video_type": c.video_type, "url": c.url}


def pools(t, config):
    ytm, sc, yd = engines_for(t)
    if config == "ytdlp_only":
        ytm, sc = [], []
    elif config == "empty":
        ytm, sc, yd = [], [], []
    return ytm, sc, yd


async def run(t, config, preferred, excluded):
    ytm, sc, yd = pools(t, config)
    variants = r._query_variants(t)

    def fake_ytmusic(queries):
        i = variants.index(queries[0])
        return list(ytm[i]) if i < len(ytm) else []

    r._search_ytmusic_sync = fake_ytmusic
    r._search_soundcloud_sync = lambda query: list(sc)
    r._search_ytdlp_sync = lambda query, cookies: list(yd)
    out = []
    try:
        async for c in r.iter_audio_sources(t, None, set(excluded), preferred):
            out.append(c.video_id)
    except r.ResolutionError:
        out.append("ERREUR")
    return out


async def main():
    cases = []
    for t in TRACKS:
        for config in ("complet", "ytdlp_only", "empty"):
            for name, preferred, excluded in [("simple", None, []), ("préférée", "m3", []), ("préférée SC", "soundcloud:11", []),
                                              ("exclusions", None, ["m1", "m3", "soundcloud:11"]), ("tout exclu", "m1", ["m1", "m3", "m5", "m7", "y1", "y2"])]:
                ytm, sc, yd = pools(t, config)
                cases.append({
                    "engines": {"ytmusic": [[dump(c) for c in group] for group in ytm], "soundcloud": [dump(c) for c in sc], "ytdlp": [dump(c) for c in yd]},
                    "variants": r._query_variants(t),
                    "track": {"source": t.source, "source_id": t.source_id, "title": t.title, "artist": t.artist, "album": t.album, "duration": t.duration_seconds},
                    "config": config, "scenario": name, "preferred": preferred, "excluded": excluded,
                    "offered": await run(t, config, preferred, excluded),
                })
    ytm, sc, yd = engines_for(TRACKS[0])  # structure commune ; les titres dépendent du morceau, régénérés côté Rust
    dest = Path(__file__).parent / "fixtures" / "sources_cases.json"
    dest.write_text(json.dumps({"cases": cases}, ensure_ascii=False), encoding="utf-8")
    print(len(cases), "cas ->", dest)
    from collections import Counter
    print(Counter(len(c["offered"]) for c in cases))


asyncio.run(main())
