"""Une source en panne ou une valeur absurde : une erreur claire, jamais un « 500 »."""

import asyncio

import httpx
import pytest

from app.providers.apple import AppleMusicClient, AppleMusicError
from app.providers.base import ArtistInfo
from app.providers.deezer import DeezerClient, DeezerError
from app.providers.soundcloud import SoundcloudClient, SoundcloudError
from app.providers.youtube import YoutubeError
from app.services import lookup
from tests.test_api import AUTH, client  # noqa: F401


def _html(_request):
    return httpx.Response(200, text="<html>Maintenance</html>")


def test_page_html_au_lieu_du_json(monkeypatch):
    monkeypatch.setattr("app.providers.deezer.RETRY_DELAYS", (0.0, 0.0))
    fake = httpx.AsyncClient(transport=httpx.MockTransport(_html))
    with pytest.raises(DeezerError):
        asyncio.run(DeezerClient(fake).get_track("1"))
    with pytest.raises(AppleMusicError):
        asyncio.run(AppleMusicClient(fake).search_tracks("x"))
    soundcloud = SoundcloudClient(fake)
    soundcloud._client_id = "abc"
    with pytest.raises(SoundcloudError):
        asyncio.run(soundcloud.resolve("https://soundcloud.com/a/b"))


def test_albums_youtube_quand_deezer_est_en_panne(client, monkeypatch):  # noqa: F811
    async def nothing(*_args):
        return [], []

    async def artist(*_args):
        return ArtistInfo(source="youtube", source_id="UC1", name="Grand Theft Auto VI", picture_url=None)

    async def down(*_args, **_kwargs):
        raise DeezerError("Deezer injoignable.")

    monkeypatch.setattr(lookup, "get_artist_albums", nothing)
    monkeypatch.setattr(lookup, "get_artist", artist)
    client.app_state.deps.deezer.search_artists = down
    got = client.get("/artists/youtube/UC1/albums", headers=AUTH)
    assert got.status_code == 200 and got.json()["albums"] == []


def test_clip_quand_youtube_est_en_panne(client, monkeypatch):  # noqa: F811
    async def down(*_args, **_kwargs):
        raise YoutubeError("Vidéo YouTube indisponible.")

    monkeypatch.setattr(lookup, "get_track", down)
    got = client.get("/tracks/youtube/abc/clip", headers=AUTH)
    assert (got.status_code, got.json()["detail"]) == (502, "Vidéo YouTube indisponible.")


def test_nombres_hors_limites(client):  # noqa: F811
    huge = 10**25
    assert client.get(f"/me/playlists/{huge}", headers=AUTH).status_code == 422
    assert client.delete(f"/moments/{huge}", headers=AUTH).status_code == 422
    play = {"title": "a", "artist": "b", "duration_seconds": 10, "position_seconds": 1e300}
    assert client.post("/plays/now", headers=AUTH, json=play).status_code == 422
    assert client.get("/karaoke/deezer/" + "x" * 3000, headers=AUTH).status_code < 500
