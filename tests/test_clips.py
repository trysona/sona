"""Clips vidéo : choix du clip, calage sur le morceau, routes (`/tracks/…/clip`,
`/stream/…/clip.mp4`). Aucun appel réseau : recherche, extraction et relais sont remplacés."""

from __future__ import annotations

import asyncio
import random
import time
from pathlib import Path

import httpx
import pytest
from fastapi.testclient import TestClient

from app.api.routers import clips as clips_router
from app.api.routers import stream
from app.providers.base import TrackInfo
from app.services import audio_match, clips
from app.services.live_stream import LiveSource
from app.services.resolver import AUDIO_TRACK_TYPE, MUSIC_VIDEO_TYPE, Candidate

AUTH = {"Authorization": "Bearer test-token"}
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


# -- Calage ------------------------------------------------------------------------


def fingerprint_of(seed: int, size: int) -> list[int]:
    rng = random.Random(seed)
    return [rng.getrandbits(32) for _ in range(size)]


def noisy(fp: list[int], rate: float, seed: int = 1) -> list[int]:
    """Quelques bits retournés : le même enregistrement ne donne jamais la même empreinte au bit près."""
    rng = random.Random(seed)
    return [value ^ sum(1 << b for b in range(32) if rng.random() < rate) for value in fp]


def test_best_alignment_finds_where_the_excerpt_is():
    full = fingerprint_of(1, 400)
    error, where = audio_match.best_alignment(full[130:200], full)
    assert (error, where) == (0.0, 130)


def test_best_alignment_tolerates_noise_and_rejects_strangers():
    full = fingerprint_of(2, 400)
    error, where = audio_match.best_alignment(noisy(full[50:120], 0.08), full)
    assert where == 50 and error < 0.15
    assert audio_match.best_alignment(fingerprint_of(3, 70), full)[0] > 0.4


def test_best_alignment_rejects_an_excerpt_longer_than_the_audio():
    with pytest.raises(ValueError):
        audio_match.best_alignment(fingerprint_of(1, 50), fingerprint_of(2, 10))


def test_offset_is_found_when_the_clip_starts_with_an_intro():
    track = fingerprint_of(10, 1200)  # ~2 min 28
    intro = fingerprint_of(11, 220)   # ~27 s de scène d'ouverture
    clip = intro + noisy(track, 0.06) + fingerprint_of(12, 40)
    got = clips.estimate_offset(track, clip)
    assert got is not None
    assert got.seconds == pytest.approx(220 * clips.ITEM_SECONDS, abs=0.01)
    assert got.error < 0.12


def test_offset_is_negative_when_the_clip_starts_mid_song():
    track = fingerprint_of(20, 1200)
    clip = track[100:]  # le clip n'a pas les 12 premières secondes
    got = clips.estimate_offset(track, clip)
    assert got is not None and got.seconds == pytest.approx(-100 * clips.ITEM_SECONDS, abs=0.01)


def test_offset_is_unknown_for_a_recut_clip():
    """Un passage coupé en plein milieu : le décalage change d'une moitié à l'autre, aucun ne vaut pour tout le morceau."""
    track = fingerprint_of(30, 1200)
    clip = fingerprint_of(31, 150) + track[:500] + fingerprint_of(32, 90) + track[500:]
    assert clips.estimate_offset(track, clip) is None


def test_offset_is_unknown_when_a_passage_is_missing_from_the_clip():
    track = fingerprint_of(35, 1200)
    clip = fingerprint_of(36, 100) + track[:600]  # le clip s'arrête à mi-morceau
    assert clips.estimate_offset(track, clip) is None


def test_offset_is_unknown_for_another_recording_or_a_tiny_fingerprint():
    track = fingerprint_of(40, 1200)
    assert clips.estimate_offset(track, fingerprint_of(41, 1300)) is None
    assert clips.estimate_offset(track[:30], track) is None


def _ffmpeg(*args):
    import subprocess

    subprocess.run(["ffmpeg", "-v", "error", "-y", *args], check=True, capture_output=True, timeout=120)


