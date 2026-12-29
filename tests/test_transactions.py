"""Écritures en plusieurs étapes : tout ou rien, même quand d'autres requêtes écrivent en même temps."""

import asyncio
import sqlite3

import pytest

from app.db.database import Database
from app.db.repository import Repository


def test_une_operation_ratee_ne_laisse_rien(tmp_path):
    async def run():
        db = Database(tmp_path / "t.db")
        await db.connect()
        repo = Repository(db)
        await repo.persona_set("deezer", "1", ["A"])
        # Deux fois le même nom : l'insertion échoue après l'effacement.
        with pytest.raises(sqlite3.IntegrityError):
            await repo.persona_set("deezer", "1", ["B", "B"])
        # Le `commit` d'une autre écriture ne doit rien valider de l'opération ratée.
        await repo.persona_set("deezer", "2", ["C"])
        assert await repo.persona_list("deezer", "1") == ["A"]
        await db.close()

    asyncio.run(run())


def test_operations_et_ecritures_simples_en_meme_temps(tmp_path):
    async def run():
        db = Database(tmp_path / "t.db")
        await db.connect()
        repo = Repository(db)

        async def simple(i):
            await db.conn.execute(
                "INSERT INTO artist_personas (source, source_id, name, position) VALUES ('d', ?, 'x', 0)", (f"s{i}",)
            )
            await db.conn.commit()

        await asyncio.gather(*(repo.persona_set("d", str(i), ["a", "b"]) for i in range(20)), *(simple(i) for i in range(20)))
        for i in range(20):
            assert await repo.persona_list("d", str(i)) == ["a", "b"]
            assert await repo.persona_list("d", f"s{i}") == ["x"]
        await db.close()

    asyncio.run(run())


def test_une_ecriture_ratee_ailleurs_ne_bloque_pas(tmp_path):
    async def run():
        db = Database(tmp_path / "t.db")
        await db.connect()
        repo = Repository(db)
        add = "INSERT INTO artist_personas (source, source_id, name, position) VALUES ('d', '1', 'x', 0)"
        await db.conn.execute(add)
        await db.conn.commit()
        # Un doublon refusé, sans commit derrière : la connexion partagée garde la base réservée.
        with pytest.raises(sqlite3.IntegrityError):
            await db.conn.execute(add)
        assert db.conn.in_transaction
        await asyncio.wait_for(repo.persona_set("d", "2", ["A"]), 5)
        assert await repo.persona_list("d", "2") == ["A"]
        await db.close()

    asyncio.run(run())
