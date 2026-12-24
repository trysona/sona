"""Artiste privé : seuls le propriétaire et les comptes choisis le voient et l'écoutent. Tout le reste de l'API, liste par
liste et identifiant par identifiant, ne doit rien en laisser paraître."""

from __future__ import annotations

import dataclasses
import re
from uuid import uuid4

import pytest

from tests.test_exclusives import AUDIO, FakeDiscord
from tests.test_sona_accounts_bridge import client, person  # noqa: F401 — fixture

OWNER, ALICE, BOB = "00000000-0000-4000-8000-000000000001", "00000000-0000-4000-8000-000000000002", "00000000-0000-4000-8000-000000000003"
# Ces routes interrogent Deezer, YouTube… : pas de réseau dans les tests (leurs réponses passent par le même filtre).
OUTSIDE = ("/search", "/browse", "/radios", "/releases", "/discover", "/admin/streaming", "/admin/youtube", "/lyrics")
SECRET_WORDS = ("zecki", "chambre noire", "disque caché")


def someone(client, name, uid, role="user"):
    token = f"{name}.jwt.signature"
    client.fake.add_user(token, uid, name, role)
    return {"Authorization": f"Bearer {token}"}


@pytest.fixture
def world(client, tmp_path):  # noqa: F811
    deps = client.deps
    deps.exclusive_storage = FakeDiscord()
    deps.settings = dataclasses.replace(deps.settings, owner_uid=OWNER, exclusives_cache_dir=tmp_path / "exclusives")
    client.boss, client.alice, client.bob = someone(client, "boss", OWNER, "admin"), someone(client, "alice", ALICE), someone(client, "bob", BOB)
    for h in (client.boss, client.alice, client.bob):
        assert client.get("/auth/me", headers=h).status_code == 200
    client.fake.befriend(OWNER, BOB)
    client.fake.befriend(OWNER, ALICE)

    def add(**params):
        query = {"filename": "a.mp3", "kind": "exclu", **params}
        r = client.post("/exclusives", params=query, content=AUDIO, headers={**client.boss, "Content-Type": "audio/mpeg"})
        assert r.status_code == 201, r.text
        return r.json()

    client.secret = add(title="Chambre noire", artist="Zecki", artist_source="exclusive", artist_source_id="zecki", album="Disque caché", track_number=1)
    client.loose = add(title="Chambre noire (démo)", artist="zecki")  # saisi sans fiche, même nom
    client.open = add(title="Libre", artist="Strano", artist_source="exclusive", artist_source_id="strano")
    return client


async def _rows(client, sql, args=()):
    cursor = await client.deps.repo._db.conn.execute(sql, args)
    return [dict(r) for r in await cursor.fetchall()]


def clean(text: str, client) -> bool:
    low = text.lower()
    return not any(w in low for w in (*SECRET_WORDS, client.secret["source_id"], client.loose["source_id"]))


def allow(client, *uids, private=True):
    r = client.put("/exclusives/privacy/exclusive/zecki", headers=client.boss, json={"private": private, "accounts": [{"uid": u, "name": "x"} for u in uids]})
    assert r.status_code == 200, r.text


def test_zecki_is_private_from_the_start_and_only_for_the_owner(world):
    ids = lambda h: {t["source_id"] for t in world.get("/exclusives", headers=h).json()["tracks"]}  # noqa: E731
    everything = {world.secret["source_id"], world.loose["source_id"], world.open["source_id"]}
    assert ids(world.boss) == everything
    assert ids(world.bob) == ids(world.alice) == {world.open["source_id"]}
    # Un autre administrateur n'est pas le propriétaire.
    other = someone(world, "second", str(uuid4()), "admin")
    assert ids(other) == {world.open["source_id"]}
    assert world.patch(f"/exclusives/{world.secret['source_id']}", headers=other, json={"title": "volé"}).status_code == 404


