"""Clips vidéo : choix du clip, calage sur le morceau, routes (`/tracks/…/clip`,
`/stream/…/clip.mp4`). Aucun appel réseau : recherche, extraction et relais sont remplacés."""

from __future__ import annotations

import asyncio
import json
import time
from datetime import datetime, timezone
from pathlib import Path

import httpx
import pytest
from fastapi.testclient import TestClient

from app.api.routers import clips as clips_router
from app.api.routers import stream
from app.providers.base import TrackInfo
from app.services import clip_mix, clips
from app.services.live_stream import LiveSource
from app.services.resolver import AUDIO_TRACK_TYPE, MUSIC_VIDEO_TYPE, Candidate

AUTH = {"Authorization": "Bearer test-token"}
REAL_PREPARE = clips_router._prepare
REAL_START_MIX = clips_router._start_mix
TRACK = TrackInfo("deezer", "77", "7/7", "PLK", "2069", None, 156, None)


def cand(video_id, title, *, video_type=MUSIC_VIDEO_TYPE, duration=160, artist="PLK"):
    return Candidate(
        video_id=video_id, title=title, artist=artist, album=None, duration_seconds=duration,
        cover_url=None, is_song=False, video_type=video_type,
    )


def ranked(*candidates, excluded=frozenset(), track=TRACK):
    return [c.video_id for c in clips.rank_clips(track, list(candidates), excluded)]


# -- Choix du clip -----------------------------------------------------------------


def test_official_clip_is_kept():
    assert ranked(cand("omv", "PLK - 7/7 (Clip officiel)")) == ["omv"]


def test_clip_can_be_longer_than_the_track_by_an_intro():
    assert ranked(cand("intro", "PLK - 7/7 (Clip officiel)", duration=156 + 70)) == ["intro"]


def test_official_clip_cut_on_the_single_edit_is_kept():
    # Michael Jackson : clip de 4 min pour un morceau d'album de 6 min.
    track = TrackInfo("deezer", "1", "Don't Stop 'Til You Get Enough", "Michael Jackson", "Off the Wall", None, 363, None)
    clip = cand("mj", "Don't Stop 'Til You Get Enough (Official Video)", duration=245, artist="Michael Jackson")
    assert ranked(clip, track=track) == ["mj"]
    # … mais pas un extrait d'une minute
    assert ranked(cand("bit", "Don't Stop 'Til You Get Enough (Official Video)", duration=60, artist="Michael Jackson"), track=track) == []


def test_clip_far_longer_or_shorter_is_refused():
    assert ranked(cand("long", "PLK - 7/7 (Clip officiel)", duration=156 + 400)) == []
    assert ranked(cand("teaser", "PLK - 7/7 (Teaser)", duration=40)) == []


@pytest.mark.parametrize(
    "title",
    [
        "PLK - 7/7 (Live)",
        "PLK - 7/7 (Remix)",
        "PLK - 7/7 (Instrumental)",
        "PLK - 7/7 (Acoustic)",
        "PLK - 7/7 (Lyrics Video)",
        "PLK - 7/7 (Paroles)",
        "PLK - 7/7 (Official Audio)",
        "PLK - 7/7 (Making of)",
    ],
)
def test_other_versions_and_static_videos_are_never_clips(title):
    assert ranked(cand("x", title)) == []


def test_audio_track_is_not_a_clip():
    assert ranked(cand("atv", "7/7", video_type=AUDIO_TRACK_TYPE)) == []


def test_other_artist_with_same_title_is_refused():
    assert ranked(cand("other", "Orelsan - 7/7 (Clip officiel)", artist="Orelsan")) == []


def test_fan_upload_is_refused_but_the_artist_channel_is_not():
    fan = cand("fan", "PLK - 7/7 (Clip officiel)", video_type="MUSIC_VIDEO_TYPE_UGC", artist="Fan de PLK")
    official = cand("chan", "PLK - 7/7 (Clip officiel)", video_type="MUSIC_VIDEO_TYPE_UGC", artist="PLK")
    assert clips.clip_rejection(TRACK, fan) == "chaîne non officielle"
    assert ranked(fan, official) == ["chan"]


def test_visualizer_only_when_there_is_no_real_clip():
    visualizer = cand("viz", "PLK - 7/7 (Visualizer)")
    clip = cand("clip", "PLK - 7/7 (Clip officiel)")
    assert clips.clip_kind(visualizer) == clips.KIND_VISUALIZER
    assert ranked(visualizer) == ["viz"]
    assert ranked(visualizer, clip) == ["clip", "viz"]


def test_excluded_clips_are_never_offered_again():
    assert ranked(cand("a", "PLK - 7/7 (Clip officiel)"), cand("b", "PLK - 7/7 (Clip officiel)", duration=158),
                  excluded={"a"}) == ["b"]


def test_official_video_type_wins_over_a_look_alike():
    plain = cand("plain", "PLK - 7/7", video_type="MUSIC_VIDEO_TYPE_UGC", duration=157)
    official = cand("omv", "PLK - 7/7", duration=170)
    assert ranked(plain, official)[0] == "omv"


def test_find_clip_stops_at_the_first_official_result(monkeypatch):
    queries = []

    def search(batch):
        queries.extend(batch)
        return [cand("omv", "PLK - 7/7 (Clip officiel)")]

    monkeypatch.setattr(clips, "_search_videos_sync", search)
    found = asyncio.run(clips.find_clip(TRACK))
    assert found is not None and (found.video_id, found.kind) == ("omv", "clip")
    assert len(queries) == 1  # pas de recherche de plus


def test_find_clip_answers_none_when_nothing_matches(monkeypatch):
    monkeypatch.setattr(clips, "_search_videos_sync", lambda batch: [cand("live", "PLK - 7/7 (Live)")])
    assert asyncio.run(clips.find_clip(TRACK)) is None


def test_find_clip_explains_a_missing_clip(monkeypatch):
    monkeypatch.setattr(clips, "_search_videos_sync", lambda batch: [cand("live", "PLK - 7/7 (Live)")])
    notes: list[str] = []
    assert asyncio.run(clips.find_clip(TRACK, notes=notes)) is None
    assert notes[0].startswith("1 résultats vus")
    assert any("PLK - 7/7 (Live)" in n and "dérivée" in n for n in notes)


def test_a_failed_search_is_not_a_missing_clip(monkeypatch):
    def boom(batch):
        raise clips.SearchFailed("ConnectionError: réseau coupé")

    monkeypatch.setattr(clips, "_search_videos_sync", boom)
    with pytest.raises(clips.SearchFailed):
        asyncio.run(clips.find_clip(TRACK))


def test_search_videos_raises_only_when_every_query_failed(monkeypatch):
    class Yt:
        def __init__(self):
            self.n = 0

        def search(self, query, filter, limit):
            self.n += 1
            if self.n == 1:
                raise RuntimeError("429")
            return [{"videoId": "omv", "title": "PLK - 7/7", "artists": [{"name": "PLK", "id": "a"}], "videoType": "MUSIC_VIDEO_TYPE_OMV"}]

    monkeypatch.setattr(clips, "_ytmusic", lambda: Yt())
    assert [c.video_id for c in clips._search_videos_sync(["a", "b"])] == ["omv"]

    class Down:
        def search(self, *args, **kwargs):
            raise RuntimeError("réseau coupé")

    monkeypatch.setattr(clips, "_ytmusic", lambda: Down())
    with pytest.raises(clips.SearchFailed):
        clips._search_videos_sync(["a", "b"])


