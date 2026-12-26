"""Albums en commun : « Gazo & Tiakola », jamais « Gazo (feat. Tiakola) »."""
from app.api.schemas import Album
from app.providers.deezer import _album_from_json


def _album(*people: tuple[int, str, str]) -> Album:
    contributors = [{"id": i, "name": name, "role": role} for i, name, role in people]
    return Album.from_info(_album_from_json({"id": 1, "title": "A", "artist": {"id": 9, "name": "Gazo"}, "contributors": contributors}))


def test_shared_album_names_every_main_artist():
    album = _album((10, "Tiakola", "Main"), (9, "Gazo", "Main"), (11, "Invité", "Featured"))
    assert album.artist == "Gazo & Tiakola"
    assert [a["source_id"] for a in album.artists] == ["9", "10"]
    assert _album((9, "Gazo", "Main"), (10, "Damso", "Main"), (11, "Ninho", "Main")).artist == "Gazo, Damso & Ninho"


def test_guests_and_compilations_keep_the_album_artist():
    assert _album((9, "Gazo", "Main"), (11, "Invité", "Featured")).artist == "Gazo"
    assert _album((10, "X", "Main"), (11, "Y", "Main")).artist == "Gazo"
    assert _album().artists == []