def test_nothing_works_by_direct_id(world):
    i = world.secret["source_id"]
    gets = [f"/stream/exclusive/{i}", f"/stream/exclusive/{i}?quality=standard", f"/tracks/exclusive/{i}", f"/tracks/exclusive/{i}/credits", f"/exclusives/{i}/versions",
            f"/karaoke/exclusive/{i}", f"/analysis/exclusive/{i}", f"/stream/exclusive/{i}/karaoke/vocals", f"/djradio/exclusive/{i}", f"/moments/exclusive/{i}",
            f"/stream/exclusive/%{ord(i[0]):02x}{i[1:]}", f"/exclusives/cover/{i}", f"/exclusives/cover/{i}?k=0", "/artists/exclusive/zecki",
            "/artists/exclusive/zecki/exclusives", "/artists/exclusive/zecki/discography", "/artists/exclusive/zecki/personas", "/artists/%65xclusive/zecki/discography",
            "/lyrics?artist=Zecki&title=Chambre%20noire"]
    token = world.bob["Authorization"].split()[1]
    for path in gets:
        assert world.get(path, headers=world.bob).status_code == 404, path
        assert clean(world.get(path, headers=world.bob).text, world), path
    # Une balise <audio> passe son jeton dans l'adresse.
    assert world.get(f"/stream/exclusive/{i}?token={token}").status_code == 404
    assert world.get(f"/stream/exclusive/{i}").status_code == 401
    for path, body in [(f"/stream/exclusive/{i}/prepare", None), (f"/karaoke/exclusive/{i}", None), ("/library/track", {"source": "exclusive", "source_id": i}),
                       ("/me/shares", {"kind": "track", "source": "exclusive", "id": i}), ("/karaoke/prepare", {"tracks": [{"source": "exclusive", "source_id": i}]})]:
        assert world.post(path, headers=world.bob, json=body).status_code == 404, path
    # Le même identifiant écrit autrement dans le corps.
    raw = '{"source":"exclusive","source_id":"' + "".join(f"\\u{ord(c):04x}" for c in i) + '"}'
    assert world.post("/library/track", headers={**world.bob, "Content-Type": "application/json"}, content=raw).status_code == 404


def test_an_allowed_account_sees_plays_and_can_be_removed(world):
    i = world.secret["source_id"]
    allow(world, ALICE)
    listed = {t["source_id"]: t for t in world.get("/exclusives", headers=world.alice).json()["tracks"]}
    assert i in listed and world.get(f"/stream/exclusive/{i}", headers=world.alice).content == AUDIO
    assert world.get("/artists/exclusive/zecki/exclusives", headers=world.alice).json()["tracks"]
    # Pochette : l'adresse reçue porte sa signature, celle d'avant le réglage ne marche plus.
    cover = listed[i]["cover_url"]
    assert "k=" in cover and world.get(cover).status_code == 200 and "public" not in world.get(cover).headers["cache-control"]
    assert world.get(f"/stream/exclusive/{i}", headers=world.bob).status_code == 404
    allow(world)
    assert world.get(f"/stream/exclusive/{i}", headers=world.alice).status_code == 404
    assert world.get(cover).status_code == 404
    allow(world, private=False)
    assert world.get(f"/stream/exclusive/{i}", headers=world.bob).status_code == 200


def test_only_the_owner_changes_the_setting(world):
    other = someone(world, "second", str(uuid4()), "admin")
    allow(world, ALICE)
    for who in (world.alice, world.bob, other):
        assert world.get("/exclusives/privacy", headers=who).status_code == 403
        assert world.put("/exclusives/privacy/exclusive/strano", headers=who, json={"private": True}).status_code == 403
        assert world.put("/exclusives/privacy/exclusive/zecki", headers=who, json={"private": False}).status_code in (403, 404)
    got = world.get("/exclusives/privacy", headers=world.boss).json()["artists"]
    assert got == [{"source": "exclusive", "source_id": "zecki", "private": True, "accounts": [{"uid": ALICE, "name": "x"}]}]
    assert world.put("/exclusives/privacy/exclusive/inconnu", headers=world.boss, json={"private": True}).status_code == 404
    # Redémarrer le serveur ne remet pas en privé ce que le propriétaire a ouvert.
    allow(world, private=False)
    schema = (world.deps.settings.database_path.parent / "x", __import__("app.db.database", fromlist=["x"])._SCHEMA_PATH.read_text(encoding="utf-8"))[1]
    world.portal.call(world.deps.repo._db.conn.executescript, schema)
    assert world.get("/exclusives/privacy", headers=world.boss).json()["artists"] == []


