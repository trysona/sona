"""Sona Connect : reprise d'un appareil à l'autre, télécommande, transfert."""

from app.services import connect
from tests.test_party import client, login  # noqa: F401

TRACK = {"source": "deezer", "source_id": "1", "title": "Titre", "artist": "Artiste", "duration_seconds": 200}
NEXT = {"source": "deezer", "source_id": "2", "title": "Suivant", "artist": "Artiste"}


def sync(client, headers, device, name, kind="web", state=None, claim=False):
    body = {"device_id": device, "name": name, "kind": kind, "state": state, "claim": claim}
    response = client.post("/connect/sync", headers=headers, json=body)
    assert response.status_code == 200, response.text
    return response.json()


def test_resume_on_another_device(client, monkeypatch):
    me = login(client, "alice")
    clock = [1000.0]
    monkeypatch.setattr(connect, "_now", lambda: clock[0])
    sync(client, me, "iphone-123", "iPhone", "iphone",
         {"queue": [TRACK, NEXT], "index": 0, "position": 30, "paused": False, "name": "Mix"})
    clock[0] += 10
    seen = sync(client, me, "web-abcdef", "Chrome")
    session = seen["session"]
    assert session["device_name"] == "iPhone" and session["track"]["title"] == "Titre"
    assert session["position"] == 40 and not session["paused"]
    assert seen["active_device_id"] == "iphone-123"
    assert {d["name"] for d in seen["devices"]} == {"iPhone", "Chrome"}
    # L'iPhone se met en pause : la session garde la position.
    sync(client, me, "iphone-123", "iPhone", "iphone",
         {"queue": [TRACK, NEXT], "index": 0, "position": 41, "paused": True})
    clock[0] += 100
    later = sync(client, me, "web-abcdef", "Chrome")
    assert later["session"]["position"] == 41 and later["session"]["paused"]
    assert later["active_device_id"] is None


def test_remote_commands_and_transfer(client):
    me = login(client, "alice")
    sync(client, me, "iphone-123", "iPhone", "iphone", {"queue": [TRACK], "position": 12, "paused": False})
    sync(client, me, "web-abcdef", "Chrome")
    assert client.post("/connect/command", headers=me, json={
        "device_id": "web-abcdef", "target": "iphone-123", "action": "pause"}).status_code == 204
    got = sync(client, me, "iphone-123", "iPhone", "iphone", {"queue": [TRACK], "position": 13, "paused": False})
    assert got["commands"] == [{"action": "pause"}]  # simple pause : pas de « Lecture passée sur… »
    # « Écouter ici » sur le PC : le PC reçoit la file et la position ; l'iPhone continue tant que le PC ne joue pas.
    assert client.post("/connect/command", headers=me, json={
        "device_id": "web-abcdef", "target": "web-abcdef", "action": "transfer"}).status_code == 204
    web = sync(client, me, "web-abcdef", "Chrome")
    transfer = web["commands"][0]
    assert transfer["action"] == "transfer" and transfer["queue"][0]["title"] == "Titre" and transfer["position"] >= 13
    iphone = sync(client, me, "iphone-123", "iPhone", "iphone", {"queue": [TRACK], "position": 13, "paused": False})
    assert iphone["commands"] == [] and iphone["session"]["device_id"] == "iphone-123"
    played = sync(client, me, "web-abcdef", "Chrome", state={"queue": transfer["queue"], "position": 13, "paused": False})
    assert played["session"]["device_id"] == "web-abcdef"
    iphone = sync(client, me, "iphone-123", "iPhone", "iphone", {"queue": [TRACK], "position": 14, "paused": True})
    assert [c["action"] for c in iphone["commands"]] == ["pause"]
    assert client.post("/connect/command", headers=me, json={
        "device_id": "web-abcdef", "target": "nope-000000", "action": "pause"}).status_code == 404
    assert client.post("/connect/command", headers=me, json={
        "device_id": "web-abcdef", "target": "iphone-123", "action": "explode"}).status_code == 422


