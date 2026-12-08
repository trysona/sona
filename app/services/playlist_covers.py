"""Image choisie par la personne pour une de ses playlists.

Elle est réécrite au propre (carré JPEG, sans métadonnées), rangée sur Drivecord, avec une copie de
travail dans le cache des envois. Son adresse porte un secret : une balise <img> n'envoie pas de jeton,
et les numéros de playlists se devinent.
"""

from __future__ import annotations

import asyncio
import io
import json
import secrets

from PIL import Image, ImageOps

from app.services import exclusives, uploads

MAX_BYTES = 8 * 1024 * 1024
MAX_PIXELS = 40_000_000
SIDE = 800


class CoverError(Exception):
    pass


def storage_of(deps):
    storage = deps.vault_storage
    return storage if storage is not None and storage.enabled else None


def square_jpeg(data: bytes) -> bytes:
    try:
        with Image.open(io.BytesIO(data), formats=["JPEG", "PNG", "WEBP"]) as image:
            if image.width * image.height > MAX_PIXELS:
                raise CoverError("Image trop grande.")
            upright = ImageOps.exif_transpose(image).convert("RGB")
            out = io.BytesIO()
            ImageOps.fit(upright, (SIDE, SIDE)).save(out, "JPEG", quality=86)
    except CoverError:
        raise
    except Exception as exc:  # noqa: BLE001 — Pillow lève de tout sur une image piégée ou tronquée
        raise CoverError("Envoie une image JPEG, PNG ou WebP.") from exc
    return out.getvalue()


def _cache_file(deps, token: str):
    return uploads.cache_folder(deps) / f"pochette-{token}.jpg"


def _remember(deps, token: str, data: bytes) -> None:
    uploads.cache_folder(deps).mkdir(parents=True, exist_ok=True)
    _cache_file(deps, token).write_bytes(data)


async def save(deps, data: bytes) -> tuple[str, str]:
    """Range l'image ; rend (secret, fiche JSON). Lève CoverError ou StorageError."""
    jpeg = await asyncio.to_thread(square_jpeg, data)
    token = secrets.token_urlsafe(18)
    chunks, _ = await exclusives.store_cover(storage_of(deps), jpeg, "image/jpeg")
    _remember(deps, token, jpeg)
    return token, json.dumps({"token": token, "chunks": chunks})


async def read(deps, record: str, token: str) -> bytes | None:
    saved = json.loads(record)
    if not secrets.compare_digest(saved["token"].encode(), token.encode()):
        return None
    if _cache_file(deps, saved["token"]).is_file():
        return _cache_file(deps, saved["token"]).read_bytes()
    storage = storage_of(deps)
    if storage is None:
        return None
    found = await exclusives.read_cover(storage, {"cover_chunks": saved["chunks"]})
    if found is None:
        return None
    _remember(deps, saved["token"], found[0])
    return found[0]


async def remove(deps, record: str | None) -> None:
    """Efface l'image partout : copie de travail et messages Drivecord."""
    if not record:
        return
    saved = json.loads(record)
    _cache_file(deps, saved["token"]).unlink(missing_ok=True)
    storage = storage_of(deps)
    if storage is not None:
        await storage.delete(exclusives.chunks_of(saved["chunks"]))
