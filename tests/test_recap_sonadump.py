"""Sonadump : paliers de minutes, séries, sessions, titre du mois, pionnier, porte de date et sosie musical
(base SQLite temporaire, faux service de comptes, sans réseau)."""

from __future__ import annotations

import asyncio
import json
from datetime import date, datetime, timedelta, timezone
from types import SimpleNamespace
from zoneinfo import ZoneInfo

import pytest

from app.db.database import Database
from app.db.repository import Play, Repository
from app.providers.base import TrackInfo
from app.services import sonadump, sosie
from tests.social_support import FakeAccounts
from tests.test_stats import AUTH, client  # noqa: F401 (fixture réutilisée)

PARIS = ZoneInfo("Europe/Paris")


def play(when: str, title="Titre", artist="Artiste", seconds=200, **extra) -> Play:
    return Play(played_at=when, title=title, artist=artist, album=None, listened_seconds=seconds, **extra)


# -- Calculs purs ---------------------------------------------------------

def test_ladder_reference_total():
    ladder = sonadump.minutes_ladder(48213)
    assert [s["minutes"] for s in ladder] == [1000, 5000, 10000, 20000, 30000, 40000, 48213]
    assert [s["label"] for s in ladder] == [
        "16 h 40", "3 j 11 h 20", "6 j 22 h 40", "13 j 21 h 20", "20 j 20 h", "27 j 18 h 40", "33 j 11 h 33",
    ]
    assert ladder[-1]["duration"] == {"days": 33, "hours": 11, "minutes": 33}
    intensities = [s["intensity"] for s in ladder]
    assert intensities == sorted(intensities) and intensities[-1] == 1.0
    assert [s["phrase"] for s in ladder] == [
        "16 h 40 de son. Ça commence.",
        "3 j 11 h 20. Un long week-end entier.",
        "6 j 22 h 40. Presque une semaine sans couper.",
        "13 j 21 h 20. Deux semaines, 24 h sur 24.",
        "20 j 20 h. Là, c’est plus un hobby.",
        "27 j 18 h 40. Presque un mois non-stop !",
        "33 j 11 h 33. T’es pas normal.",
    ]


def test_ladder_small_and_huge_totals():
    assert [s["minutes"] for s in sonadump.minutes_ladder(42)] == [42]
    assert sonadump.minutes_ladder(42)[0]["label"] == "42 min"
    assert sonadump.minutes_ladder(0)[0]["minutes"] == 0
    assert [s["minutes"] for s in sonadump.minutes_ladder(101)] == [100, 101]
    assert [s["minutes"] for s in sonadump.minutes_ladder(200000)][-2:] == [150000, 200000]
    assert sonadump.phrase_for(1500, False) == "Un jour entier de musique."
    assert "normal" not in sonadump.phrase_for(3000, True)


def test_longest_streak_session_and_monthly_track():
    plays = [
        play("2026-01-03T10:00:00+00:00", "A"), play("2026-01-04T10:00:00+00:00", "A"),
        play("2026-01-05T10:00:00+00:00", "B"), play("2026-01-09T10:00:00+00:00", "B"),
        # Trois écoutes à moins de 30 min les unes des autres, puis une 30 min pile après.
        play("2026-02-01T10:00:00+00:00", "C", seconds=600), play("2026-02-01T10:10:00+00:00", "C", seconds=600),
        play("2026-02-01T10:39:00+00:00", "C", seconds=600), play("2026-02-01T11:09:00+00:00", "D", seconds=600),
    ]
    assert sonadump.longest_streak(plays, PARIS) == {"days": 3, "start": "2026-01-03", "end": "2026-01-05"}
    assert sonadump.longest_session(plays, PARIS) == {"minutes": 30, "date": "2026-02-01"}
    months = sonadump.monthly_tracks(plays, PARIS)
    assert [(m["month"], m["title"], m["plays"]) for m in months] == [(1, "A", 2), (2, "C", 3)]
    assert sonadump.hour_histogram(plays, PARIS)[11] == 43  # 10 h UTC = 11 h à Paris : 1800 s de février + 800 s de janvier
    days = sonadump.daily_minutes(plays, PARIS, date(2026, 1, 1), date(2026, 1, 4))
    assert [d["minutes"] for d in days] == [0, 0, 3, 3]
    assert sonadump.longest_streak([], PARIS)["days"] == 0
    assert sonadump.longest_session([], PARIS) is None


def test_pioneer_needs_five_listeners_and_to_be_early():
    others = {"neuf": {2: "2026-03-02", 3: "2026-03-03", 4: "2026-03-04", 5: "2026-03-05"},
              "petit": {2: "2026-03-02"}}
    names = {"neuf": "Neuf", "petit": "Petit"}
    pioneer, percentile = sonadump.best_pioneer(1, {"neuf": "2026-03-01", "petit": "2026-01-01"}, others, names)
    assert pioneer == {"artist": "Neuf", "rank": 1, "listeners_now": 5, "first_play": "2026-03-01"}
    assert percentile is None  # moins de 20 auditeurs : pas de pourcentage
    assert sonadump.best_pioneer(1, {"neuf": "2026-04-01"}, others, names) == (None, None)  # arrivé dernier