def test_claim_pauses_other_devices_and_accounts_are_separate(client):
    me, bob = login(client, "alice"), login(client, "bob")
    sync(client, me, "iphone-123", "iPhone", "iphone", {"queue": [TRACK], "paused": False})
    sync(client, me, "web-abcdef", "Chrome", state={"queue": [NEXT], "paused": False}, claim=True)
    got = sync(client, me, "iphone-123", "iPhone", "iphone", {"queue": [TRACK], "paused": True})
    assert [c["action"] for c in got["commands"]] == ["pause"]
    assert sync(client, bob, "web-bobbob", "Firefox")["session"] is None


def test_pausing_the_pc_keeps_it_as_the_remote_target(client):
    """Mettre le PC en pause depuis l'iPhone (lui aussi en pause) : la
    lecture reste celle du PC — l'iPhone garde sa télécommande."""
    me = login(client, "alice")
    sync(client, me, "iphone-123", "iPhone", "iphone", {"queue": [NEXT], "position": 5, "paused": True})
    sync(client, me, "web-abcdef", "Chrome", state={"queue": [TRACK], "position": 20, "paused": False}, claim=True)
    sync(client, me, "web-abcdef", "Chrome", state={"queue": [TRACK], "position": 21, "paused": True})
    seen = sync(client, me, "iphone-123", "iPhone", "iphone", {"queue": [NEXT], "position": 5, "paused": True})
    assert seen["session"]["device_id"] == "web-abcdef" and seen["session"]["paused"]
    assert seen["session"]["track"]["title"] == "Titre"


def test_windows_app_is_a_connect_device_the_iphone_can_drive(client):
    """Sona pour Windows se signale en `desktop` : l'iPhone le voit et le pilote."""
    me = login(client, "alice")
    sync(client, me, "desk-abcdef", "PC du salon", "desktop", {"queue": [TRACK], "position": 3, "paused": False}, claim=True)
    seen = sync(client, me, "iphone-123", "iPhone", "iphone")
    pc = next(d for d in seen["devices"] if d["id"] == "desk-abcdef")
    assert pc["kind"] == "desktop" and pc["playing"]
    response = client.post("/connect/command", headers=me,
                           json={"device_id": "iphone-123", "target": "desk-abcdef", "action": "pause"})
    assert response.status_code == 204
    got = sync(client, me, "desk-abcdef", "PC du salon", "desktop", {"queue": [TRACK], "position": 4, "paused": False})
    assert [c["action"] for c in got["commands"]] == ["pause"]


def test_quest_headset_is_a_connect_device(client):
    me = login(client, "alice")
    sync(client, me, "iphone-123", "iPhone", "iphone", {"queue": [TRACK], "position": 3, "paused": False})
    got = sync(client, me, "quest-abcdef", "Meta Quest 3", "quest")
    headset = next(d for d in got["devices"] if d["id"] == "quest-abcdef")
    assert headset["kind"] == "quest" and headset["is_me"]
    # Le casque se pilote comme n'importe quel appareil : l'iPhone lui envoie une commande.
    response = client.post("/connect/command", headers=me,
                           json={"device_id": "iphone-123", "target": "quest-abcdef", "action": "pause"})
    assert response.status_code == 204
    got = sync(client, me, "quest-abcdef", "Meta Quest 3", "quest")
    assert [c["action"] for c in got["commands"]] == ["pause"]


def test_android_tv_is_a_connect_device(client):
    """Sona pour Android TV (tv/) se signale en `tv` : l'iPhone le voit, le pilote, et il reste dans « Appareils »."""
    me = login(client, "alice")
    sync(client, me, "iphone-123", "iPhone", "iphone", {"queue": [TRACK], "position": 3, "paused": False})
    got = sync(client, me, "tv-abcdef123456", "Android TV · Salon", "tv")
    screen = next(d for d in got["devices"] if d["id"] == "tv-abcdef123456")
    assert screen["kind"] == "tv" and screen["is_me"]
    response = client.post("/connect/command", headers=me,
                           json={"device_id": "iphone-123", "target": "tv-abcdef123456", "action": "pause"})
    assert response.status_code == 204
    got = sync(client, me, "tv-abcdef123456", "Android TV · Salon", "tv")
    assert [c["action"] for c in got["commands"]] == ["pause"]