# -- Routes ------------------------------------------------------------------------


@pytest.fixture
def client(tmp_path: Path, monkeypatch):
    monkeypatch.setenv("API_TOKEN", "test-token")
    monkeypatch.setenv("ALLOWED_USER_IDS", "")
    monkeypatch.setenv("BOT_TOKEN", "")
    monkeypatch.setenv("DATABASE_PATH", str(tmp_path / "sona.db"))
    monkeypatch.setenv("BACKUP_DIR", str(tmp_path / "backups"))
    monkeypatch.setenv("CLIPS_CACHE_DIR", str(tmp_path / "clips"))
    clips_router.reset()

    async def track_for(deps, source, source_id):
        return TrackInfo(source, source_id, "7/7", "PLK", "2069", None, 156, None)

    monkeypatch.setattr(stream, "_track_for", track_for)
    # Pas de préparation en tâche de fond : les tests posent leurs faux flux après la demande d'info
    # (la préparation a ses propres tests, plus bas).
    monkeypatch.setattr(clips_router, "_prepare", lambda *args: None)
    monkeypatch.setattr(clips_router, "_start_mix", lambda *args: None)

    import app.api.main as main_module

    with TestClient(main_module.app) as test_client:
        yield test_client
    clips_router.reset()


def found_clip(monkeypatch, *, video_id="omv", calls=None):
    async def find(track, excluded=frozenset(), notes=None):
        if calls is not None:
            calls.append(set(excluded))
        if video_id in excluded:
            return None
        return clips.ClipRef(video_id, "PLK - 7/7 (Clip officiel)", "PLK", 160, "clip")

    monkeypatch.setattr(clips, "find_clip", find)


def test_clip_is_found_and_remembered(client, monkeypatch):
    calls = []
    found_clip(monkeypatch, calls=calls)
    first = client.get("/tracks/deezer/77/clip", headers=AUTH)
    assert first.status_code == 200
    assert first.json() == {
        "available": True, "video_id": "omv", "title": "PLK - 7/7 (Clip officiel)", "channel": "PLK", "kind": "clip",
        "duration_seconds": 160, "video_path": "/stream/deezer/77/clip.mp4", "audio_path": "/stream/deezer/77/clip-audio",
    }
    assert client.get("/tracks/deezer/77/clip", headers=AUTH).json()["video_id"] == "omv"
    assert len(calls) == 1  # retenu en base : une seule recherche


def test_the_app_can_ask_for_the_alignment_without_listening_to_the_clip(client, monkeypatch):
    """L'iPhone montre l'image sur la musique : il ne demande jamais le son du clip, seul déclencheur du calage avant."""
    found_clip(monkeypatch)
    started = []
    monkeypatch.setattr(clips_router, "_start_mix", lambda deps, *args: started.append(args))
    client.get("/tracks/deezer/77/clip", headers=AUTH)
    assert started == []
    client.get("/tracks/deezer/77/clip", headers=AUTH, params={"mix": "1", "q": "standard"})
    assert started == [("deezer", "77", "omv", "standard")]


def test_no_clip_is_remembered_without_searching_again(client, monkeypatch):
    calls = []
    found_clip(monkeypatch, video_id="rien", calls=calls)

    async def none(track, excluded=frozenset(), notes=None):
        calls.append(excluded)

    monkeypatch.setattr(clips, "find_clip", none)
    assert client.get("/tracks/deezer/5/clip", headers=AUTH).json() == {"available": False, "reason": "not_found", "notes": []}
    assert client.get("/tracks/deezer/5/clip", headers=AUTH).json() == {"available": False, "reason": "not_found", "notes": []}
    assert len(calls) == 1


def test_own_files_and_unknown_sources_have_no_clip(client, monkeypatch):
    found_clip(monkeypatch)
    for source in ("local", "upload", "exclusive", "cd", "mystere"):
        got = client.get(f"/tracks/{source}/1/clip", headers=AUTH, params={"title": "Prohibé", "artist": "PNL"}).json()
        assert got == {"available": False}


def test_the_clip_is_prepared_in_the_background_when_it_is_announced(client, monkeypatch):
    """L'extraction (plusieurs secondes) se fait dès que l'app apprend qu'il y a un clip, pas quand elle demande l'image."""
    import time

    monkeypatch.setattr(clips_router, "_prepare", REAL_PREPARE)
    found_clip(monkeypatch)
    resolved = []

    async def resolve(video_id, cookies_file, height=1080):
        resolved.append((video_id, height))
        return LiveSource(url="https://rr1.googlevideo.test/clip", headers={}, content_type="video/mp4"), None

    monkeypatch.setattr(clips, "resolve_clip", resolve)
    relay(monkeypatch, lambda request: httpx.Response(200, content=b"VIDEO", headers={"Content-Length": "5"}))
    client.get("/tracks/deezer/77/clip", headers=AUTH, params={"h": 720})
    for _ in range(50):
        if resolved:
            break
        time.sleep(0.05)
    assert resolved == [("omv", 720)]  # extrait avant toute demande d'image
    assert client.get("/stream/deezer/77/clip.mp4", headers=AUTH, params={"h": 720}).content == b"VIDEO"
    assert resolved == [("omv", 720)]  # et l'image n'a pas relancé d'extraction


def test_refused_relay_keeps_the_requested_4k_height_including_preload(client, monkeypatch):
    import time

    monkeypatch.setattr(clips_router, "_prepare", REAL_PREPARE)
    found_clip(monkeypatch)
    clips_router._direct_broken["omv"] = time.monotonic() + 600
    downloads = []

    async def download(video_id, kind, height, directory, cookies_file):
        downloads.append((kind, height))
        directory.mkdir(parents=True, exist_ok=True)
        path = directory / (clips.file_stem(video_id, kind, height) + (".m4a" if kind == "audio" else ".mp4"))
        path.write_bytes(b"0123456789")
        return path

    monkeypatch.setattr(clips, "download_clip_file", download)
    client.get("/tracks/deezer/77/clip", headers=AUTH, params={"h": 2160})
    for _ in range(50):
        if len(downloads) == 2:
            break
        time.sleep(0.05)
    assert downloads == [("audio", 2160), ("video", 2160)]
    assert client.get("/stream/deezer/77/clip.mp4?h=2160", headers=AUTH).status_code == 200
    assert len(downloads) == 2
    assert client.get("/stream/deezer/77/clip.mp4?h=1440", headers=AUTH).status_code == 200
    assert downloads[-1] == ("video", 1440)


def test_clip_routes_need_the_token(client):
    assert client.get("/tracks/deezer/77/clip").status_code in (401, 403)
    assert client.get("/stream/deezer/77/clip.mp4").status_code in (401, 403)


