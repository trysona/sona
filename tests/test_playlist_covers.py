"""Image de playlist choisie par la personne : réécrite au propre, rangée sur Drivecord, adresse secrète."""

from __future__ import annotations

import io

from PIL import Image

from tests.test_audio_vault import FakeDiscord
from tests.test_api_browse import AUTH, client  # noqa: F401  (client : fixture)


def png(width: int = 1200, height: int = 600) -> bytes:
    out = io.BytesIO()
    Image.new("RGB", (width, height), "red").save(out, "PNG")
    return out.getvalue()


def test_cover_is_stored_served_replaced_and_deleted(client, tmp_path):
    deps = client.app.state.deps
    deps.settings = __import__("dataclasses").replace(deps.settings, uploads_dir=tmp_path / "envois")
    deps.vault_storage = discord = FakeDiscord()
    pid = client.post("/me/playlists", json={"name": "Ma liste"}, headers=AUTH).json()["id"]
    put = lambda data: client.put(f"/me/playlists/{pid}/cover", content=data, headers=AUTH)

    assert put(b"<svg onload=alert(1)>").status_code == 415 and not discord.files
    got = put(png()).json()
    assert got["custom_cover"] is True and f"/me/playlists/cover/{pid}?k=" in got["cover_url"]
    path = got["cover_url"].split("testserver", 1)[1]
    served = client.get(path)  # sans jeton, comme une balise <img>
    assert served.headers["content-type"] == "image/jpeg"
    assert Image.open(io.BytesIO(served.content)).size == (800, 800)
    assert client.get(f"/me/playlists/cover/{pid}?k=devine").status_code == 404

    for cached in (tmp_path / "envois" / "cache").iterdir():  # le disque n'est qu'un cache
        cached.unlink()
    assert client.get(path).content == served.content

    second = put(png(300, 300)).json()["cover_url"]
    assert second != got["cover_url"] and len(discord.files) == 1 and client.get(path).status_code == 404

    cleared = client.delete(f"/me/playlists/{pid}/cover", headers=AUTH).json()
    assert cleared["cover_url"] is None and cleared["custom_cover"] is False and not discord.files

    put(png())
    assert client.delete(f"/me/playlists/{pid}", headers=AUTH).status_code == 204
    assert not discord.files and not list((tmp_path / "envois" / "cache").iterdir())