def test_unknown_device_kind_is_refused(client):
    me = login(client, "alice")
    response = client.post("/connect/sync", headers=me, json={"device_id": "toaster-1", "name": "Grille-pain", "kind": "toaster"})
    assert response.status_code == 422


def test_waiting_device_is_woken_by_a_command():
    import asyncio
    import time as clock

    async def scenario():
        connect.sync(1, "web-abcdef", "Chrome", "web", None)
        connect.sync(1, "iphone-123", "iPhone", "iphone", {"queue": [TRACK], "paused": False})
        started = clock.monotonic()
        waiting = asyncio.create_task(connect.sync_wait(1, "web-abcdef", "Chrome", "web", None, wait=10))
        await asyncio.sleep(0.05)
        assert connect.command(1, "iphone-123", "web-abcdef", "pause")
        result = await waiting
        return clock.monotonic() - started, result

    elapsed, result = asyncio.run(scenario())
    assert elapsed < 1 and [c["action"] for c in result["commands"]] == ["pause"]


def test_waiting_device_stays_reachable_for_the_whole_wait(monkeypatch):
    """Les apps attendent 25 s, presque le délai de « connecté » : l'appareil ne doit pas disparaître entre-temps."""
    import asyncio

    now = [1000.0]
    monkeypatch.setattr(connect, "_now", lambda: now[0])

    async def scenario():
        connect.sync(1, "iphone-123", "iPhone", "iphone", {"queue": [TRACK], "paused": False})
        waiting = asyncio.create_task(connect.sync_wait(1, "web-abcdef", "Chrome", "web", None, wait=10))
        await asyncio.sleep(0.05)
        now[0] += 20
        assert connect.command(1, "iphone-123", "web-abcdef", "pause")
        await waiting
        now[0] += 40  # plus aucune nouvelle : cette fois il est bien parti
        assert not connect.command(1, "iphone-123", "web-abcdef", "pause")

    asyncio.run(scenario())


def test_transfer_with_nothing_to_play_says_so(client):
    me = login(client, "alice")
    sync(client, me, "iphone-123", "iPhone", "iphone")
    sync(client, me, "web-abcdef", "Chrome")
    got = client.post("/connect/command", headers=me,
                      json={"device_id": "iphone-123", "target": "web-abcdef", "action": "transfer"})
    assert got.status_code == 409 and "Lance" in got.json()["detail"]


def test_waiting_device_is_woken_when_playback_moves():
    import asyncio

    async def scenario():
        connect.sync(1, "iphone-123", "iPhone", "iphone", None)
        waiting = asyncio.create_task(connect.sync_wait(1, "iphone-123", "iPhone", "iphone", None, wait=10))
        await asyncio.sleep(0.05)
        connect.sync(1, "web-abcdef", "Chrome", "web", {"queue": [TRACK], "paused": False}, claim=True)
        return await asyncio.wait_for(waiting, 2)

    result = asyncio.run(scenario())
    assert result["session"]["device_id"] == "web-abcdef" and result["active_device_id"] == "web-abcdef"


def test_each_device_reports_its_own_position(client, monkeypatch):
    """Le PC se pilote avec sa propre lecture, même quand la session du
    compte est celle de l'iPhone."""
    me = login(client, "alice")
    clock = [1000.0]
    monkeypatch.setattr(connect, "_now", lambda: clock[0])
    sync(client, me, "desktop-pc1234", "PC du salon", "desktop", {"queue": [TRACK], "position": 50, "paused": False})
    sync(client, me, "iphone-123", "iPhone", "iphone", {"queue": [NEXT], "position": 5, "paused": False}, claim=True)
    clock[0] += 4
    seen = sync(client, me, "iphone-123", "iPhone", "iphone", {"queue": [NEXT], "position": 9, "paused": False})
    pc = next(d for d in seen["devices"] if d["id"] == "desktop-pc1234")
    assert seen["session"]["device_id"] == "iphone-123"
    # Mis en pause par la prise de main de l'iPhone : position figée.
    assert pc["track"]["title"] == "Titre" and pc["position"] == 50 and pc["online"]