def test_clip_video_accepts_the_token_in_the_address(client, monkeypatch):
    """Une balise <video> n'envoie pas d'en-tête : le jeton passe dans l'adresse, comme pour l'audio."""
    found_clip(monkeypatch)
    client.get("/tracks/deezer/77/clip", headers=AUTH)

    async def resolve(video_id, cookies_file, height=1080):
        return LiveSource(url="https://rr1.googlevideo.test/clip", headers={}, content_type="video/mp4"), None

    monkeypatch.setattr(clips, "resolve_clip", resolve)
    relay(monkeypatch, lambda request: httpx.Response(200, content=b"VIDEO", headers={"Content-Length": "5"}))
    assert client.get("/stream/deezer/77/clip.mp4", params={"token": "test-token"}).content == b"VIDEO"
    assert client.get("/stream/deezer/77/clip.mp4", params={"token": "mauvais"}).status_code in (401, 403)


def relay(monkeypatch, handler):
    monkeypatch.setattr(stream, "_proxy_client", httpx.AsyncClient(transport=httpx.MockTransport(handler)))


def test_clip_video_is_relayed_with_ranges(client, monkeypatch):
    found_clip(monkeypatch)
    client.get("/tracks/deezer/77/clip", headers=AUTH)
    resolved = []

    async def resolve(video_id, cookies_file, height=1080):
        resolved.append((video_id, height))
        return LiveSource(url="https://rr1.googlevideo.test/clip", headers={"User-Agent": "yt"}, content_type="video/mp4"), None

    def upstream(request):
        assert request.headers["range"] == "bytes=0-3"
        return httpx.Response(206, content=b"MP4!", headers={"Content-Range": "bytes 0-3/9000", "Content-Length": "4"})

    monkeypatch.setattr(clips, "resolve_clip", resolve)
    relay(monkeypatch, upstream)
    got = client.get("/stream/deezer/77/clip.mp4", headers={**AUTH, "Range": "bytes=0-3"})
    assert got.status_code == 206 and got.content == b"MP4!"
    assert got.headers["content-type"] == "video/mp4" and got.headers["content-range"] == "bytes 0-3/9000"
    # La seconde requête Range d'une même lecture ne relance pas l'extraction.
    client.get("/stream/deezer/77/clip.mp4", headers={**AUTH, "Range": "bytes=0-3"})
    assert resolved == [("omv", 1080)]


def test_expired_clip_address_is_replaced_once(client, monkeypatch):
    found_clip(monkeypatch)
    client.get("/tracks/deezer/77/clip", headers=AUTH)
    addresses = iter(["https://rr1.googlevideo.test/old", "https://rr1.googlevideo.test/new"])

    async def resolve(video_id, cookies_file, height=1080):
        return LiveSource(url=next(addresses), headers={}, content_type="video/mp4"), None

    def upstream(request):
        if request.url.path.endswith("/old"):
            return httpx.Response(403)
        return httpx.Response(200, content=b"VIDEO", headers={"Content-Length": "5"})

    monkeypatch.setattr(clips, "resolve_clip", resolve)
    relay(monkeypatch, upstream)
    got = client.get("/stream/deezer/77/clip.mp4", headers=AUTH, params={"h": 480})
    assert got.status_code == 200 and got.content == b"VIDEO"


def test_clip_stream_errors_are_explicit(client, monkeypatch):
    assert client.get("/stream/deezer/77/clip.mp4", headers=AUTH).status_code == 404  # pas de clip retenu
    found_clip(monkeypatch)
    client.get("/tracks/deezer/77/clip", headers=AUTH)
    assert client.get("/stream/deezer/77/clip.mp4", headers=AUTH, params={"h": 999}).status_code == 400

    async def nothing(video_id, cookies_file, height=1080):
        return None, None

    monkeypatch.setattr(clips, "resolve_clip", nothing)
    assert client.get("/stream/deezer/77/clip.mp4", headers=AUTH).status_code == 502


def test_wrong_clip_is_dropped_for_good_and_another_is_searched(client, monkeypatch):
    calls = []
    answers = iter([
        clips.ClipRef("mauvais", "PLK - 7/7 (Clip)", "PLK", 160, "clip"),
        clips.ClipRef("bon", "PLK - 7/7 (Clip officiel)", "PLK", 158, "clip"),
    ])

    async def find(track, excluded=frozenset(), notes=None):
        calls.append(set(excluded))
        return next(answers)

    monkeypatch.setattr(clips, "find_clip", find)
    assert client.get("/tracks/deezer/77/clip", headers=AUTH).json()["video_id"] == "mauvais"
    after = client.post("/tracks/deezer/77/clip/wrong", headers=AUTH)
    assert after.status_code == 200 and after.json()["video_id"] == "bon"
    assert calls == [set(), {"mauvais"}]
    assert client.get("/tracks/deezer/77/clip", headers=AUTH).json()["video_id"] == "bon"


def test_wrong_clip_with_no_alternative_says_so(client, monkeypatch):
    found_clip(monkeypatch)
    assert client.get("/tracks/deezer/77/clip", headers=AUTH).json()["available"] is True
    assert client.post("/tracks/deezer/77/clip/wrong", headers=AUTH).json() == {"available": False, "reason": "not_found", "notes": []}


def test_missing_clip_says_why_and_a_failed_search_is_retried_soon(client, monkeypatch):
    found_clip(monkeypatch, video_id="rien")
    state = {"fail": True}

    async def find(track, excluded=frozenset(), notes=None):
        if state["fail"]:
            raise clips.SearchFailed("ConnectionError: coupé")
        notes.append("2 résultats vus")

    monkeypatch.setattr(clips, "find_clip", find)
    first = client.get("/tracks/deezer/8/clip", headers=AUTH).json()
    assert first == {"available": False, "reason": "search_failed", "notes": ["ConnectionError: coupé"]}
    # Panne passagère : pas mémorisée pour des heures, on réessaie dès la minute suivante.
    state["fail"] = False
    clips_router._misses.clear()
    assert client.get("/tracks/deezer/8/clip", headers=AUTH).json() == {"available": False, "reason": "not_found", "notes": ["2 résultats vus"]}


def test_clip_sound_is_relayed_with_ranges_and_needs_the_token(client, monkeypatch):
    found_clip(monkeypatch)
    client.get("/tracks/deezer/77/clip", headers=AUTH)
    resolved = []

    async def resolve(video_id, cookies_file, height=1080):
        resolved.append((video_id, height))
        return None, LiveSource(url="https://rr1.googlevideo.test/sound", headers={"User-Agent": "yt"}, content_type="audio/mp4")

    def upstream(request):
        assert request.headers["range"] == "bytes=0-3"
        return httpx.Response(206, content=b"M4A!", headers={"Content-Range": "bytes 0-3/5000", "Content-Length": "4"})

    monkeypatch.setattr(clips, "resolve_clip", resolve)
    relay(monkeypatch, upstream)
    got = client.get("/stream/deezer/77/clip-audio", params={"token": "test-token"}, headers={"Range": "bytes=0-3"})
    assert got.status_code == 206 and got.content == b"M4A!" and got.headers["content-type"] == "audio/mp4"
    assert client.get("/stream/deezer/77/clip-audio", headers={"Range": "bytes=0-3"}, params={"token": "mauvais"}).status_code in (401, 403)
    client.get("/stream/deezer/77/clip-audio", headers={**AUTH, "Range": "bytes=0-3"})
    assert resolved == [("omv", 1080)]  # l'adresse est gardée d'une requête Range à l'autre