def test_no_answer_of_the_api_mentions_the_artist(world):
    """Le propriétaire écoute, aime, range, partage et invite : on relit ensuite toute l'API comme un ami non autorisé."""
    t = {k: world.secret[k] for k in ("source", "source_id", "title", "artist", "album", "cover_url", "artist_source_id", "duration_seconds")}
    boss = world.boss
    play = {k: t[k] for k in ("title", "artist", "album", "source", "source_id", "cover_url", "artist_source_id", "duration_seconds")}
    # D'anciennes écoutes et un favori de l'ami, d'avant le passage en privé.
    allow(world, private=False)
    assert world.post("/plays", headers=world.bob, json={"plays": [play]}).status_code == 201
    user = {a["display_name"].lower(): a["user_id"] for a in world.portal.call(_rows, world, "SELECT display_name, user_id FROM app_accounts")}["bob"]
    for kind, sid, title in (("track", t["source_id"], t["title"]), ("artist", "zecki", "Zecki")):
        world.portal.call(_rows, world, "INSERT INTO library (user_id, kind, source, source_id, title, subtitle, cover_url, added_at) VALUES (?, ?, 'exclusive', ?, ?, 'Zecki • Disque caché', ?, '2026-01-01T00:00:00+00:00')",
                          (user, kind, sid, title, t["cover_url"]))
    world.portal.call(_rows, world, "INSERT INTO history (user_id, source, source_id, title, subtitle, cover_url, viewed_at) VALUES (?, 'exclusive', ?, ?, 'Zecki • Disque caché', ?, '2026-01-01T00:00:00+00:00')",
                      (user, t["source_id"], t["title"], t["cover_url"]))
    world.get(f"/tracks/exclusive/{t['source_id']}", headers=world.bob)
    mine = world.post("/me/playlists", headers=world.bob, json={"name": "Ma liste"}).json()["id"]
    assert world.post(f"/me/playlists/{mine}/tracks", headers=world.bob, json={"tracks": [t]}).status_code < 300
    allow(world, ALICE)

    world.fake.scrobbles.clear()
    assert world.post("/plays", headers=boss, json={"plays": [play]}).json() == {"added": 1}
    assert world.post("/plays/now", headers=boss, json={k: v for k, v in play.items()}).status_code == 204
    assert world.fake.scrobbles == [], "rien ne part vers Last.fm"
    playlist = world.post("/me/playlists", headers=boss, json={"name": "Partagée"}).json()["id"]
    world.patch(f"/me/playlists/{playlist}", headers=boss, json={"visibility": "friends"})
    assert world.post(f"/me/playlists/{playlist}/tracks", headers=boss, json={"tracks": [t, {"source": "deezer", "source_id": "1", "title": "Grabba", "artist": "Ziak"}]}).status_code < 300
    share = world.post("/me/shares", headers=boss, json={"kind": "playlist", "id": str(playlist)}).json()
    link = world.post("/me/public-link", headers=boss).json()["token"]
    code = world.post("/party", headers=boss, json={"name": "Soirée"}).json()["code"]
    world.post(f"/party/{code}/state", headers=boss, json={"track": t, "position": 0, "paused": False, "queue": [t]})
    world.post(f"/party/{code}/join", headers=world.bob, json={})
    ids = {a["display_name"].lower(): a["id"] for a in world.get("/admin/accounts", headers=boss).json()}

    values = {"token": share["token"], "playlist_id": playlist, "code": code, "account_id": ids["boss"], "kind": "track"}
    paths = ["/s/" + share["token"], "/shares/" + share["token"], f"/p/{link}/now", f"/me/playlists/{mine}", "/exclusives"]
    for path, spec in world.app.openapi()["paths"].items():
        names = re.findall(r"{(\w+)}", path)
        if path.startswith(OUTSIDE):
            continue
        if "get" in spec and all(n in values for n in names):
            paths.append(path.format(**values))
    for kind in ("track", "artist", "album"):
        paths.append(f"/library/{kind}")
    answered = 0
    for path in paths:
        for headers in (world.bob, {}):
            try:
                r = world.get(path, headers=headers, follow_redirects=False)
            except Exception:  # noqa: BLE001 — une source extérieure absente des tests
                continue
            answered += r.status_code == 200
            if "zecki" in path or path.startswith("/web"):
                continue
            assert clean(r.text, world), f"{path} → {r.text[:600]}"
    assert answered > 40
    # L'ami voit toujours l'ami, la playlist et ses autres titres ; dans la session, la place est gardée.
    assert [f["now_playing"] for f in world.get("/friends", headers=world.bob).json()] == [None]
    assert [e["track"]["title"] for e in world.get(f"/me/playlists/{playlist}", headers=world.bob).json()["entries"]] == ["Grabba"]
    assert "Titre privé" in world.get(f"/party/{code}", headers=world.bob).text
    # Et l'invité autorisé, lui, voit tout.
    assert "Chambre noire" in world.get("/friends", headers=world.alice).text
    assert len(world.get(f"/me/playlists/{playlist}", headers=boss).json()["entries"]) == 2


def test_artists_whose_tracks_are_only_in_albums_are_listed_apart(world):
    r = world.post("/exclusives", params={"title": "Pression", "artist": "Ziak", "artist_source": "deezer", "artist_source_id": "9", "album": "Essonne", "track_number": 3,
                                         "kind": "titre", "filename": "a.mp3"}, content=AUDIO + b"1", headers={**world.boss, "Content-Type": "audio/mpeg"})
    assert r.status_code == 201
    got = world.get("/exclusives", headers=world.bob).json()
    assert [t["title"] for t in got["tracks"]] == ["Libre"] and [t["title"] for t in got["album_tracks"]] == ["Pression"]
