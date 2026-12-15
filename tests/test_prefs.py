"""Préférences du compte partagées entre ses appareils."""

from tests.test_party import client, login  # noqa: F401


def test_prefs_are_shared_and_last_write_wins(client):
    me = login(client, "alice")
    assert client.get("/prefs", headers=me).json() == {"prefs": {}}
    pins = [{"kind": "album", "source": "deezer", "id": "1", "title": "Un"}]
    first = client.put("/prefs/pins", headers=me, json={"value": pins})
    assert first.status_code == 200 and first.json()["value"] == pins
    second = client.put("/prefs/pins", headers=me, json={"value": []})
    assert second.json()["updated_at"] > first.json()["updated_at"]
    assert client.get("/prefs", headers=me).json()["prefs"]["pins"]["value"] == []
    # Chaque compte a les siennes ; une clé inconnue est refusée.
    other = login(client, "bob")
    assert client.get("/prefs", headers=other).json() == {"prefs": {}}
    assert client.put("/prefs/nimporte", headers=me, json={"value": 1}).status_code == 404
    assert client.put("/prefs/pins", headers=me, json={"value": "x" * 70000}).status_code == 413
