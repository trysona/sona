import asyncio
import random
import shutil
import subprocess

import numpy as np
import pytest

from app.services import audio_match, clip_mix

FRAME = clip_mix.FRAME_SECONDS


def prints(length, seed):
    return np.random.default_rng(seed).integers(0, 2**32, length, dtype=np.uint64).astype(np.uint32).tolist()


def noisy(values, seed, flips=4):
    rng = random.Random(seed)
    return [v ^ sum(1 << rng.randrange(32) for _ in range(flips)) for v in values]


def test_the_song_is_found_after_an_intro_and_before_an_outro():
    song = prints(1500, 1)  # ~3 min
    intro, outro = 80, 120  # ~10 s et ~15 s de clip qui ne sont pas le morceau
    clip = prints(intro, 2) + noisy(song, 3) + prints(outro, 4)
    found = clip_mix.align(song, clip)
    assert found is not None
    assert found.shift == pytest.approx(intro * FRAME, abs=0.3)
    (start, end), = found.runs
    assert start == pytest.approx(intro * FRAME, abs=2.5) and end == pytest.approx((intro + 1500) * FRAME, abs=2.5)


def test_a_clip_that_starts_in_the_middle_of_the_song_has_a_negative_shift():
    song = prints(1500, 5)
    clip = noisy(song[200:], 6) + prints(60, 7)
    found = clip_mix.align(song, clip)
    assert found is not None and found.shift == pytest.approx(-200 * FRAME, abs=0.3)


def test_sound_effects_over_the_music_do_not_cut_the_song_into_pieces():
    """Des bruitages sur la musique du clip : l'empreinte s'en éloigne un temps, le morceau est pourtant toujours là."""
    song = prints(1500, 20)
    rng = random.Random(21)
    effects = [v ^ sum(1 << rng.randrange(32) for _ in range(16)) for v in song[600:750]]   # ~18 s, ~40 % de bits qui diffèrent
    clip = prints(110, 22) + noisy(song[:600], 23) + effects + noisy(song[750:], 24)
    found = clip_mix.align(song, clip)
    assert found is not None and len(found.runs) == 1
    start, end = found.runs[0]
    assert start == pytest.approx(110 * FRAME, abs=3) and end == pytest.approx((110 + 1500) * FRAME, abs=3)


def test_a_skit_in_the_middle_makes_two_passages():
    song = prints(1500, 8)
    clip = noisy(song[:700], 9) + prints(150, 10) + noisy(song[700:], 11)  # ~18 s de sketch en plus
    found = clip_mix.align(song, clip)
    # un seul décalage : le sketch décale la seconde moitié, qui n'est donc pas retrouvée au même décalage
    assert found is not None and len(found.runs) == 1
    assert found.runs[0][1] - found.runs[0][0] > 60


def test_another_recording_is_not_found():
    assert clip_mix.align(prints(1500, 12), prints(1800, 13)) is None


def test_too_short_to_prove_anything():
    assert clip_mix.align(prints(30, 14), prints(30, 14)) is None


def test_the_sona_sound_replaces_only_the_passages_with_a_fade():
    gain = clip_mix._gain(((10.0, 200.0),))
    assert gain.count("max(") == 1 and "10.0" in gain and "200.0" in gain


FFMPEG = shutil.which("ffmpeg")


@pytest.mark.skipif(not FFMPEG or not audio_match.chromaprint_available(FFMPEG or "ffmpeg"), reason="ffmpeg avec chromaprint requis")
def test_the_mix_has_the_clip_duration_and_the_song_is_found_for_real(tmp_path):
    def melody(path, notes, seconds_each):
        expr = "+".join(f"sin(2*PI*{f}*t)*between(t,{i * seconds_each},{(i + 1) * seconds_each})" for i, f in enumerate(notes))
        subprocess.run([FFMPEG, "-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", f"aevalsrc='0.3*({expr})':s=44100:d={len(notes) * seconds_each}", str(path)], check=True)

    rng = random.Random(3)
    song_notes = [rng.choice([220, 262, 294, 330, 392, 440, 523, 587, 659, 784]) for _ in range(60)]
    song, intro = tmp_path / "song.wav", tmp_path / "intro.wav"
    melody(song, song_notes, 0.5)  # 30 s
    melody(intro, [150, 180, 150, 120, 100, 150, 190, 90, 140, 110], 0.5)  # 5 s d'un autre son
    clip = tmp_path / "clip.wav"
    subprocess.run([FFMPEG, "-nostdin", "-v", "error", "-y", "-i", str(intro), "-i", str(song), "-filter_complex", "[0:a][1:a]concat=n=2:v=0:a=1", str(clip)], check=True)

    found = clip_mix.align(audio_match.fingerprint(FFMPEG, song), audio_match.fingerprint(FFMPEG, clip))
    assert found is not None and found.shift == pytest.approx(5.0, abs=0.4)

    out = tmp_path / "mix.m4a"
    clip_mix.render(FFMPEG, clip, song, found, out)
    assert audio_match._audio_length(out) == pytest.approx(35.0, abs=0.5)
