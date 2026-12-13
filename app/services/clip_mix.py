"""Le son d'un clip : celui de Sona là où c'est le morceau, celui de YouTube là où le clip a autre chose (intro parlée,
sketch, fin). On cherche, par empreinte chromaprint, où le morceau se trouve dans le son du clip, puis on fabrique un seul
fichier son sur la durée du clip, qui passe de l'un à l'autre en fondu."""

from __future__ import annotations

import logging
import subprocess
from dataclasses import dataclass
from pathlib import Path

import numpy as np
from mutagen import File as MutagenFile

logger = logging.getLogger(__name__)

# Une valeur d'empreinte chromaprint couvre 1365 échantillons à 11 025 Hz.
FRAME_SECONDS = 1365 / 11025
# Écart d'empreinte (part de bits qui diffèrent) en dessous duquel une image est « le même son » : 0,04 à 0,11 pour le
# même enregistrement, ~0,46 pour deux sons sans rapport (voir audio_match).
GOOD_FRAME_ERROR = 0.30
# Pour décider où le morceau est présent, on tolère plus : des bruitages ou des voix posés sur la musique du clip font
# monter l'écart sans que le morceau ait disparu.
RUN_ERROR = 0.38
SMOOTH_FRAMES = 24          # ~3 s : le bruit d'une image seule ne décide pas
MIN_RUN_SECONDS = 5         # un passage plus court n'est pas un morceau
MAX_GAP_SECONDS = 30        # des bruitages entre deux passages : le morceau continue dessous (un sketch qui décale la suite, lui, ne se retrouve plus du tout)
MIN_OVERLAP_FRAMES = 64     # ~8 s en commun pour croire un décalage
MIN_MATCH_SHARE = 0.25      # au moins ce quart du morceau doit se retrouver dans le clip
FADE_SECONDS = 0.15
# À changer quand le calcul des passages change : les mélanges déjà fabriqués (gardés sur le disque) sont alors refaits.
VERSION = 4
MIX_TIMEOUT = 600


@dataclass(frozen=True, slots=True)
class Alignment:
    """`shift` : l'instant du clip où est le morceau = instant du morceau + `shift` (secondes ; > 0 = le clip a une intro).
    `runs` : les passages du clip (début, fin) où l'on entend le morceau."""

    shift: float
    runs: tuple[tuple[float, float], ...]


def _bit_errors(a: np.ndarray, b: np.ndarray) -> np.ndarray:
    return np.bitwise_count(a ^ b).astype(np.float32) / 32


def align(track: list[int], clip: list[int]) -> Alignment | None:
    """Où le morceau (`track`, empreinte) se trouve dans le son du clip (`clip`) ; None si on ne l'y retrouve pas.

    Pour chaque décalage possible, on compte les images qui se ressemblent ; le meilleur décalage donne le passage."""
    a = np.asarray(track, dtype=np.uint64).astype(np.uint32)
    c = np.asarray(clip, dtype=np.uint64).astype(np.uint32)
    if len(a) < MIN_OVERLAP_FRAMES or len(c) < MIN_OVERLAP_FRAMES:
        return None
    best_lag, best_count = 0, 0
    for lag in range(-(len(a) - MIN_OVERLAP_FRAMES), len(c) - MIN_OVERLAP_FRAMES + 1):
        i0, j0 = max(0, -lag), max(0, lag)          # image du morceau i ↔ image du clip j = i + lag
        n = min(len(a) - i0, len(c) - j0)
        count = int((_bit_errors(a[i0 : i0 + n], c[j0 : j0 + n]) < GOOD_FRAME_ERROR).sum())
        if count > best_count:
            best_lag, best_count = lag, count
    if best_count < max(MIN_OVERLAP_FRAMES // 2, MIN_MATCH_SHARE * min(len(a), len(c))):
        return None
    i0, j0 = max(0, -best_lag), max(0, best_lag)
    n = min(len(a) - i0, len(c) - j0)
    errors = _bit_errors(a[i0 : i0 + n], c[j0 : j0 + n])
    smooth = np.convolve(errors, np.ones(SMOOTH_FRAMES) / SMOOTH_FRAMES, mode="same")
    good = smooth < RUN_ERROR
    runs: list[list[int]] = []
    for k, ok in enumerate(good):
        if not ok:
            continue
        if runs and k - runs[-1][1] <= MAX_GAP_SECONDS / FRAME_SECONDS:
            runs[-1][1] = k + 1
        else:
            runs.append([k, k + 1])
    found = tuple(
        (round((j0 + s) * FRAME_SECONDS, 2), round((j0 + e) * FRAME_SECONDS, 2))
        for s, e in runs
        if (e - s) * FRAME_SECONDS >= MIN_RUN_SECONDS
    )
    if not found:
        return None
    return Alignment(shift=round(best_lag * FRAME_SECONDS, 2), runs=found)


def _gain(runs: tuple[tuple[float, float], ...]) -> str:
    """Part du son de Sona (0 à 1) à l'instant `t` du clip : 1 dans un passage, avec un fondu à chaque bord."""
    f = FADE_SECONDS
    return "+".join(f"max(0,min(1,min((t-{a})/{f},({b}-t)/{f})))" for a, b in runs)


def _output_format(track_audio: Path) -> tuple[int, str]:
    """Garder la fréquence du morceau et ses 24 bits éventuels (format s32 pour l'encodeur FLAC)."""
    try:
        info = MutagenFile(track_audio).info
        rate = getattr(info, "sample_rate", None)
        depth = getattr(info, "bits_per_sample", None)
    except Exception:  # format lisible par ffmpeg seul
        rate = depth = None
    return rate or 48000, "s32" if depth and depth > 16 else "s16"


def render(ffmpeg_path: str, clip_audio: Path, track_audio: Path, alignment: Alignment, out: Path) -> None:
    """Écrit le son du clip dans lequel les passages du morceau sont remplacés par le fichier de Sona."""
    gain = _gain(alignment.runs)
    rate, sample_fmt = _output_format(track_audio)
    offset = round(alignment.shift * rate)
    place = f"adelay={offset}S:all=1" if offset >= 0 else f"atrim=start_sample={-offset}"
    both = f"aresample={rate},aformat=sample_fmts=fltp:channel_layouts=stereo"
    # Même origine et mêmes blocs de 5 ms : les deux gains restent complémentaires dans chaque fondu,
    # que les décodeurs livrent des blocs de 1024 échantillons (AAC) ou de plusieurs milliers (FLAC).
    blocks = f"asetnsamples=n={round(rate * 0.005)}:p=0,asetpts=N/SR/TB"
    graph = (
        f"[1:a]{both},{place},{blocks},volume='{gain}':eval=frame[sona];"
        f"[0:a]{both},{blocks},volume='1-({gain})':eval=frame[tube];"
        "[tube][sona]amix=inputs=2:duration=first:normalize=0[out]"
    )
    subprocess.run(
        [ffmpeg_path, "-nostdin", "-v", "error", "-y", "-i", str(clip_audio), "-i", str(track_audio),
         # FLAC : sans perte. Réencoder en AAC ou MP3 par-dessus des sources déjà compressées s'entendait.
         "-filter_complex", graph, "-map", "[out]", "-c:a", "flac", "-sample_fmt", sample_fmt, str(out)],
        stdin=subprocess.DEVNULL, check=True, capture_output=True, timeout=MIX_TIMEOUT,
    )