def test_offset_on_real_audio(tmp_path):
    """Vrai ffmpeg et vrai chromaprint : un morceau (compressé à deux débits différents, comme le fichier de la
    personne et la piste son d'un clip), précédé de 10 s de bruit dans le clip. Vérifie la durée d'une valeur
    d'empreinte (`ITEM_SECONDS`), que les tests sur empreintes synthétiques ne peuvent pas prouver."""
    import shutil

    if shutil.which("ffmpeg") is None or not audio_match.chromaprint_available("ffmpeg"):
        pytest.skip("ffmpeg avec chromaprint requis")
    tone = (
        "aevalsrc='0.4*sin(2*PI*(220+110*floor(t*2.3))*t)+0.2*sin(2*PI*(330+55*floor(t*1.7))*t)"
        "+0.15*sin(2*PI*(440+30*floor(t*0.9))*t)':d=60:s=44100"
    )
    _ffmpeg("-f", "lavfi", "-i", tone, "-ac", "2", str(tmp_path / "song.wav"))
    _ffmpeg("-f", "lavfi", "-i", "anoisesrc=d=10:c=pink:a=0.2:s=44100", "-ac", "2", str(tmp_path / "intro.wav"))
    _ffmpeg("-i", str(tmp_path / "song.wav"), "-c:a", "aac", "-b:a", "256k", str(tmp_path / "song.m4a"))
    _ffmpeg(
        "-i", str(tmp_path / "intro.wav"), "-i", str(tmp_path / "song.wav"),
        "-filter_complex", "[0:a][1:a]concat=n=2:v=0:a=1[a]", "-map", "[a]", "-c:a", "aac", "-b:a", "128k",
        str(tmp_path / "clip.m4a"),
    )
    song = audio_match.fingerprint("ffmpeg", tmp_path / "song.m4a")
    clip = audio_match.fingerprint("ffmpeg", tmp_path / "clip.m4a")
    got = clips.estimate_offset(song, clip)
    assert got is not None and got.seconds == pytest.approx(10.0, abs=0.3)
    # Même clip, mais remonté (25 s retirées au milieu) : aucun décalage ne vaut pour tout le morceau.
    middle = len(clip) // 2
    assert clips.estimate_offset(song, clip[:middle] + clip[middle + 200 :]) is None
    # Une autre piste : rien à caler.
    assert clips.estimate_offset(song, audio_match.fingerprint("ffmpeg", tmp_path / "intro.wav")) is None


# -- Routes ------------------------------------------------------------------------


@pytest.fixture
def client(tmp_path: Path, monkeypatch):
    monkeypatch.setenv("API_TOKEN", "test-token")
    monkeypatch.setenv("ALLOWED_USER_IDS", "")
    monkeypatch.setenv("BOT_TOKEN", "")
    monkeypatch.setenv("DATABASE_PATH", str(tmp_path / "sona.db"))
    monkeypatch.setenv("BACKUP_DIR", str(tmp_path / "backups"))
    clips_router.reset()

    async def track_for(deps, source, source_id):
        return TrackInfo(source, source_id, "7/7", "PLK", "2069", None, 156, None)

    monkeypatch.setattr(stream, "_track_for", track_for)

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


def test_clip_is_found_remembered_and_waits_for_the_audio(client, monkeypatch):
    calls = []
    found_clip(monkeypatch, calls=calls)
    first = client.get("/tracks/deezer/77/clip", headers=AUTH)
    assert first.status_code == 200
    assert first.json() == {
        "available": True, "video_id": "omv", "title": "PLK - 7/7 (Clip officiel)", "channel": "PLK", "kind": "clip",
        "duration_seconds": 160, "sync": "pending", "offset": None, "path": "/stream/deezer/77/clip.mp4",
    }
    assert client.get("/tracks/deezer/77/clip", headers=AUTH).json()["video_id"] == "omv"
    assert len(calls) == 1  # retenu en base : une seule recherche


def test_no_clip_is_remembered_without_searching_again(client, monkeypatch):
    calls = []
    found_clip(monkeypatch, video_id="rien", calls=calls)

    async def none(track, excluded=frozenset(), notes=None):
        calls.append(excluded)

    monkeypatch.setattr(clips, "find_clip", none)
    assert client.get("/tracks/deezer/5/clip", headers=AUTH).json() == {"available": False, "reason": "not_found", "notes": []}
    assert client.get("/tracks/deezer/5/clip", headers=AUTH).json() == {"available": False, "reason": "not_found", "notes": []}
    assert len(calls) == 1


