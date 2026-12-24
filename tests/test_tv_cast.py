"""« Écouter sur la TV / PS5 » : association par code, lecture, commandes,
session rouverte quand YouTube l'a expirée."""

from __future__ import annotations

import httpx

from app.services import tv_cast
from tests.test_party import client, login  # noqa: F401

TRACK = {"source": "deezer", "source_id": "1", "title": "Room", "artist": "Ziak"}
VIDEO = "abcdefghijk"


class FakeYouTube:
    """Faux serveur Lounge : association, jetons, sessions et commandes."""

    def __init__(self):
        self.commands: list[tuple[str, dict]] = []
        self.binds = 0
        self.expire_next_command = False
        self.events = ""
        self.open = True  # l'appli YouTube est ouverte sur l'écran

    def handler(self, request: httpx.Request) -> httpx.Response:
        path = request.url.path
        form = dict(httpx.QueryParams(request.content.decode()))
        if path.endswith("/pairing/get_screen"):
            if form.get("pairing_code") != "123456789012":
                return httpx.Response(404)
            return httpx.Response(200, json={"screen": {"screenId": "ps5", "name": "PS5 du salon", "loungeToken": "t1"}})
        if path.endswith("/pairing/get_lounge_token_batch"):
            return httpx.Response(200, json={"screens": [{"screenId": "ps5", "loungeToken": "t2"}]})
        if path.endswith("/bc/bind") and "SID" not in request.url.params:
            self.binds += 1
            # Comme YouTube : un tableau étalé sur plusieurs lignes.
            devices = '[{\\"type\\":\\"LOUNGE_SCREEN\\"}]' if self.open else "[]"
            return httpx.Response(200, text=(
                '99\n[[0,["c","SID1","",8]]\n,[1,["S","GS1"]]\n,[2,["loungeStatus",{"devices":"' + devices + '"}]]\n]\n'
            ))
        if path.endswith("/pairing/get_screen_availability"):
            return httpx.Response(200, json={"screens": [{"status": "online" if self.open else "offline"}]})
        if path.endswith("/bc/bind") and request.method == "GET":
            # Flux d'événements de l'écran (l'écoute de l'état).
            return httpx.Response(200, text=self.events)
        if path.endswith("/bc/bind"):
            if self.expire_next_command:
                self.expire_next_command = False
                return httpx.Response(401, text="Expired")
            if form.get("TYPE") == "terminate":
                self.commands.append(("terminate", {}))
                return httpx.Response(200)
            self.commands.append((form["req0__sc"], {k[5:]: v for k, v in form.items() if k.startswith("req0_") and k != "req0__sc"}))
            return httpx.Response(200)
        return httpx.Response(404)


def test_pair_play_and_control(client, monkeypatch):
    youtube = FakeYouTube()
    monkeypatch.setattr(tv_cast, "_http", lambda timeout=15: httpx.AsyncClient(transport=httpx.MockTransport(youtube.handler)))

    async def known_video(repo, track, cookies_file=None):
        return VIDEO

    monkeypatch.setattr(tv_cast, "video_id_for", known_video)
    me = login(client, "alice")

    assert client.post("/tv/pair", headers=me, json={"code": "1111 2222"}).status_code == 400
    paired = client.post("/tv/pair", headers=me, json={"code": "1234 5678 9012"}).json()
    assert paired == {"screen_id": "ps5", "name": "PS5 du salon"}
    assert [s["name"] for s in client.get("/tv", headers=me).json()] == ["PS5 du salon"]

    got = client.post("/tv/ps5/play", headers=me, json={"tracks": [TRACK]})
    assert got.status_code == 200 and got.json() == {"video_id": VIDEO}
    assert youtube.commands[0] == ("setPlaylist", {"videoId": VIDEO, "currentTime": "0", "currentIndex": "0"})

    client.post("/tv/ps5/control", headers=me, json={"action": "pause"})
    client.post("/tv/ps5/control", headers=me, json={"action": "seek", "seconds": 42})
    assert youtube.commands[1:] == [("pause", {}), ("seekTo", {"newTime": "42"})]
    assert client.post("/tv/ps5/control", headers=me, json={"action": "explode"}).status_code == 400

    # Session expirée côté YouTube : jeton rafraîchi, session rouverte, commande rejouée.
    youtube.expire_next_command = True
    assert client.post("/tv/ps5/control", headers=me, json={"action": "next"}).status_code == 200
    assert youtube.commands[-1] == ("next", {}) and youtube.binds == 2

    # Un autre compte ne pilote pas cet écran.
    bob = login(client, "bob")
    assert client.post("/tv/ps5/control", headers=bob, json={"action": "play"}).status_code == 502

    client.delete("/tv/ps5", headers=me)
    assert client.get("/tv", headers=me).json() == []