def test_saved_devices_stay_listed_when_offline(client, monkeypatch):
    me, bob = login(client, "alice"), login(client, "bob")
    clock = [1000.0]
    monkeypatch.setattr(connect, "_now", lambda: clock[0])
    # Jamais vu sur ce compte : refusé.
    assert client.post("/connect/saved", headers=me, json={"device_id": "desktop-pc1234"}).status_code == 404
    sync(client, me, "desktop-pc1234", "PC du salon", "desktop", {"queue": [TRACK], "position": 10, "paused": False})
    saved = client.post("/connect/saved", headers=me, json={"device_id": "desktop-pc1234"})
    assert saved.status_code == 200, saved.text
    item = saved.json()
    assert item["name"] == "PC du salon" and item["kind"] == "desktop" and item["online"] and item["playing"]
    # Un autre compte ne le voit pas et ne peut pas l'enregistrer.
    assert client.get("/connect/saved", headers=bob).json() == []
    assert client.post("/connect/saved", headers=bob, json={"device_id": "desktop-pc1234"}).status_code == 404
    # PC éteint : toujours là, hors ligne ; même après l'oubli de Sona Connect (24 h).
    clock[0] += 60
    listed = client.get("/connect/saved", headers=me).json()
    assert [d["id"] for d in listed] == ["desktop-pc1234"] and not listed[0]["online"] and not listed[0]["playing"]
    clock[0] += 2 * 24 * 3600
    listed = client.get("/connect/saved", headers=me).json()
    assert listed[0]["name"] == "PC du salon" and listed[0]["seen_seconds"] is None
    # Rallumé : de nouveau en ligne et pilotable.
    sync(client, me, "desktop-pc1234", "PC du salon", "desktop")
    assert client.get("/connect/saved", headers=me).json()[0]["online"]
    assert client.delete("/connect/saved/desktop-pc1234", headers=me).status_code == 204
    assert client.get("/connect/saved", headers=me).json() == []


def test_pc_registers_itself_and_stays_forgotten(client):
    """Sona pour Windows s'inscrit tout seul dans « Appareils » ; oublié, il
    ne revient pas tout seul (seulement si on l'ajoute de nouveau)."""
    me = login(client, "alice")
    sync(client, me, "web-abcdef", "Chrome")
    assert client.get("/connect/saved", headers=me).json() == []
    sync(client, me, "desktop-pc1234", "PC du salon", "desktop")
    assert [d["name"] for d in client.get("/connect/saved", headers=me).json()] == ["PC du salon"]
    assert client.delete("/connect/saved/desktop-pc1234", headers=me).status_code == 204
    connect.autosaved.clear()  # comme après un redémarrage du serveur
    sync(client, me, "desktop-pc1234", "PC du salon", "desktop")
    assert client.get("/connect/saved", headers=me).json() == []
    assert client.post("/connect/saved", headers=me, json={"device_id": "desktop-pc1234"}).status_code == 200
    assert len(client.get("/connect/saved", headers=me).json()) == 1


def test_rename_a_saved_device(client):
    me = login(client, "alice")
    sync(client, me, "desktop-pc1234", "DESKTOP-8F3K", "desktop")
    renamed = client.patch("/connect/saved/desktop-pc1234", headers=me, json={"name": "  Bureau  "})
    assert renamed.status_code == 200 and renamed.json()["name"] == "Bureau" and renamed.json()["renamed"]
    assert client.get("/connect/saved", headers=me).json()[0]["name"] == "Bureau"
    back = client.patch("/connect/saved/desktop-pc1234", headers=me, json={"name": ""}).json()
    assert back["name"] == "DESKTOP-8F3K" and not back["renamed"]
    assert client.patch("/connect/saved/nope-000000", headers=me, json={"name": "X"}).status_code == 404