def test_sources_without_a_catalogue_have_no_clip(client, monkeypatch):
    found_clip(monkeypatch)
    for source in ("local", "upload", "exclusive"):
        assert client.get(f"/tracks/{source}/1/clip", headers=AUTH).json() == {"available": False}


def test_clip_routes_need_the_token(client):
    assert client.get("/tracks/deezer/77/clip").status_code in (401, 403)
    assert client.get("/stream/deezer/77/clip.mp4").status_code in (401, 403)


def wait_for(client, predicate, timeout=3.0):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        got = client.get("/tracks/deezer/77/clip", headers=AUTH).json()
        if predicate(got):
            return got
        time.sleep(0.05)
    raise AssertionError("délai dépassé")


def cache_audio(client, path: Path) -> None:
    """Le fichier audio vérifié du morceau est prêt sur le disque (cache de lecture)."""
    deps = client.app.state.deps
    client.portal.call(deps.repo.stream_cache_set, "deezer", "77", "auto", "best", str(path), "audio/mp4")


def test_sync_runs_once_the_audio_file_is_cached(client, tmp_path, monkeypatch):
    found_clip(monkeypatch)
    audio = tmp_path / "morceau.m4a"
    audio.write_bytes(b"audio")
    synced = []

    async def sync(video_id, track_audio, ffmpeg_path, cookies_file):
        synced.append((video_id, track_audio))
        return clips.Offset(seconds=27.2, error=0.08)

    monkeypatch.setattr(clips, "sync_clip", sync)
    assert client.get("/tracks/deezer/77/clip", headers=AUTH).json()["sync"] == "pending"
    assert synced == []  # pas de fichier encore : on attend

    cache_audio(client, audio)
    got = wait_for(client, lambda r: r["sync"] != "pending")
    assert got["sync"] == "ready" and got["offset"] == 27.2
    assert synced == [("omv", audio)]
    client.get("/tracks/deezer/77/clip", headers=AUTH)
    assert len(synced) == 1  # calé une fois pour toutes


def test_unreliable_sync_is_reported_as_unknown(client, tmp_path, monkeypatch):
    found_clip(monkeypatch)
    audio = tmp_path / "morceau.m4a"
    audio.write_bytes(b"audio")

    async def sync(video_id, track_audio, ffmpeg_path, cookies_file):
        return None

    monkeypatch.setattr(clips, "sync_clip", sync)
    client.get("/tracks/deezer/77/clip", headers=AUTH)
    cache_audio(client, audio)
    got = wait_for(client, lambda r: r["sync"] != "pending")
    assert got["sync"] == "unknown" and got["offset"] is None


def test_a_failed_sync_stays_pending_and_is_retried_later(client, tmp_path, monkeypatch):
    """YouTube injoignable : ce n'est pas « le clip ne concorde pas », on ne le grave pas dans la base."""
    found_clip(monkeypatch)
    audio = tmp_path / "morceau.m4a"
    audio.write_bytes(b"audio")
    attempts = []

    async def sync(video_id, track_audio, ffmpeg_path, cookies_file):
        attempts.append(video_id)
        raise clips.SyncFailed("hors ligne")

    monkeypatch.setattr(clips, "sync_clip", sync)
    client.get("/tracks/deezer/77/clip", headers=AUTH)
    cache_audio(client, audio)
    deadline = time.monotonic() + 3
    while not attempts and time.monotonic() < deadline:
        client.get("/tracks/deezer/77/clip", headers=AUTH)
        time.sleep(0.05)
    assert attempts == ["omv"]
    time.sleep(0.2)
    got = client.get("/tracks/deezer/77/clip", headers=AUTH).json()
    assert got["sync"] == "pending" and attempts == ["omv"]  # pas de nouvel essai avant le délai
    clips_router._sync_retry_at.clear()  # le délai est passé

    async def good(video_id, track_audio, ffmpeg_path, cookies_file):
        return clips.Offset(seconds=1.5, error=0.07)

    monkeypatch.setattr(clips, "sync_clip", good)
    assert wait_for(client, lambda r: r["sync"] == "ready")["offset"] == 1.5