def test_clip_sound_errors_are_explicit(client, monkeypatch):
    assert client.get("/stream/deezer/77/clip-audio", headers=AUTH).status_code == 404  # pas de clip retenu
    found_clip(monkeypatch)
    client.get("/tracks/deezer/77/clip", headers=AUTH)
    assert client.get("/stream/deezer/77/clip-audio", headers=AUTH, params={"h": 999}).status_code == 400

    async def image_only(video_id, cookies_file, height=1080):
        return LiveSource(url="https://rr1.googlevideo.test/image", headers={}, content_type="video/mp4"), None

    async def no_download(video_id, kind, height, directory, cookies_file):
        return None

    monkeypatch.setattr(clips, "resolve_clip", image_only)
    monkeypatch.setattr(clips, "download_clip_file", no_download)
    assert client.get("/stream/deezer/77/clip-audio", headers=AUTH).status_code == 502  # pas de piste son, rien à télécharger


def test_image_and_sound_come_from_a_single_extraction(client, monkeypatch):
    found_clip(monkeypatch)
    client.get("/tracks/deezer/77/clip", headers=AUTH)
    extractions = []

    async def resolve(video_id, cookies_file, height=1080):
        extractions.append(height)
        return (
            LiveSource(url="https://rr1.googlevideo.test/image", headers={}, content_type="video/mp4"),
            LiveSource(url="https://rr1.googlevideo.test/sound", headers={}, content_type="audio/mp4"),
        )

    monkeypatch.setattr(clips, "resolve_clip", resolve)
    relay(monkeypatch, lambda request: httpx.Response(200, content=request.url.path.encode(), headers={"Content-Length": str(len(request.url.path))}))
    assert client.get("/stream/deezer/77/clip.mp4", headers=AUTH).content == b"/image"
    assert client.get("/stream/deezer/77/clip-audio", headers=AUTH).content == b"/sound"
    assert extractions == [1080]


def test_clip_extraction_asks_for_image_and_sound_together(monkeypatch):
    asked = []

    def extract(video_id, selector, cookies_file, height):
        asked.append(selector)
        return {
            "requested_formats": [
                {"url": "https://rr1.googlevideo.test/v", "ext": "mp4", "vcodec": "avc1.640028", "acodec": "none", "http_headers": {"User-Agent": "yt", "Accept-Encoding": "gzip"}},
                {"url": "https://rr1.googlevideo.test/a", "ext": "m4a", "vcodec": "none", "acodec": "mp4a.40.2", "http_headers": {"User-Agent": "yt"}},
            ],
            "http_headers": {"User-Agent": "yt"},
        }

    monkeypatch.setattr(clips, "_extract_info_sync", extract)
    image, sound = asyncio.run(clips.resolve_clip("omv", None))
    assert image is not None and image.content_type == "video/mp4" and image.url.endswith("/v") and image.headers == {"User-Agent": "yt"}
    assert sound is not None and sound.content_type == "audio/mp4" and sound.url.endswith("/a")
    assert "height<=1080" in asked[0] and "avc1" in asked[0] and "ba[ext=m4a]" in asked[0]  # le meilleur, lisible partout


def test_clip_extraction_falls_back_to_a_muxed_file_without_sound_track(monkeypatch):
    monkeypatch.setattr(
        clips, "_extract_info_sync",
        lambda *args: {"url": "https://rr1.googlevideo.test/18", "ext": "mp4", "vcodec": "avc1", "acodec": "mp4a", "http_headers": {}},
    )
    image, sound = asyncio.run(clips.resolve_clip("omv", None, 360))
    assert image is not None and image.url.endswith("/18") and sound is None
    monkeypatch.setattr(clips, "_extract_info_sync", lambda *args: None)
    assert asyncio.run(clips.resolve_clip("omv", None)) == (None, None)


def refuse_everything(monkeypatch):
    """YouTube refuse le relais direct (adresses refusées) : tout passe par le téléchargement."""
    async def resolve(video_id, cookies_file, height=1080):
        return (
            LiveSource(url="https://rr1.googlevideo.test/image", headers={}, content_type="video/mp4"),
            LiveSource(url="https://rr1.googlevideo.test/sound", headers={}, content_type="audio/mp4"),
        )

    monkeypatch.setattr(clips, "resolve_clip", resolve)
    relay(monkeypatch, lambda request: httpx.Response(403))


def test_refused_relay_falls_back_to_the_downloaded_clip(client, monkeypatch, tmp_path):
    found_clip(monkeypatch)
    client.get("/tracks/deezer/77/clip", headers=AUTH)
    refuse_everything(monkeypatch)
    downloads = []

    async def download(video_id, kind, height, directory, cookies_file):
        downloads.append((video_id, kind, height))
        directory.mkdir(parents=True, exist_ok=True)
        path = directory / (clips.file_stem(video_id, kind, height) + (".m4a" if kind == "audio" else ".mp4"))
        path.write_bytes(b"0123456789")
        return path

    monkeypatch.setattr(clips, "download_clip_file", download)
    got = client.get("/stream/deezer/77/clip-audio", headers={**AUTH, "Range": "bytes=2-5"})
    assert got.status_code == 206 and got.content == b"2345" and got.headers["content-type"].startswith("audio/mp4")
    got = client.get("/stream/deezer/77/clip.mp4", headers={**AUTH, "Range": "bytes=0-3"}, params={"h": 480})
    assert got.status_code == 206 and got.content == b"0123" and got.headers["content-type"].startswith("video/mp4")
    # Rien n'est retéléchargé, et le relais direct n'est plus essayé pour ce clip.
    client.get("/stream/deezer/77/clip-audio", headers={**AUTH, "Range": "bytes=0-1"})
    assert downloads == [("omv", "audio", 1080), ("omv", "video", 480)]
    assert clips_router._direct_broken["omv"] > 0


def test_clip_files_are_downloaded_once_for_concurrent_requests(client, monkeypatch):
    found_clip(monkeypatch)
    client.get("/tracks/deezer/77/clip", headers=AUTH)
    refuse_everything(monkeypatch)
    started = []

    async def download(video_id, kind, height, directory, cookies_file):
        started.append(kind)
        await asyncio.sleep(0.2)
        directory.mkdir(parents=True, exist_ok=True)
        path = directory / (clips.file_stem(video_id, kind, height) + ".m4a")
        path.write_bytes(b"AAAA")
        return path

    monkeypatch.setattr(clips, "download_clip_file", download)
    from concurrent.futures import ThreadPoolExecutor

    with ThreadPoolExecutor(3) as pool:
        results = list(pool.map(lambda _: client.get("/stream/deezer/77/clip-audio", headers=AUTH).content, range(3)))
    assert results == [b"AAAA"] * 3 and len(started) <= 2  # un seul téléchargement partagé (au plus un de plus si le premier a fini)