def test_sonotype_and_percentile():
    profile = {"title": "L'oiseau de nuit", "description": "…", "traits": {"fidélité": 0.1, "variété": 0.5, "découverte": 0.1, "nuit": 0.6}}
    got = sonadump.sonotype(profile)
    assert got["name"] == "Le Noctambule" and got["tags"] == ["Nocturne", "Curieux"]
    assert sonadump.listeners_percentile(1, {1: 100, 2: 5}) is None
    assert sonadump.listeners_percentile(1, {i: i for i in range(1, 11)}) is None
    assert sonadump.listeners_percentile(10, {i: i for i in range(1, 11)}) == 90


def test_opening_gate():
    opening = date(2026, 12, 1)
    assert not sonadump.is_open(opening, date(2026, 11, 30), False)
    assert sonadump.is_open(opening, date(2026, 11, 30), True)
    assert sonadump.is_open(opening, date(2026, 12, 1), False)
    assert not sonadump.is_open(opening, date(2027, 12, 1), True)


# -- Par l'API -------------------------------------------------------------

def test_year_recap_is_gated_then_carries_sonadump(client):  # noqa: F811
    now = datetime.now(timezone.utc).replace(microsecond=0)
    if now.year != sonadump.RECAP_EDITION["year"]:
        pytest.skip("édition 2026")
    client.post("/plays", headers=AUTH, json={"plays": [
        {"title": "Room", "artist": "Ziak", "duration_seconds": 180, "listened_seconds": 120,
         "played_at": (now - timedelta(minutes=3 * i)).isoformat()} for i in range(4)
    ]})
    deps = client.app_state.deps
    original = deps.settings
    try:
        object.__setattr__(deps.settings, "sonadump_open_from", date(2027, 1, 1))
        closed = client.get("/stats/recap", headers=AUTH, params={"period": "year"})
        # L'ancien jeton unique des tests peut être administrateur : il a alors l'aperçu.
        assert closed.status_code in (200, 409)
        object.__setattr__(deps.settings, "sonadump_open_from", date(2026, 1, 1))
        recap = client.get("/stats/recap", headers=AUTH, params={"period": "year", "tz": "Europe/Paris"}).json()
        sd = recap["sonadump"]
        assert sd["name"] == "Sonadump26" and sd["minutes_ladder"][-1]["minutes"] == recap["minutes"] == 8
        assert len(sd["hour_histogram"]) == 24 and sum(d["minutes"] for d in sd["daily_minutes"]) <= 8
        assert sd["sonotype"]["name"] and sd["sosie"] is None and sd["sosie_status"] == "unavailable"
        card = client.get("/stats/sonadump", headers=AUTH).json()
        assert card == {"available": True, "name": "Sonadump26", "year": 2026, "offset": 0}
        # La semaine et le mois ne changent pas.
        assert client.get("/stats/recap", headers=AUTH, params={"period": "month"}).status_code == 409
        settings = client.get("/settings", headers=AUTH).json()
        assert settings["sosie_enabled"] is False and settings["sosie_show_location"] is False
        assert client.put("/settings", headers=AUTH, json={"sosie_enabled": True}).json()["sosie_enabled"] is True
        assert client.post("/stats/sosie/hello", headers=AUTH).status_code == 404
    finally:
        object.__setattr__(original, "sonadump_open_from", date(2026, 12, 1))


# -- Sosie -----------------------------------------------------------------

class Twins(FakeAccounts):
    def __init__(self):
        super().__init__()
        self.requests: set[tuple[str, str]] = set()

    async def sosie_state(self, uid, other):
        return "pending" if (uid, other) in self.requests else "none"

    async def sosie_hello(self, uid, other):
        self.requests.add((uid, other))
        return "pending"


async def _world(tmp_path, count=22):
    """`count` comptes participants ; le n°1 a les mêmes artistes que moi (n°0), à Lyon."""
    db = Database(tmp_path / "sosie.db")
    await db.connect()
    repo = Repository(db)
    accounts = Twins()
    people = []
    for i in range(count):
        uid = f"uid-{i}"
        accounts.add_user(f"t{i}", uid, f"personne{i}")
        account = await repo.ensure_account_for_uid(uid, f"personne{i}", f"Personne {i}", None, False)
        await repo.set_sosie(account.user_id, "sosie_enabled", True)
        people.append(account)
        # 10 artistes, 60 écoutes. Les comptes 0 et 1 écoutent pareil, les autres presque.
        for n in range(60):
            artist = f"Artiste {n % 10}" if i < 2 or n % 10 < 8 else f"Autre {i}-{n % 10}"
            when = datetime(2026, 3, 1, tzinfo=timezone.utc) + timedelta(hours=n)
            lat, lon = (45.76, 4.84) if i == 1 else (None, None)
            await db.conn.execute(
                "INSERT INTO plays (user_id, played_at, title, artist, listened_seconds, lat, lon) VALUES (?,?,?,?,?,?,?)",
                (account.user_id, when.isoformat(), f"T{n}", artist, 200 + n % 10, lat, lon),
            )
    await db.conn.commit()

    def deps(i):
        return SimpleNamespace(repo=repo, accounts=accounts, account=people[i], user_id=people[i].user_id)

    return db, repo, accounts, people, deps