def test_clip_video_accepts_the_token_in_the_address(client, monkeypatch):
    """Une balise <video> n'envoie pas d'en-tête : le jeton passe dans l'adresse, comme pour l'audio."""
    found_clip(monkeypatch)
    client.get("/tracks/deezer/77/clip", headers=AUTH)

    async def resolve(video_id, cookies_file, height=720):
        return LiveSource(url="https://rr1.googlevideo.test/clip", headers={}, content_type="video/mp4")

    monkeypatch.setattr(clips, "resolve_stream", resolve)
    relay(monkeypatch, lambda request: httpx.Response(200, content=b"VIDEO", headers={"Content-Length": "5"}))
    assert client.get("/stream/deezer/77/clip.mp4", params={"token": "test-token"}).content == b"VIDEO"
    assert client.get("/stream/deezer/77/clip.mp4", params={"token": "mauvais"}).status_code in (401, 403)


def test_wrong_audio_version_resets_the_sync(client, tmp_path, monkeypatch):
    found_clip(monkeypatch)
    audio = tmp_path / "morceau.m4a"
    audio.write_bytes(b"audio")

    async def sync(video_id, track_audio, ffmpeg_path, cookies_file):
        return clips.Offset(seconds=3.0, error=0.05)

    monkeypatch.setattr(clips, "sync_clip", sync)
    client.get("/tracks/deezer/77/clip", headers=AUTH)
    cache_audio(client, audio)
    wait_for(client, lambda r: r["sync"] == "ready")
    assert client.post("/stream/deezer/77/wrong-version", headers=AUTH).status_code == 200
    assert client.get("/tracks/deezer/77/clip", headers=AUTH).json()["sync"] == "pending"


def relay(monkeypatch, handler):
    monkeypatch.setattr(stream, "_proxy_client", httpx.AsyncClient(transport=httpx.MockTransport(handler)))


def test_clip_video_is_relayed_with_ranges(client, monkeypatch):
    found_clip(monkeypatch)
    client.get("/tracks/deezer/77/clip", headers=AUTH)
    resolved = []

    async def resolve(video_id, cookies_file, height=720):
        resolved.append((video_id, height))
        return LiveSource(url="https://rr1.googlevideo.test/clip", headers={"User-Agent": "yt"}, content_type="video/mp4")

    def upstream(request):
        assert request.headers["range"] == "bytes=0-3"
        return httpx.Response(206, content=b"MP4!", headers={"Content-Range": "bytes 0-3/9000", "Content-Length": "4"})

    monkeypatch.setattr(clips, "resolve_stream", resolve)
    relay(monkeypatch, upstream)
    got = client.get("/stream/deezer/77/clip.mp4", headers={**AUTH, "Range": "bytes=0-3"})
    assert got.status_code == 206 and got.content == b"MP4!"
    assert got.headers["content-type"] == "video/mp4" and got.headers["content-range"] == "bytes 0-3/9000"
    # La seconde requête Range d'une même lecture ne relance pas l'extraction.
    client.get("/stream/deezer/77/clip.mp4", headers={**AUTH, "Range": "bytes=0-3"})
    assert resolved == [("omv", 720)]


def test_expired_clip_address_is_replaced_once(client, monkeypatch):
    found_clip(monkeypatch)
    client.get("/tracks/deezer/77/clip", headers=AUTH)
    addresses = iter(["https://rr1.googlevideo.test/old", "https://rr1.googlevideo.test/new"])

    async def resolve(video_id, cookies_file, height=720):
        return LiveSource(url=next(addresses), headers={}, content_type="video/mp4")

    def upstream(request):
        if request.url.path.endswith("/old"):
            return httpx.Response(403)
        return httpx.Response(200, content=b"VIDEO", headers={"Content-Length": "5"})

    monkeypatch.setattr(clips, "resolve_stream", resolve)
    relay(monkeypatch, upstream)
    got = client.get("/stream/deezer/77/clip.mp4", headers=AUTH, params={"h": 480})
    assert got.status_code == 200 and got.content == b"VIDEO"


def test_clip_stream_errors_are_explicit(client, monkeypatch):
    assert client.get("/stream/deezer/77/clip.mp4", headers=AUTH).status_code == 404  # pas de clip retenu
    found_clip(monkeypatch)
    client.get("/tracks/deezer/77/clip", headers=AUTH)
    assert client.get("/stream/deezer/77/clip.mp4", headers=AUTH, params={"h": 999}).status_code == 400

    async def nothing(video_id, cookies_file, height=720):
        return None

    monkeypatch.setattr(clips, "resolve_stream", nothing)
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