def test_a_failed_download_is_an_explicit_error(client, monkeypatch):
    found_clip(monkeypatch)
    client.get("/tracks/deezer/77/clip", headers=AUTH)
    refuse_everything(monkeypatch)

    async def nothing(video_id, kind, height, directory, cookies_file):
        return None

    monkeypatch.setattr(clips, "download_clip_file", nothing)
    got = client.get("/stream/deezer/77/clip.mp4", headers=AUTH)
    assert got.status_code == 502 and "n'a pas pu être récupéré" in got.json()["detail"]


def test_cached_clip_file_ignores_partial_downloads(tmp_path):
    (tmp_path / "omv.a.m4a.part").write_bytes(b"x")
    assert clips.cached_file(tmp_path, "omv.a") is None
    (tmp_path / "omv.a.m4a").write_bytes(b"audio")
    assert clips.cached_file(tmp_path, "omv.a") == tmp_path / "omv.a.m4a"
    assert clips.cached_file(tmp_path, "omv.v1080") is None
    assert clips.cached_file(tmp_path / "absent", "omv.a") is None


def test_download_tries_the_next_client_then_returns_the_file(monkeypatch, tmp_path):
    attempts = []

    class FakeYoutubeDL:
        def __init__(self, opts):
            self.opts = opts

        def __enter__(self):
            return self

        def __exit__(self, *exc):
            return False

        def extract_info(self, url, download):
            attempts.append(self.opts.get("extractor_args"))
            if len(attempts) == 1:
                raise RuntimeError("Sign in to confirm you're not a bot")
            (tmp_path / "omv.a.m4a").write_bytes(b"son")

    monkeypatch.setattr(clips.yt_dlp, "YoutubeDL", FakeYoutubeDL)
    found = clips._download_sync("omv", clips._AUDIO_SELECTOR, tmp_path, "omv.a", None)
    assert found == tmp_path / "omv.a.m4a" and len(attempts) == 2 and attempts[1] == {"youtube": {"player_client": ["tv"]}}

    def always_fail(self, url, download):
        raise RuntimeError("nope")

    FakeYoutubeDL.extract_info = always_fail
    assert clips._download_sync("autre", clips._AUDIO_SELECTOR, tmp_path, "autre.a", None) is None


@pytest.mark.parametrize("selector", [clips._clip_selector, clips._video_selector])
@pytest.mark.parametrize("height, expected", [(2160, "av01"), (1440, "vp9"), (1080, "avc1"), (720, "vp09")])
def test_video_height_takes_priority_over_codec(selector, height, expected):
    """Laisser yt-dlp faire le vrai choix entre les pistes, sans appel à YouTube."""
    import yt_dlp

    formats = [
        {"url": f"https://example.test/{h}.{ext}", "ext": ext, "height": h, "vcodec": codec, "acodec": "none"}
        for h, codec, ext in [(720, "vp09", "webm"), (1080, "avc1", "mp4"), (1440, "vp9", "webm"),
                              (1440, "av01", "mp4"), (2160, "av01", "mp4")]
    ]
    formats.append({"url": "https://example.test/audio.m4a", "ext": "m4a", "vcodec": "none", "acodec": "mp4a"})
    with yt_dlp.YoutubeDL({"format": selector(height), "format_sort": clips._FORMAT_SORT, "quiet": True}) as ydl:
        info = ydl.process_ie_result({"id": "test", "title": "clip", "formats": formats}, download=False)
    assert (info["height"], info["vcodec"]) == (height, expected)


def test_a_4k_image_can_be_asked_for(client, monkeypatch):
    found_clip(monkeypatch)
    assert client.get("/tracks/deezer/77/clip", headers=AUTH, params={"h": 2160}).status_code == 200
    assert client.get("/stream/deezer/77/clip.mp4", headers=AUTH, params={"h": 999}).status_code == 400


# -- Clip choisi à la main (lien YouTube) -------------------------------------------


@pytest.mark.parametrize("text", [
    "https://www.youtube.com/watch?v=CUpupWf84Xw",
    "https://youtube.com/watch?v=CUpupWf84Xw&list=PLabc&t=12s",
    "https://music.youtube.com/watch?v=CUpupWf84Xw&si=abc",
    "https://m.youtube.com/watch?v=CUpupWf84Xw",
    "https://youtu.be/CUpupWf84Xw?si=abc",
    "https://www.youtube.com/shorts/CUpupWf84Xw",
    "https://www.youtube.com/embed/CUpupWf84Xw",
    "youtube.com/watch?v=CUpupWf84Xw",
    "  CUpupWf84Xw  ",
])
def test_video_id_from_url(text):
    assert clips.video_id_from_url(text) == "CUpupWf84Xw"


@pytest.mark.parametrize("text", [
    "", "https://www.youtube.com/playlist?list=PLabc", "https://www.youtube.com/@vald", "https://exemple.fr/watch?v=CUpupWf84Xw",
    "https://www.youtube.com/watch?v=court", "n'importe quoi", "https://youtu.be/",
])
def test_video_id_from_url_refuses_what_is_not_a_video(text):
    assert clips.video_id_from_url(text) is None


def test_the_owner_can_choose_the_clip_with_a_link(client, monkeypatch):
    found_clip(monkeypatch, video_id="faux")
    assert client.get("/tracks/deezer/77/clip", headers=AUTH).json()["video_id"] == "faux"

    async def describe(video_id, cookies=None):
        return clips.ClipRef(video_id, "Vald - Désaccordé (Clip officiel)", "Vald", 200, "clip")

    monkeypatch.setattr(clips, "describe_video", describe)
    got = client.post("/tracks/deezer/77/clip/url", headers=AUTH, json={"url": "https://www.youtube.com/watch?v=CUpupWf84Xw"})
    assert got.status_code == 200
    assert got.json()["video_id"] == "CUpupWf84Xw" and got.json()["title"] == "Vald - Désaccordé (Clip officiel)"
    assert client.get("/tracks/deezer/77/clip", headers=AUTH).json()["video_id"] == "CUpupWf84Xw"  # retenu, plus de recherche


def test_the_chosen_link_replaces_a_missing_clip(client, monkeypatch):
    async def nothing(track, excluded=frozenset(), notes=None):
        return None

    async def describe(video_id, cookies=None):
        return clips.ClipRef(video_id, "Vald - Désaccordé", "Vald", 200, "clip")

    monkeypatch.setattr(clips, "find_clip", nothing)
    monkeypatch.setattr(clips, "describe_video", describe)
    assert client.get("/tracks/deezer/5/clip", headers=AUTH).json()["available"] is False
    got = client.post("/tracks/deezer/5/clip/url", headers=AUTH, json={"url": "CUpupWf84Xw"})
    assert got.json()["available"] is True and got.json()["video_id"] == "CUpupWf84Xw"