def test_full_remote_options_and_queue(client):
    me = login(client, "alice")
    state = {"queue": [TRACK, NEXT], "index": 0, "position": 3, "paused": False, "name": "Mix",
             "shuffle": True, "repeat": "one", "liked": False}
    sync(client, me, "desktop-pc1234", "PC", "desktop", state)
    phone = sync(client, me, "iphone-123", "iPhone", "iphone")
    pc = next(d for d in phone["devices"] if d["id"] == "desktop-pc1234")
    assert pc["shuffle"] is True and pc["repeat"] == "one" and pc["liked"] is False and pc["clip"] is None
    # Le clip joue sur le PC : la télécommande sait que sa position est celle du clip, et la hauteur à demander.
    sync(client, me, "desktop-pc1234", "PC", "desktop", {**state, "clip": 1080})
    pc = next(d for d in sync(client, me, "iphone-123", "iPhone", "iphone")["devices"] if d["id"] == "desktop-pc1234")
    assert pc["clip"] == 1080
    assert client.post("/connect/sync", headers=me, json={"device_id": "desktop-pc1234", "name": "PC", "kind": "desktop", "state": {**state, "clip": 0}}).status_code == 422
    queue = client.get("/connect/devices/desktop-pc1234/queue", headers=me).json()
    assert queue["index"] == 0 and queue["name"] == "Mix" and [t["title"] for t in queue["queue"]] == ["Titre", "Suivant"]
    for action, extra in (("shuffle", {}), ("repeat", {}), ("like", {}), ("play_index", {"index": 1}), ("clip", {"on": True})):
        sent = client.post("/connect/command", headers=me, json={"device_id": "iphone-123", "target": "desktop-pc1234",
                                                                  "action": action, **extra})
        assert sent.status_code == 204, sent.text
    got = sync(client, me, "desktop-pc1234", "PC", "desktop", state)
    assert [c["action"] for c in got["commands"]] == ["shuffle", "repeat", "like", "play_index", "clip"]
    assert got["commands"][-2]["index"] == 1 and got["commands"][-1]["on"] is True   # lancer le clip depuis le téléphone
    assert client.get("/connect/devices/nope-000000/queue", headers=me).status_code == 404


def test_play_tracks_on_another_device(client):
    """Un titre choisi sur l'iPhone se lance sur le PC piloté."""
    me = login(client, "alice")
    sync(client, me, "desktop-pc1234", "PC", "desktop")
    sync(client, me, "iphone-123", "iPhone", "iphone")
    body = {"device_id": "iphone-123", "target": "desktop-pc1234", "action": "play_tracks",
            "queue": [TRACK, NEXT], "index": 7, "name": "Recherche"}
    assert client.post("/connect/command", headers=me, json=body).status_code == 204
    got = sync(client, me, "desktop-pc1234", "PC", "desktop")["commands"][0]
    assert got["action"] == "play_tracks" and got["index"] == 1 and got["name"] == "Recherche"
    assert [t["title"] for t in got["queue"]] == ["Titre", "Suivant"]
    empty = {"device_id": "iphone-123", "target": "desktop-pc1234", "action": "play_tracks"}
    assert client.post("/connect/command", headers=me, json=empty).status_code == 422


def test_two_players_do_not_steal_the_session_from_each_other(client):
    me = login(client, "alice")
    sync(client, me, "web-abcdef", "Chrome", state={"queue": [TRACK], "paused": False}, claim=True)
    for _ in range(3):
        seen = sync(client, me, "iphone-123", "iPhone", "iphone", {"queue": [NEXT], "paused": False})
        assert seen["session"]["device_id"] == "web-abcdef"
    taken = sync(client, me, "iphone-123", "iPhone", "iphone", {"queue": [NEXT], "paused": False}, claim=True)
    assert taken["session"]["device_id"] == "iphone-123"


def test_position_freezes_when_the_player_vanishes(client, monkeypatch):
    clock = [1000.0]
    monkeypatch.setattr(connect, "_now", lambda: clock[0])
    me = login(client, "alice")
    sync(client, me, "web-abcdef", "Chrome", state={"queue": [TRACK], "position": 30, "paused": False})
    clock[0] += 3600
    seen = sync(client, me, "iphone-123", "iPhone", "iphone")
    assert seen["session"]["position"] == 30 and seen["session"]["paused"]


def test_a_cd_is_driven_remotely_but_never_becomes_the_session(client):
    me = login(client, "alice")
    sync(client, me, "web-abcdef", "Chrome", state={"queue": [TRACK], "paused": False})
    seen = sync(client, me, "web-abcdef", "Chrome", state={"queue": [NEXT | {"source": "cd"}], "paused": False}, claim=True)
    assert seen["session"]["track"]["title"] == TRACK["title"] and seen["session"]["paused"]
    assert seen["devices"][0]["track"]["source"] == "cd"


