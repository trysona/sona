"""Morceaux de test entièrement synthétiques, avec leur vérité exacte (temps, mesures, phrases, voix, tonalité).

    python generate.py DOSSIER [filtre]

Chaque titre donne `nom.wav` (44,1 kHz stéréo) et `nom.truth.json`. La voix est de la synthèse vocale (espeak-ng)
posée sur les temps : assez pour tester la détection et les collisions, pas pour juger de la beauté d'un mix.
"""
import json, os, subprocess, sys, zlib
from concurrent.futures import ProcessPoolExecutor
import numpy as np
from scipy.signal import butter, fftconvolve, sosfilt

SR = 44100
WORDS = ("la nuit tombe sur la ville et je marche encore", "tout le monde danse quand la basse descend", "on part de rien on va plus loin que prévu",
         "garde la tête haute et regarde devant toi", "le temps passe vite mais le son reste là", "dis moi que demain sera mieux que hier")

def note(n): return 440 * 2 ** ((n - 69) / 12)
def env(n, a, d): t = np.arange(n) / SR; return np.minimum(1, t / max(a, 1e-4)) * np.exp(-t / d)
def flt(x, kind, f): return sosfilt(butter(2, f, kind, fs=SR, output="sos"), x)

def kick(power=1.0):
    n = int(.32 * SR); t = np.arange(n) / SR; f = 48 + 130 * np.exp(-t / .028)
    return power * (np.sin(2 * np.pi * np.cumsum(f) / SR) * np.exp(-t / .13) + .25 * np.exp(-t / .002) * np.random.randn(n) * .4)
def snare():
    n = int(.22 * SR); t = np.arange(n) / SR; return .55 * flt(np.random.randn(n), "high", 1200) * np.exp(-t / .07) + .4 * np.sin(2 * np.pi * 190 * t) * np.exp(-t / .05)
def hat(d=.03): n = int(.09 * SR); return .22 * flt(np.random.randn(n), "high", 7000) * np.exp(-np.arange(n) / SR / d)
def saw(f, n, det=(.997, 1, 1.004)):
    t = np.arange(n) / SR; k = np.arange(1, max(2, min(30, int(9000 / f)))); return sum(((-1) ** (k[:, None] + 1) / k[:, None] * np.sin(2 * np.pi * f * d * k[:, None] * t)).sum(0) for d in det) / len(det)
def pluck(f, n):
    p = int(round(SR / f)); b = np.random.uniform(-1, 1, p); b = np.convolve(b, [.5, .5], "same"); out = np.empty(n); prev = 0.
    reps = n // p + 1; rows = []
    for _ in range(reps): rows.append(b); b = .996 * .5 * (b + np.roll(b, 1))
    return np.concatenate(rows)[:n]

GENRES = {
    # nom : (batterie, basse, accords, voix)
    "rap": ("boom", "sub", "keys", True), "drill": ("drill", "slide", "keys", True), "trap": ("trap", "808", "keys", True), "pop": ("four_soft", "saw", "pad", True), "house": ("four", "saw", "stab", False),
    "techno": ("four", "sub", "none", False), "dnb": ("dnb", "saw", "pad", False), "rock": ("rock", "saw", "guitar", True), "acoustic": ("none", "none", "pluck", True),
    "reggaeton": ("dembow", "sub", "stab", True), "ballad": ("soft", "sub", "pad", True), "waltz": ("waltz", "sub", "pluck", True), "ambient": ("none", "sub", "pad", False),
}
PATTERNS = {  # temps (en noires dans une mesure) : grosse caisse, caisse claire, charleston
    "boom": ([0, 1.5, 2.5], [1, 3], np.arange(0, 4, .5)), "drill": ([0, 1.75, 2.5], [2], [0, .75, 1.5, 2, 2.75, 3.5]), "drill2": ([.5, 1.5, 3], [1.5, 3.5], [0, .75, 1.5, 2.25, 3, 3.33, 3.67]), "trap": ([0, 2.75], [2], np.arange(0, 4, .25)), "four_soft": ([0, 2, 2.5], [1, 3], np.arange(0, 4, .5)),
    "four": ([0, 1, 2, 3], [1, 3], np.arange(.5, 4, 1)), "dnb": ([0, 2.5], [1, 3], np.arange(0, 4, .5)), "rock": ([0, 2, 2.5], [1, 3], np.arange(0, 4, .5)),
    "dembow": ([0, 1, 2, 3], [.75, 1.5, 2.75, 3.5], np.arange(0, 4, .5)), "soft": ([0, 2.5], [2], np.arange(0, 4, 1)), "waltz": ([0], [1, 2], np.arange(0, 3, 1)), "none": ([], [], []),
}
PROG = {"min": ([0, 8, 3, 10], [0, 3, 7]), "maj": ([0, 7, 9, 5], [0, 4, 7])}
CAM_MAJ, CAM_MIN = [8, 3, 10, 5, 12, 7, 2, 9, 4, 11, 6, 1], [5, 12, 7, 2, 9, 4, 11, 6, 1, 8, 3, 10]