def test_a_bad_link_is_refused_and_only_the_owner_can_choose(client):
    bad = client.post("/tracks/deezer/77/clip/url", headers=AUTH, json={"url": "https://exemple.fr/clip"})
    assert bad.status_code == 400 and "YouTube" in bad.json()["detail"]
    assert client.post("/tracks/upload/1/clip/url", headers=AUTH, json={"url": "CUpupWf84Xw"}).status_code == 404
    assert client.post("/tracks/deezer/77/clip/url", json={"url": "CUpupWf84Xw"}).status_code in (401, 403)


def test_a_link_is_kept_even_when_youtube_does_not_describe_the_video(client, monkeypatch):
    """Depuis un serveur, la description de la vidéo échoue parfois alors que la lecture du clip passe : on garde le lien."""
    monkeypatch.setattr(clips, "_describe_sync", lambda video_id, cookies: None)
    got = client.post("/tracks/deezer/77/clip/url", headers=AUTH, json={"url": "https://www.youtube.com/watch?v=CUpupWf84Xw"})
    assert got.status_code == 200
    assert got.json()["video_id"] == "CUpupWf84Xw" and got.json()["title"] == "Clip choisi à la main"


def test_the_description_uses_the_clip_cookies_and_keeps_the_real_title(monkeypatch, tmp_path):
    seen = {}

    def describe(video_id, cookies):
        seen["cookies"] = cookies
        return {"title": "Vald - Désaccordé (Clip officiel)", "channel": "Vald", "duration": 213.4}

    monkeypatch.setattr(clips, "_describe_sync", describe)
    cookies = tmp_path / "cookies.txt"
    found = asyncio.run(clips.describe_video("CUpupWf84Xw", cookies))
    assert seen["cookies"] == cookies
    assert (found.title, found.channel, found.duration_seconds) == ("Vald - Désaccordé (Clip officiel)", "Vald", 213)


# -- Dans l'API ----------------------------------------------------------------------------------


def test_a_clip_cut_differently_from_the_song_is_not_mixed_and_has_its_own_lyrics(client, monkeypatch, tmp_path):
    """Cas réel : le clip de « Tonton du bled » (113) commence par le refrain, l'album par le couplet : le son de Sona
    mélangé par petits bouts décalait aussi les paroles."""
    found_clip(monkeypatch, video_id="vid12345678")   # 160 s
    mixed = tmp_path / "mix.m4a"
    mixed.write_bytes(b"son")
    key = ("deezer", "31", "best")
    # Le morceau ne se retrouve que sur 40 s du clip : un autre montage.
    clips_router._mixes[key] = {"video_id": "vid12345678", "state": "ready", "shift": 70, "runs": [[70.0, 110.0]], "path": str(mixed)}
    info = client.get("/tracks/deezer/31/clip", headers=AUTH).json()
    assert info["mix"] == "none" and info["own_version"] is True and info["audio_path"].endswith("/clip-audio")
    # Pas du tout retrouvé : même chose.
    clips_router._mixes[key] = {"video_id": "vid12345678", "state": "none", "why": "autre version"}
    assert client.get("/tracks/deezer/31/clip", headers=AUTH).json()["own_version"] is True
    # Le clip de Tonton du bled est réglé à la main : jamais de mélange, même sans calcul.
    clips_router._mixes.pop(key)
    found_clip(monkeypatch, video_id="bxi67akqWN0")
    clips_router._mixes.pop(("deezer", "32", "best"), None)
    info = client.get("/tracks/deezer/32/clip", headers=AUTH).json()
    assert info["mix"] == "none" and info["own_version"] is True
    # Un clip qui reprend tout le morceau garde son mélange et ses paroles d'origine.
    found_clip(monkeypatch, video_id="vid12345678")
    clips_router._mixes[("deezer", "33", "best")] = {"video_id": "vid12345678", "state": "ready", "shift": 8.1, "runs": [[8.1, 160.0]], "path": str(mixed)}
    info = client.get("/tracks/deezer/33/clip", headers=AUTH).json()
    assert info["mix"] == "ready" and "own_version" not in info


def test_the_clip_info_says_when_the_mix_is_ready(client, monkeypatch, tmp_path):
    found_clip(monkeypatch, video_id="vid12345678")
    mixed = tmp_path / "mix.m4a"
    mixed.write_bytes(b"son")
    clips_router._mixes[("deezer", "9", "best")] = {"video_id": "vid12345678", "state": "pending"}
    assert client.get("/tracks/deezer/9/clip", headers=AUTH).json()["mix"] == "pending"
    assert client.get("/tracks/deezer/9/clip", headers=AUTH).json()["audio_path"].endswith("/clip-audio")

    clips_router._mixes[("deezer", "9", "best")] = {"video_id": "vid12345678", "state": "ready", "shift": 8.1, "runs": [[8.1, 200.0]], "path": str(mixed)}
    info = client.get("/tracks/deezer/9/clip", headers=AUTH).json()
    assert info["mix"] == "ready" and info["shift"] == 8.1 and info["audio_path"] == "/stream/deezer/9/clip-mix"
    assert info["mix_runs"] == [[8.1, 200.0]]
    assert client.get(f"/stream/deezer/9/clip-mix?token=test-token").content == b"son"

    clips_router._mixes[("deezer", "9", "best")] = {"video_id": "autre-clip-0", "state": "ready", "shift": 1, "path": str(mixed)}
    assert "mix" not in client.get("/tracks/deezer/9/clip", headers=AUTH).json()  # c'était le mélange d'un autre clip


def test_no_mix_no_file(client):
    assert client.get("/stream/deezer/404/clip-mix", headers=AUTH).status_code == 404


def test_the_mix_is_built_once_and_remembered_on_disk(client, monkeypatch, tmp_path):
    deps = type("D", (), {"settings": type("S", (), {"ffmpeg_path": "ffmpeg", "clips_cache_dir": tmp_path, "local_music_dir": None})()})()
    monkeypatch.setattr(clips_router, "_start_mix", REAL_START_MIX)
    audio, sidecar = clips_router._mix_paths(deps, "deezer", "5", "vid12345678")
    audio.write_bytes(b"son")
    sidecar.write_text(json.dumps({"v": clip_mix.VERSION, "shift": 7.5, "runs": [[7.5, 200]]}), encoding="utf-8")
    clips_router._start_mix(deps, "deezer", "5", "vid12345678")
    assert clips_router._mixes[("deezer", "5", "best")] == {"video_id": "vid12345678", "state": "ready", "shift": 7.5, "runs": [[7.5, 200]], "path": str(audio)}

    audio2, sidecar2 = clips_router._mix_paths(deps, "deezer", "6", "vid12345678")
    sidecar2.write_text(json.dumps({"v": clip_mix.VERSION, "none": True}), encoding="utf-8")
    clips_router._start_mix(deps, "deezer", "6", "vid12345678")
    assert clips_router._mixes[("deezer", "6", "best")]["state"] == "none"