def test_screen_state_and_volume(client, monkeypatch):
    youtube = FakeYouTube()
    youtube.events = (
        '80\n[[2,["nowPlaying",{"videoId":"abcdefghijk","currentTime":"12.5","duration":"200","state":"1"}]],'
        '[3,["onVolumeChanged",{"volume":"35","muted":"false"}]]]\n'
    )
    monkeypatch.setattr(tv_cast, "_http", lambda timeout=15: httpx.AsyncClient(transport=httpx.MockTransport(youtube.handler)))

    async def known_video(repo, track, cookies_file=None):
        return VIDEO

    monkeypatch.setattr(tv_cast, "video_id_for", known_video)
    me = login(client, "alice")
    client.post("/tv/pair", headers=me, json={"code": "1234 5678 9012"})
    client.post("/tv/ps5/play", headers=me, json={"tracks": [TRACK]})

    import time
    for _ in range(40):
        got = client.get("/tv/ps5/state", headers=me).json()
        if got["state"] == "playing":
            break
        time.sleep(0.1)
    assert got["state"] == "playing" and got["duration"] == 200.0 and got["position"] >= 12.5
    assert got["track"] == {"source": "deezer", "source_id": "1"} and got["volume"] == 35

    assert client.post("/tv/ps5/control", headers=me, json={"action": "volume", "volume": 50}).status_code == 200
    assert youtube.commands[-1] == ("setVolume", {"volume": "50"})


def test_events_spread_over_several_lines():
    """YouTube étale ses envois sur plusieurs lignes, coupées n'importe où."""
    session = tv_cast.Session("ps5", "t", sid="s", gsession="g")
    session.feed('200\n[[3,["nowPlaying",{"videoId":"abcdefghijk","currentTime":"5","duration":"200","state":"2"}]]\n')
    assert session.video_id is None  # pas encore entier
    session.feed(',[4,["onVolumeChanged",{"volume":"30"}]]\n]\n')
    assert (session.video_id, session.volume, session.last_event) == ("abcdefghijk", 30, "4")
    # La publicité ne touche pas à la position du titre.
    session.feed('[[5,["onStateChange",{"currentTime":"3","duration":"15","state":"1081"}]]\n,'
                 '[6,["onAdStateChange",{"adState":"1","isSkipEnabled":"true"}]]\n]\n')
    got = session.snapshot()
    assert (got["state"], got["ad"], got["ad_skippable"], got["position"]) == ("buffering", True, True, 5.0)
    session.feed('[[7,["loungeScreenDisconnected",{}]]]')
    assert session.snapshot()["screen"] is False and not session.connected


def test_queue_on_screen(client, monkeypatch):
    """Dix titres d'avance, la file modifiée sans toucher à ce qui reste bon,
    et un écran fermé annoncé au lieu d'envoyer dans le vide."""
    import time

    youtube = FakeYouTube()
    monkeypatch.setattr(tv_cast, "_http", lambda timeout=15: httpx.AsyncClient(transport=httpx.MockTransport(youtube.handler)))

    async def video(repo, track, cookies_file=None):
        return f"video{int(track.source_id):06d}"

    monkeypatch.setattr(tv_cast, "video_id_for", video)
    tracks = [{**TRACK, "source_id": str(i), "title": f"T{i}"} for i in range(20)]
    me = login(client, "alice")
    client.post("/tv/pair", headers=me, json={"code": "1234 5678 9012"})

    def commands(count):
        for _ in range(200):
            if len(youtube.commands) >= count:
                break
            time.sleep(0.02)
        time.sleep(0.1)
        got = [(name, p.get("videoId")) for name, p in youtube.commands]
        youtube.commands.clear()
        return got

    assert client.post("/tv/ps5/play", headers=me, json={"tracks": tracks, "position": 42.7}).status_code == 200
    assert youtube.commands[0][1]["currentTime"] == "42"
    ids = [f"video{i:06d}" for i in range(20)]
    assert commands(11) == [("setPlaylist", ids[0])] + [("addVideo", v) for v in ids[1:11]]

    # L'écran avance tout seul (téléphone en veille) : la file se complète.
    youtube.events = f'60\n[[9,["nowPlaying",{{"videoId":"{ids[3]}","currentTime":"0","duration":"200","state":"1"}}]]\n]\n'
    assert commands(3) == [("addVideo", v) for v in ids[11:14]]
    got = client.get("/tv/ps5/state", headers=me).json()
    assert got["track"]["source_id"] == "3" and got["next"] is True

    wanted = [tracks[4], tracks[15], tracks[5]]
    assert client.put("/tv/ps5/queue", headers=me, json={"tracks": wanted}).status_code == 200
    assert commands(11) == [("removeVideo", v) for v in ids[5:14]] + [("addVideo", ids[15]), ("addVideo", ids[5])]

    assert client.post("/tv/ps5/control", headers=me, json={"action": "stop"}).status_code == 200
    assert commands(2) == [("stopVideo", None), ("terminate", None)]

    youtube.open = False
    refused = client.post("/tv/ps5/play", headers=me, json={"tracks": tracks[:1]})
    assert refused.status_code == 502 and "ouvre l'appli YouTube" in refused.json()["detail"]
    assert youtube.commands == []