def song(name, genre, bpm, root, mode, form, ending="cut", drift=0., offset=.35, start_silence=0., spoken=False, tail_silence=0., master=0.):
    """form : [(partie, mesures)] ; partie : lettres parmi d(batterie) b(basse) c(accords) v(voix) h(haut-parleur bas : -6 dB)."""
    rng = np.random.RandomState(zlib.crc32(name.encode())); np.random.seed(rng.randint(1 << 30))
    drums, bass, chords, _ = GENRES[genre]; meter = 3 if genre == "waltz" else 4
    bars = sum(n for _, n in form); nb = bars * meter + 1
    # Horloge : constante, ou jouée (dérive lente + imprécision de quelques ms).
    if drift: k = np.arange(nb); cur = bpm * (1 + drift * np.sin(2 * np.pi * k / 61 + rng.rand() * 6) + drift * .5 * np.sin(2 * np.pi * k / 23)); beats = np.concatenate([[0], np.cumsum(60 / cur[:-1])])
    else: beats = np.arange(nb) * 60 / bpm
    beats = beats + offset + start_silence; at = lambda q: np.interp(q, np.arange(nb), beats); jit = lambda: rng.randn() * .003 if drift else 0
    total = int((beats[-1] + 4 + tail_silence) * SR); mix = np.zeros((total, 2)); voice = np.zeros(total)
    def add(buf, t, g, pan=0.):
        i = int(round(t * SR)); 
        if i < 0 or i >= total: return
        b = buf[: total - i]; mix[i : i + len(b), 0] += b * g * (1 - max(0, pan)); mix[i : i + len(b), 1] += b * g * (1 + min(0, pan))
    prog, tri = PROG[mode]; K, S, H = kick(), snare(), hat(); pk, ps, ph = PATTERNS[drums]; cache = {}; zones = []; lines = []; phrases = []; bassz = []; bar = 0
    for part, n in form:
        phrases.append(float(at(bar * meter))); lv = .5 if "h" in part else 1.
        if "v" in part:
            for i in range(0, n, 2):
                q0, q1 = (bar + i) * meter, (bar + min(i + 2, n)) * meter - .5; dur = at(q1) - at(q0); txt = WORDS[i // 2 % len(WORDS)] if "r" in part else WORDS[rng.randint(len(WORDS))]; lines.append([round(float(at(q0)), 3), len(txt)]); key = (txt, bpm)
                if key not in cache:
                    raw = subprocess.run(["espeak-ng", "-v", "fr", "-s", str(int(np.clip(150 * 3.2 / max(.8, dur - .3), 110, 330))), "-p", "45", "--stdout", txt], capture_output=True).stdout
                    x = np.frombuffer(raw[44:], np.int16).astype(float) / 32768; cache[key] = np.interp(np.arange(int(len(x) * SR / 22050)) * 22050 / SR, np.arange(len(x)), x)
                v = cache[key]; m = int(dur * SR); v = v[:m]; s = int(at(q0) * SR); voice[s : s + len(v)] += v * 1.1
            zones.append([float(at(bar * meter)), float(at((bar + n) * meter - .5))])
        if "b" in part and bass != "none": bassz.append([float(at(bar * meter)), float(at((bar + n) * meter))])
        for b in range(n):
            pk, ps, ph = PATTERNS["drill2" if drums == "drill" and b % 2 else drums]; q = (bar + b) * meter; deg = prog[((bar + b) // (2 if genre in ("house", "techno", "dnb") else 1)) % 4]; r = root + deg
            if "d" in part:
                fill = b == n - 1 and n >= 4 and drums not in ("none", "waltz")
                for x in pk: add(K, at(q + x) + jit(), .9 * lv)
                for x in ps: add(S, at(q + x) + jit(), .6 * lv)
                for x in ph: add(H, at(q + x) + jit(), (.6 if x % 1 else .8) * lv, .2)
                if fill:
                    for x in (3, 3.25, 3.5, 3.75): add(S, at(q + x), .35 * lv)
            beat = (at(q + meter) - at(q)) / meter
            if "b" in part and bass != "none":
                f = note((36 if bass != "slide" else 26) + (r % 12))
                if bass == "slide":  # 808 qui glisse, pleine de saturation
                    for x, d, to in ((0, 1.7, 1), (1.75, .7, 1), (2.5, 1.4, 2 ** (5 / 12) if b % 2 else 1)): m = int(d * beat * SR); u = np.arange(m) / SR; w = np.clip((u / u[-1] - .5) * 4, 0, 1); y = np.tanh(2.5 * np.sin(2 * np.pi * np.cumsum(f * (1 + w * (to - 1))) / SR)); add(y * np.minimum(1, np.minimum(u / .004, (m - np.arange(m)) / (.02 * SR))), at(q + x), .4 * lv)
                for x, d in () if bass == "slide" else (((0, 2.6), (2.75, 1.1)) if bass == "808" else ((0, .9), (1, .9), (2, .9), (3, .9))[:meter] if bass == "saw" else ((0, 1.4), (1.5, 1.2), (3, .8))[: 2 if meter == 3 else 3]):
                    m = int(d * beat * SR); t = np.arange(m) / SR; y = flt(saw(f, m), "low", 420) * .8 if bass == "saw" else np.tanh(1.6 * np.sin(2 * np.pi * f * t)); fade = np.minimum(1, np.minimum(t / .004, (m - np.arange(m)) / (.02 * SR))); add(y * fade, at(q + x), .34 * lv)
            if "c" in part and chords != "none":
                for j, iv in enumerate(tri):
                    f = note(60 + (r % 12) + iv - (12 if r % 12 > 7 else 0)); pan = (j - 1) * .5
                    if chords == "pad": m = int(meter * beat * SR); t = np.arange(m) / SR; y = flt(saw(f, m), "low", 1800) * np.minimum(1, t / .08) * np.minimum(1, (m - np.arange(m)) / (.06 * SR)); add(y, at(q), .1 * lv, pan)
                    elif chords == "pluck":
                        for x in range(meter * 2):
                            if x % 3 == j: add(pluck(f, int(1.1 * SR)), at(q + x / 2) + jit(), .22 * lv, pan)
                    elif chords == "guitar": m = int(meter * beat * SR); y = np.tanh(3 * flt(saw(f / 2, m), "low", 3500)); add(y * np.minimum(1, (m - np.arange(m)) / (.03 * SR)), at(q), .09 * lv, pan)
                    else:
                        for x in ((0, 1.5, 3) if chords == "stab" else (0, 2)):
                            m = int(.9 * beat * SR); add(flt(saw(f, m), "low", 2600) * env(m, .004, .18 if chords == "stab" else .45), at(q + x), .17 * lv, pan)
        bar += n
    if spoken:
        raw = subprocess.run(["espeak-ng", "-v", "fr", "-s", "150", "--stdout", "bonsoir à tous merci d'être venus ce soir on va commencer"], capture_output=True).stdout; x = np.frombuffer(raw[44:], np.int16) / 32768; v = np.interp(np.arange(int(len(x) * 2)) / 2, np.arange(len(x)), x); s = int(.3 * SR); voice[s : s + len(v)] += v; zones.insert(0, [.3, .3 + len(v) / SR])
    mix += voice[:, None] * .75; end = float(beats[-1])
    # Fin de la musique : coupe nette, fondu, ou dernière note qui résonne.
    t = np.arange(total) / SR
    if ending == "fade": f0 = end - 14; mix *= np.clip(1 - (t - f0) / 14, 0, 1)[:, None] ** 1.6
    elif ending == "cut": mix *= np.clip((end + .02 - t) / .02, 0, 1)[:, None]
    else:
        ir = np.random.randn(int(2.6 * SR), 2) * np.exp(-np.arange(int(2.6 * SR)) / SR / .55)[:, None]; tail = np.zeros_like(mix); i0 = int((end - 2) * SR); seg = mix[i0 : int(end * SR)]
        for c in range(2): y = fftconvolve(seg[:, c], ir[:, c])[: total - i0]; tail[i0 : i0 + len(y), c] = y * .02
        mix *= np.clip((end + .02 - t) / .02, 0, 1)[:, None]; mix += tail
    total = int((end + (3 if ending == "ring" else .05) + tail_silence) * SR); mix = mix[:total]; mix *= .85 / np.abs(mix).max() ; mix = np.tanh(mix * 1.25) / np.tanh(1.25)
    if master: mix = np.clip(np.tanh(mix * 10 ** (master / 20)) * 1.08, -.995, .995)  # master de rap : au plafond
    truth = dict(genre=genre, bpm=bpm, meter=meter, beats=[round(float(b), 4) for b in beats], downbeats=[round(float(b), 4) for b in beats[::meter]], phrases=phrases, voice=zones, lines=lines, bass=bassz, end=end, steady=drift == 0,
                 key=(CAM_MIN if mode == "min" else CAM_MAJ)[root % 12], minor=mode == "min")
    return mix.astype(np.float32), truth

F = {  # formes courtes : assez longues pour avoir intro, corps et outro
    "club": [("d", 16), ("dbc", 16), ("c", 8), ("dbc", 16), ("db", 8), ("d", 8)], "song": [("c", 4), ("dbcv", 8), ("dbcv", 8), ("dbc", 4), ("dbcv", 8), ("dbcv", 8), ("dbc", 8)],
    "sung_end": [("dc", 4), ("dbcv", 16), ("dbc", 4), ("dbcv", 16)], "cold": [("dbcv", 16), ("dbc", 4), ("dbcv", 16), ("dbc", 2)], "acou": [("c", 4), ("cv", 8), ("c", 4), ("cv", 8), ("c", 4)],
    "long_intro": [("ch", 8), ("c", 8), ("dc", 8), ("dbcv", 16), ("dbc", 8), ("dbcv", 8), ("dbc", 8)], "drill": [("dbcv", 16), ("dbcv", 16), ("dbc", 4), ("dbcv", 24), ("dbc", 15)], "ten": [("c", 2), ("dbc", 8), ("dbcv", 16), ("dbcv", 16), ("dbc", 8), ("dbcv", 24), ("dbc", 8)], "drop": [("dc", 8), ("c", 8), ("dbc", 16), ("ch", 8), ("dbc", 16), ("dc", 8)], "short": [("dbcv", 8), ("dbc", 4)],
    # Durées et structures de vrais titres : couplets, refrains (r : toujours les mêmes paroles), chantés jusqu'au bout ou non.
    "full": [("c", 4), ("dbcv", 16), ("dbcvr", 8), ("dbcv", 16), ("dbcvr", 8), ("cv", 8), ("dbcvr", 8), ("dbcvr", 8)], "full_outro": [("dc", 8), ("dbcv", 16), ("dbcvr", 8), ("dbcv", 16), ("dbcvr", 8), ("dbcvr", 8), ("dbc", 8), ("dc", 8)],
    "full_fast": [("c", 8), ("dbc", 4), ("dbcv", 24), ("dbcvr", 12), ("dbcv", 24), ("dbcvr", 12), ("dbc", 4), ("dbcv", 16), ("dbcvr", 12)], "full_new": [("dc", 4), ("dbcvr", 8), ("dbcv", 16), ("dbcvr", 8), ("dbcv", 16), ("dbc", 4), ("dbcv", 24)],
}
SONGS = [
    ("rap1", "rap", 90, 9, "min", "song"), ("rap2", "rap", 93, 4, "min", "sung_end"), ("rap3", "rap", 84, 2, "min", "cold", dict(ending="ring")), ("trap1", "trap", 140, 0, "min", "song"), ("trap2", "trap", 146, 7, "min", "sung_end"), ("trap3", "trap", 134, 5, "min", "song", dict(ending="fade")),
    ("pop1", "pop", 104, 0, "maj", "song"), ("pop2", "pop", 108, 7, "maj", "song", dict(ending="ring")), ("pop3", "pop", 118, 2, "maj", "long_intro"), ("pop4", "pop", 121, 6, "maj", "sung_end", dict(ending="fade")),
    ("house1", "house", 124, 9, "min", "club"), ("house2", "house", 126, 4, "min", "club"), ("house3", "house", 122.5, 3, "min", "drop"), ("techno1", "techno", 132, 5, "min", "club"), ("techno2", "techno", 135, 0, "min", "club"), ("dnb1", "dnb", 174, 9, "min", "drop"), ("dnb2", "dnb", 172, 2, "min", "club"),
    ("rock1", "rock", 128, 4, "min", "song", dict(drift=.006)), ("rock2", "rock", 142, 9, "min", "sung_end", dict(drift=.01, ending="ring")), ("rock3", "rock", 112, 7, "maj", "song", dict(drift=.012)), ("acou1", "acoustic", 92, 7, "maj", "acou", dict(drift=.02, ending="ring")), ("acou2", "acoustic", 76, 0, "maj", "acou", dict(drift=.03, ending="ring")),
    ("regg1", "reggaeton", 94, 11, "min", "song"), ("regg2", "reggaeton", 98, 6, "min", "cold"), ("ball1", "ballad", 70, 5, "maj", "acou", dict(ending="fade")), ("ball2", "ballad", 66, 10, "maj", "song", dict(ending="ring")), ("waltz1", "waltz", 96, 2, "maj", "acou", dict(ending="ring")),
    ("amb1", "ambient", 80, 2, "min", "acou", dict(ending="fade")), ("spoken1", "rap", 88, 9, "min", "song", dict(spoken=True, start_silence=4.5)), ("silence1", "pop", 110, 5, "maj", "song", dict(tail_silence=12., start_silence=3.)), ("short1", "trap", 150, 1, "min", "short"), ("live1", "rock", 120, 2, "maj", "song", dict(drift=.02)),
    ("long1", "rap", 90, 9, "min", "full"), ("long2", "rap", 92, 4, "min", "full_outro"), ("long3", "drill", 142, 7, "min", "full_fast", dict(master=8.)), ("long4", "drill", 145, 2, "min", "full_fast", dict(master=8., ending="fade")), ("long5", "pop", 104, 0, "maj", "full", dict(ending="ring")),
    ("long6", "pop", 107, 7, "maj", "full_outro"), ("long7", "house", 123, 9, "min", "full_fast"), ("long8", "house", 126, 4, "min", "full_fast", dict(ending="fade")), ("long9", "reggaeton", 95, 11, "min", "full_new"), ("long10", "trap", 72, 5, "min", "full_new", dict(master=8.)),
    ("drill1", "drill", 142, 7, "min", "drill", dict(master=8.)), ("drill2", "drill", 146.09, 2, "min", "ten", dict(master=8.)), ("drill3", "drill", 140, 9, "min", "drill", dict(master=8., ending="fade")), ("drill4", "trap", 73, 5, "min", "ten", dict(master=9.)),
]

def make(job):
    out, s = job; kw = s[6] if len(s) > 6 else {}; x, t = song(s[0], s[1], s[2], s[3], s[4], F[s[5]], **kw)
    import soundfile as sf
    sf.write(f"{out}/{s[0]}.wav", x, SR, subtype="PCM_16"); json.dump(t, open(f"{out}/{s[0]}.truth.json", "w")); return s[0], round(len(x) / SR)

if __name__ == "__main__":
    out = sys.argv[1]; os.makedirs(out, exist_ok=True); pick = sys.argv[2] if len(sys.argv) > 2 else ""
    with ProcessPoolExecutor(4) as ex: print(*[f"{n}:{d}s" for n, d in ex.map(make, [(out, s) for s in SONGS if pick in s[0]])])