def test_a_failed_mix_says_why_and_is_tried_again_later(monkeypatch, tmp_path):
    from fastapi import HTTPException

    from app.services import audio_match

    calls = []

    async def refused(*args):
        calls.append(1)
        raise HTTPException(502, "YouTube refuse")

    monkeypatch.setattr(audio_match, "chromaprint_available", lambda path: True)
    monkeypatch.setattr(stream, "ensure_file", refused)
    deps = type("D", (), {"settings": type("S", (), {"ffmpeg_path": "ffmpeg", "clips_cache_dir": tmp_path, "local_music_dir": None})()})()
    key = ("deezer", "31", "best")

    async def run():
        REAL_START_MIX(deps, *key[:2], "vid12345678")
        await clips_router._mix_tasks[key]

    try:
        asyncio.run(run())
        mix = clips_router._mixes[key]
        assert mix["state"] == "none" and "YouTube refuse" in mix["why"]
        row = {"video_id": "vid12345678", "title": "t", "channel": "c", "kind": "clip", "duration_seconds": 10}
        assert "YouTube refuse" in clips_router._info(*key[:2], row)["mix_why"]

        # tout de suite : pas de nouvel essai ; une fois le délai passé : un nouvel essai
        async def again():
            REAL_START_MIX(deps, *key[:2], "vid12345678")
            task = clips_router._mix_tasks.get(key)
            if task:
                await task

        asyncio.run(again())
        assert len(calls) == 1
        clips_router._mixes[key]["retry"] = 0
        asyncio.run(again())
        assert len(calls) == 2
    finally:
        clips_router.reset()


def test_a_mix_made_by_an_older_calculation_is_made_again(monkeypatch, tmp_path):
    from fastapi import HTTPException

    from app.services import audio_match

    calls = []

    async def refused(*args):
        calls.append(1)
        raise HTTPException(502, "essai")

    monkeypatch.setattr(audio_match, "chromaprint_available", lambda path: True)
    monkeypatch.setattr(stream, "ensure_file", refused)
    deps = type("D", (), {"settings": type("S", (), {"ffmpeg_path": "ffmpeg", "clips_cache_dir": tmp_path, "local_music_dir": None})()})()
    audio, sidecar = clips_router._mix_paths(deps, "deezer", "41", "vid12345678")
    audio.write_bytes(b"vieux son")
    sidecar.write_text(json.dumps({"shift": 7.5, "runs": [[7.5, 90]]}), encoding="utf-8")   # sans version : fabriqué avant

    async def run():
        REAL_START_MIX(deps, "deezer", "41", "vid12345678")
        await clips_router._mix_tasks[("deezer", "41", "best")]

    try:
        asyncio.run(run())
        assert calls == [1]
    finally:
        clips_router.reset()


def test_an_already_made_mix_is_used_from_the_first_second(client, monkeypatch, tmp_path):
    """Après un redémarrage du serveur, la fiche du clip annonce tout de suite le son mélangé gardé sur le disque."""
    found_clip(monkeypatch, video_id="vid12345678")
    audio, sidecar = tmp_path / "mix.m4a", tmp_path / "mix.json"
    audio.write_bytes(b"son")
    sidecar.write_text(json.dumps({"v": clip_mix.VERSION, "shift": 7.5, "runs": [[7.5, 200]]}), encoding="utf-8")
    monkeypatch.setattr(clips_router, "_mix_paths", lambda *args: (audio, sidecar))
    info = client.get("/tracks/deezer/52/clip", headers=AUTH).json()
    assert info["mix"] == "ready" and info["audio_path"] == "/stream/deezer/52/clip-mix"


def test_the_mix_starts_from_the_file_the_listener_hears_in_sona_mode(monkeypatch, tmp_path):
    """Qualité d'écoute « lossless » : le mélange part du fichier de cette qualité (ou de ta musique locale), et il est gardé à part."""
    from fastapi import HTTPException

    from app.services import audio_match

    asked = []

    async def own(deps, source, source_id, quality):
        return None

    async def refused(deps, source, source_id, quality, fmt):
        asked.append((quality, fmt))
        raise HTTPException(502, "essai")

    monkeypatch.setattr(audio_match, "chromaprint_available", lambda path: True)
    monkeypatch.setattr(stream, "local_file", own)
    monkeypatch.setattr(stream, "ensure_file", refused)
    deps = type("D", (), {"settings": type("S", (), {"ffmpeg_path": "ffmpeg", "clips_cache_dir": tmp_path})()})()

    async def run():
        REAL_START_MIX(deps, "deezer", "61", "vid12345678", "lossless")
        await clips_router._mix_tasks[("deezer", "61", "lossless")]

    try:
        asyncio.run(run())
        assert asked == [("lossless", "auto")]
        assert clips_router._mix_paths(deps, "deezer", "61", "v", "lossless")[0] != clips_router._mix_paths(deps, "deezer", "61", "v")[0]
        assert clips_router._quality("n'importe quoi", deps) == "best"
    finally:
        clips_router.reset()


def test_local_mix_is_private_and_an_evicted_mix_can_be_prepared_again(client, tmp_path, monkeypatch):
    from types import SimpleNamespace

    admin = SimpleNamespace(is_admin=True, settings=SimpleNamespace(local_music_dir=tmp_path))
    assert clips_router._quality("lossless", admin) == "local"
    assert clips_router._quality("local", admin) == "best"
    found_clip(monkeypatch)
    audio = tmp_path / "mix.flac"
    audio.write_bytes(b"FLAC")
    key = ("deezer", "77", "local")
    clips_router._mixes[key] = {"video_id": "omv", "state": "ready", "path": str(audio), "shift": 1}
    for q in ("local", "lossless", "best"):
        assert client.get(f"/stream/deezer/77/clip-mix?q={q}", headers=AUTH).status_code == 404
    clips_router._mixes[("deezer", "77", "best")] = clips_router._mixes[key]
    stream_url = "/stream/deezer/77/clip-mix"
    response = client.get(stream_url, headers={**AUTH, "Range": "bytes=1-2"})
    assert response.status_code == 206 and response.content == b"LA" and response.headers["content-type"] == "audio/flac"
    audio.unlink()
    assert "mix" not in client.get("/tracks/deezer/77/clip", headers=AUTH).json()
    assert ("deezer", "77", "best") not in clips_router._mixes


def fake_youtube(monkeypatch, answer):
    """Remplace yt-dlp : `answer(opts)` renvoie la fiche (ou lève), et les options de chaque essai sont gardées."""
    tried = []

    class FakeYoutubeDL:
        def __init__(self, opts):
            self.opts = opts

        def __enter__(self):
            return self

        def __exit__(self, *exc):
            return False

        def extract_info(self, url, download):
            tried.append(self.opts)
            return answer(self.opts)

    monkeypatch.setattr(clips.yt_dlp, "YoutubeDL", FakeYoutubeDL)
    return tried


def picture(width, height):
    return {"url": f"https://rr1.googlevideo.test/{height}", "width": width, "height": height, "vcodec": "avc1", "acodec": "none"}