def test_loading_closing_and_remote_pause(monkeypatch):
    """Un titre qui charge n'avance pas, une page fermée disparaît tout de suite, une simple pause ne dit pas d'où."""
    now = [1000.0]
    monkeypatch.setattr(connect, "_now", lambda: now[0])
    playing = {"queue": [TRACK], "paused": False, "position": 0}
    connect.sync(1, "web-abcdef", "Chrome", "web", playing | {"buffering": True})
    now[0] += 10
    seen = connect.sync(1, "iphone-123", "iPhone", "iphone", None)
    assert seen["session"]["position"] == 0 and seen["session"]["buffering"]
    connect.command(1, "iphone-123", "web-abcdef", "pause")
    (order,) = connect.sync(1, "web-abcdef", "Chrome", "web", playing)["commands"]
    assert order == {"action": "pause"}
    now[0] += 5
    connect.bye(1, "web-abcdef")
    now[0] += 5
    seen = connect.sync(1, "iphone-123", "iPhone", "iphone", None)
    assert [d["id"] for d in seen["devices"]] == ["iphone-123"]
    assert seen["session"]["paused"] and seen["session"]["position"] == 5


def test_a_lost_pause_is_sent_again_until_the_device_is_quiet(client):
    """La TV prend la main mais la pause se perd en route : le téléphone jouait en même temps qu'elle."""
    me = login(client, "alice")
    playing = {"queue": [TRACK], "paused": False}
    sync(client, me, "web-iphone", "Safari · iPhone", state=playing, claim=True)
    sync(client, me, "tv-salon1", "MIBOX4", "tv", playing, claim=True)
    assert [c["action"] for c in sync(client, me, "web-iphone", "Safari · iPhone", state=playing)["commands"]] == ["pause"]  # perdue
    assert [c["action"] for c in sync(client, me, "web-iphone", "Safari · iPhone", state=playing)["commands"]] == ["pause"]
    sync(client, me, "web-iphone", "Safari · iPhone", state=playing | {"paused": True})
    assert sync(client, me, "web-iphone", "Safari · iPhone", state=playing | {"paused": True})["commands"] == []
    # Relancé ici à la main : on ne le fait plus taire, c'est la TV qui s'arrête.
    assert sync(client, me, "web-iphone", "Safari · iPhone", state=playing, claim=True)["commands"] == []
    assert sync(client, me, "web-iphone", "Safari · iPhone", state=playing)["commands"] == []
    assert [c["action"] for c in sync(client, me, "tv-salon1", "MIBOX4", "tv", playing)["commands"]] == ["pause"]


def test_an_abandoned_wait_does_not_swallow_commands():
    """Téléphone sorti de veille : son ancienne attente est encore ouverte ici, mais plus personne ne la lit."""
    import asyncio

    async def scenario():
        connect.sync(1, "tv-salon1", "MIBOX4", "tv", None)
        old = asyncio.create_task(connect.sync_wait(1, "web-iphone", "Safari", "web", None, wait=5))
        await asyncio.sleep(0.02)
        new = asyncio.create_task(connect.sync_wait(1, "web-iphone", "Safari", "web", None, wait=5))
        await asyncio.sleep(0.02)
        assert connect.command(1, "tv-salon1", "web-iphone", "pause")
        results = await asyncio.gather(old, new)

        async def gone():
            return True
        alone = asyncio.create_task(connect.sync_wait(1, "web-iphone", "Safari", "web", None, wait=5, dropped=gone))
        await asyncio.sleep(0.02)
        assert connect.command(1, "tv-salon1", "web-iphone", "next")
        return [*results, await alone, connect.sync(1, "web-iphone", "Safari", "web", None)]

    old, new, dropped, after = asyncio.run(scenario())
    assert old["commands"] == [] and [c["action"] for c in new["commands"]] == ["pause"]
    assert dropped["commands"] == [] and [c["action"] for c in after["commands"]] == ["next"]