def test_sosie_privacy_and_threshold(tmp_path):
    async def run():
        db, repo, accounts, people, deps = await _world(tmp_path)
        me = deps(0)
        assert (await sosie.for_recap(me))["sosie_status"] == "computing"
        await sosie.refresh_stale(me)
        got = await sosie.for_recap(me)
        block = got["sosie"]
        assert got["sosie_status"] == "ready" and block["percent"] == 99  # jamais 100, même identiques
        assert len(block["shared_artists"]) == 3 and block["state"] == "none" and block["can_say_hello"]
        # Zone masquée tant que le sosie ne l'a pas choisie.
        assert block["area"] is None and block["country"] is None
        await repo.set_sosie(people[1].user_id, "sosie_show_location", True)
        block = (await sosie.for_recap(me))["sosie"]
        if sosie.cities():
            assert block["country"] == "FR" and block["area"] == "Près de Lyon, France"
        # Rien qui identifie l'autre : ni pseudo, ni nom, ni uid, ni coordonnées.
        text = json.dumps(block, ensure_ascii=False)
        for secret in ("personne1", "Personne 1", "uid-1", "45.7", "4.84"):
            assert secret not in text
        assert "display_name" not in block

        assert await sosie.say_hello(me) == "pending"
        block = (await sosie.for_recap(me))["sosie"]
        assert block["state"] == "pending" and not block["can_say_hello"] and "display_name" not in block
        accounts.befriend("uid-0", "uid-1")
        block = (await sosie.for_recap(me))["sosie"]
        assert block["state"] == "friends" and block["display_name"] == "Personne1"

        # Blocage : le résultat en cache est refusé tout de suite.
        accounts.block("uid-1", "uid-0")
        assert (await sosie.for_recap(me))["sosie"] is None
        await sosie.refresh_stale(me)
        accounts.blocks.clear()
        accounts.friends.clear()

        # Retrait : le cache qui le concerne est purgé.
        await sosie.refresh(me, me.user_id, "uid-0")
        match = (await repo.sosie_row(me.user_id))["match_user_id"]
        await repo.set_sosie(match, "sosie_enabled", False)
        assert await repo.sosie_row(me.user_id) is None

        # Compte qui ne partage plus ses écoutes : plus candidat.
        await db.conn.execute("UPDATE app_accounts SET share_listening = 0 WHERE user_id = ?", (people[2].user_id,))
        await db.conn.commit()
        assert people[2].user_id not in await sosie.eligible(me, me.user_id, "uid-0")

        # Sous 20 participants : personne n'est désigné.
        for person in people[3:6]:
            await repo.set_sosie(person.user_id, "sosie_enabled", False)
        got = await sosie.for_recap(me)
        assert got["sosie"] is None and got["sosie_status"] == "not_enough_people"
        assert got["sosie_message"].startswith("Pas encore assez de monde")
        assert await sosie.say_hello(me) is None

        # Option désactivée chez moi, puis service de comptes absent.
        await repo.set_sosie(me.user_id, "sosie_enabled", False)
        assert (await sosie.for_recap(me))["sosie_status"] == "disabled"
        me.accounts = None
        assert (await sosie.for_recap(me))["sosie_status"] == "unavailable"
        await db.close()

    asyncio.run(run())


def test_bande_son_extrait_de_la_fiche_puis_recherche():
    """Fiche Deezer d'abord ; sinon le même titre du même artiste, jamais celui d'un autre."""

    def track(artist, url, source_id="9"):
        return TrackInfo(source="deezer", source_id=source_id, title="Minuit", artist=artist, album=None, year=None,
                         duration_seconds=200, cover_url=None, preview_url=url)

    class Fake:
        async def get_track(self, track_id):
            return track("Nova Kite", "https://ex/fiche.mp3" if track_id == "1" else None)

        async def search_tracks(self, query, limit=10):
            return [track("Quelqu'un d'autre", "https://ex/autre.mp3"), track("Nova Kite", "https://ex/cherche.mp3")], 2

    def url(artist, source="", source_id=""):
        return asyncio.run(sonadump.preview(Fake(), "Minuit", artist, source, source_id))

    assert url("Nova Kite", "deezer", "1") == "https://ex/fiche.mp3"
    assert url("Nova Kite", "deezer", "2") == "https://ex/cherche.mp3"
    assert url("Nova Kite") == "https://ex/cherche.mp3"
    assert url("Artiste inconnu") is None


def test_bande_son_route(client):  # noqa: F811
    assert client.get("/stats/preview?title=Minuit&artist=Artiste%20inconnu", headers=AUTH).json() == {"url": None}
    assert client.get("/stats/preview?title=Minuit&artist=A").status_code == 401