def test_direct_relay_never_picks_a_segmented_stream():
    # Le relais transmet un fichier : la liste de segments (HLS), pourtant mieux classée par yt-dlp, restait illisible.
    def video(format_id, protocol, tbr):
        return {"format_id": format_id, "url": f"https://x/{format_id}", "protocol": protocol, "ext": "mp4",
                "height": 2160, "width": 3840, "vcodec": "vp09.00.50.08", "acodec": "none", "tbr": tbr}

    info = {"id": "x", "title": "x", "extractor": "t", "extractor_key": "T", "webpage_url": "https://x",
            "formats": [{"format_id": "140", "url": "https://x/140", "protocol": "https", "ext": "m4a", "vcodec": "none", "acodec": "mp4a.40.2"},
                        video("313", "https", 9000), video("625", "m3u8_native", 20000)]}
    opts = {"quiet": True, "simulate": True, "format": clips._clip_selector(2160), "format_sort": clips._FORMAT_SORT}
    with clips.yt_dlp.YoutubeDL(opts) as ydl:
        got = ydl.process_ie_result(info, download=False)
    assert [f["format_id"] for f in got["requested_formats"]] == ["313", "140"]


def test_a_client_offering_only_360p_is_not_the_last_word(monkeypatch):
    answers = [picture(640, 346), picture(1920, 1038)]
    tried = fake_youtube(monkeypatch, lambda opts: {"requested_formats": [answers.pop(0)]})
    info = clips._extract_info_sync("omv", "bv*", None, 2160)
    assert info["requested_formats"][0]["height"] == 1038 and len(tried) == 2


def test_a_clip_without_hd_keeps_the_best_picture_found(monkeypatch):
    def answer(opts):
        clients = (opts.get("extractor_args") or {}).get("youtube", {}).get("player_client")
        if clients == ["tv"]:
            raise RuntimeError("The page needs to be reloaded")
        return {"requested_formats": [picture(854, 480) if clients == ["tv_downgraded"] else picture(640, 360)]}

    tried = fake_youtube(monkeypatch, answer)
    assert clips._extract_info_sync("omv", "bv*", None, 1080)["requested_formats"][0]["height"] == 480
    assert len(tried) == len(clips._CLIP_CLIENTS)


def test_download_looks_for_hd_on_every_client_before_settling(monkeypatch, tmp_path):
    def answer(opts):
        if "[height>=700]" in opts["format"]:
            raise RuntimeError("Requested format is not available")
        (tmp_path / "omv.q2160.mp4").write_bytes(b"image")

    tried = fake_youtube(monkeypatch, answer)
    selector = clips._video_selector(2160)
    assert clips._download_sync("omv", selector, tmp_path, "omv.q2160", None, hd_first=True) == tmp_path / "omv.q2160.mp4"
    assert len(tried) == len(clips._ATTEMPTS) + 1 and tried[-1]["format"] == selector


def test_clip_of_a_track_credited_to_a_channel_is_found_by_its_guests(monkeypatch):
    # Deezer : artiste principal « DVM » (une chaîne), Favé et La Mano 1.9 crédités à côté ; le clip est annoncé à leur nom.
    track = TrackInfo(
        source="deezer", source_id="1", title="No stress", artist="DVM", album=None, year=None, duration_seconds=164,
        cover_url=None, artists=[{"name": "DVM"}, {"name": "Favé"}, {"name": "La Mano 1.9"}],
    )
    clip = cand("good", "Favé & La Mano 1.9 - No stress (Clip Officiel)", artist="DVM ", duration=177, video_type="MUSIC_VIDEO_TYPE_UGC")
    monkeypatch.setattr(clips, "_search_videos_sync", lambda queries: [clip])
    found = asyncio.run(clips.find_clip(track))
    assert found is not None and found.video_id == "good"


def _wait(client, url):
    """Redemande comme l'app, tant que des recherches sont en cours."""
    for _ in range(100):
        body = client.get(url, headers=AUTH).json()
        if not body["pending"]:
            return body
        time.sleep(0.05)
    raise AssertionError("les recherches de clips ne finissent pas")


def test_album_and_home_list_only_the_tracks_with_a_clip(client, monkeypatch):
    from app.services import lookup

    def track(source_id, title):
        return TrackInfo("deezer", source_id, title, "PLK", None, None, 160, None)

    class Album:
        title, source_id, cover_url = "Chambre 140", "9", "c.jpg"
        tracks = [track("1", "Avec clip"), track("2", "Sans clip")]

    async def get_album(deps, source, source_id):
        return Album()

    async def find(info, rejected, notes):
        return None if info.title == "Sans clip" else clips.ClipRef(
            video_id="vid", title=info.title, channel="PLK", duration_seconds=160, kind=clips.KIND_CLIP)

    monkeypatch.setattr(lookup, "get_album", get_album)
    monkeypatch.setattr(clips, "find_clip", find)
    play = {"title": "Avec clip", "artist": "PLK", "source": "deezer", "source_id": "1", "duration_seconds": 160,
            "listened_seconds": 100, "played_at": datetime.now(timezone.utc).isoformat()}
    assert client.post("/plays", headers=AUTH, json={"plays": [play]}).status_code < 300
    body = _wait(client, "/clips/album/deezer/9")
    assert [(i["track"]["title"], i["video_id"], i["track"]["cover_url"]) for i in body["items"]] == [("Avec clip", "vid", "c.jpg")]
    home = _wait(client, "/clips/home")
    assert [s["id"] for s in home["sections"]] == ["trending", "yours", "new"]
    assert [[i["video_id"] for i in s["items"]] for s in home["sections"][:2]] == [["vid"], ["vid"]]
    assert client.get("/clips/album/exclusive/1", headers=AUTH).json() == {"items": [], "pending": 0}


def test_artist_and_which_never_trust_the_app_for_the_title(client, monkeypatch):
    seen = []

    async def find(track, rejected, notes):
        seen.append(track.title)
        return clips.ClipRef(video_id=f"v{track.source_id}", title=track.title, channel="PLK", kind="clip", duration_seconds=160)

    async def get_track(deps, source, source_id):
        return TrackInfo(source=source, source_id=source_id, title="Titre de la source", artist="PLK", album=None, year=None,
                         duration_seconds=160, cover_url=None)

    async def top(deps, source, source_id):
        return [await get_track(deps, source, "7")]

    monkeypatch.setattr(clips_router.clips, "find_clip", find)
    monkeypatch.setattr(clips_router.lookup, "get_track", get_track)
    monkeypatch.setattr(clips_router.lookup, "get_artist_top_tracks", top)

    assert [i["video_id"] for i in _wait(client, "/clips/artist/deezer/10")["items"]] == ["v7"]
    body = {"items": [{"source": "deezer", "source_id": "7", "title": "Faux titre"}, {"source": "deezer", "source_id": "8", "title": "Faux titre"},
                      {"source": "upload", "source_id": "1"}]}
    assert client.post("/clips/which", headers=AUTH, json=body).json() == {"ids": ["deezer:7"], "pending": 0}
    assert client.post("/clips/which", headers=AUTH, json={**body, "hunt": True}).json() == {"ids": ["deezer:7"], "pending": 1}
    for _ in range(50):
        found = client.post("/clips/which", headers=AUTH, json=body).json()["ids"]
        if len(found) == 2:
            break
        time.sleep(0.05)
    assert found == ["deezer:7", "deezer:8"]
    assert len(seen) == 2 and "Faux titre" not in seen   # la fiche vient du serveur (lookup ou stream._track_for)
    assert client.post("/clips/which", headers=AUTH, json={"items": body["items"] * 30}).status_code == 422

