"""Rejoue ce qu'on a entendu pendant un essai de `banc`, et cherche les blancs.   python mesure.py DOSSIER"""
import glob, os, sys
import numpy as np

def load(p):
    n = p[:-6]; L = open(p).read().split("\n"); rate = float(L[0]); B = np.array([[float(v) for v in l.split()] for l in L[1:] if l and "nan" not in l]); x = np.fromfile(n + ".f32", np.float32).reshape(-1, 2)
    B = B[B[:, 1] + B[:, 2] <= len(x)]  # l'enregistrement s'arrête pendant que la musique joue encore
    T = np.array([[float(v) for v in l.split()] for l in open(n + ".temps").read().split("\n") if l]); return os.path.basename(n), rate, B, x, T

def main(d):
    P = [load(p) for p in sorted(glob.glob(d + "/*.blocs"))]; P = [p for p in P if len(p[4]) and len(p[2]) and p[1] > 0]; ev = [l.split(" ", 1) for l in open(d + "/evenements.txt").read().split("\n") if l]
    sr = 44100; h0 = min(p[4][0, 0] for p in P); h1 = max(p[4][-1, 0] for p in P); out = np.zeros((int((h1 - h0) * sr) + 1, 2), np.float32); notes = []; runs_all = []; edge = []
    for name, rate, B, x, T in P:
        tape = np.zeros((int((B[:, 0].max() + 5) * rate), 2), np.float32); made = np.zeros(len(tape), bool)
        for at, s, n, _ in B: i = int(round(at * rate)); s = int(s); n = int(n); made[max(0, i):max(0, i + n)] = True; i >= 0 and tape[i:i + n].__setitem__(slice(None), x[s:s + n][:len(tape[i:i + n])])
        on = T[:, 2] > 0; off = T[:, 1] - T[:, 0]; k = 0; runs = []
        while k < len(T):
            if not on[k]: k += 1; continue
            j = k
            while j + 1 < len(T) and on[j + 1] and abs(off[j + 1] - off[j]) < .004: j += 1
            if j > k:
                o = float(np.median(off[k:j + 1]))
                # Même décalage avant et après : l'heure a été lue de travers une fois, le lecteur ne s'est pas arrêté.
                if runs and abs(runs[-1][2] - o) < .004 and T[k, 0] - runs[-1][1] < .5: runs[-1] = (runs[-1][0], T[j, 0], runs[-1][2])
                else: runs.append((T[k, 0], T[j, 0], o))
            k = j + 1
        ahead = [at + n / rate - np.interp(h, T[:, 0], T[:, 1]) for at, _, n, h in B if T[0, 0] < h < T[-1, 0]]; frames = B[:, 2]
        # Joué par le lecteur mais jamais passé par notre traitement : un vrai trou, quel que soit le morceau.
        holes = 0; where = []
        for a, b, o in runs: q = made[max(0, int((a + .05 + o) * rate)):int((b - .05 + o) * rate)]; holes += int((~q).sum()); z = np.flatnonzero(np.diff(np.concatenate([[0], (~q).astype(int), [0]]))); where += [(round(a + .05 - h0 + u / rate, 2), round((v - u) / rate * 1000)) for u, v in zip(z[::2], z[1::2])]
        notes.append(f"{name}: jamais rendu {holes / rate * 1000:.0f} ms {where[:6]} ; {len(runs) - 1} arrêt(s), joué {", ".join(f"{a - h0:.2f}-{b - h0:.2f}" for a, b, _ in runs)} ; avance du calcul {np.median(ahead):.2f} s (max {max(ahead):.2f}) ; blocs de {int(np.median(frames))}")
        if runs: w = np.flatnonzero(made); edge.append((w[0] / rate - runs[0][2], w[-1] / rate - runs[-1][2]))
        for a, b, o in runs:
            i, j = int((a - h0) * sr), int((b - h0) * sr); q = ((np.arange(i, j) / sr + h0 + o) * rate).round().astype(int); ok = (q >= 0) & (q < len(tape)); y = np.zeros((j - i, 2), np.float32); y[ok] = tape[q[ok]]; out[i:j] += y; runs_all.append((a, b))
    w = int(.01 * sr); e = 10 * np.log10((out[:len(out) // w * w].reshape(-1, w, 2) ** 2).mean((1, 2)) + 1e-12); big = np.array([np.percentile(e[max(0, i - 60):i + 60], 70) for i in range(len(e))]); quiet = (e < -55) & (big > -35); quiet[:50] = False; quiet[-80:] = False
    gaps = []; i = 0
    while i < len(quiet):
        if quiet[i]:
            j = i
            while j < len(quiet) and quiet[j]: j += 1
            if j - i >= 1: gaps.append((round(i * .01, 2), (j - i) * 10))
            i = j
        i += 1
    for l in notes: print(l)
    for (_, last), (first, _) in zip(edge, edge[1:]): print(f"du dernier son du premier fichier au premier son du second lecteur : {(first - last) * 1000:+.1f} ms")
    for h, t in ev: print(f"{float(h) - h0 if float(h) else 0:7.2f} {t}")
    print(f"Silences d'au moins 10 ms, ceux du morceau compris : {len(gaps)}, le plus long {max([g[1] for g in gaps] or [0])} ms ; crête {np.abs(out).max():.2f} à {np.abs(out).max(1).argmax() / sr:.2f} s")
    try:
        import wave; z = wave.open(d + "/entendu.wav", "wb"); z.setnchannels(2); z.setsampwidth(2); z.setframerate(sr); z.writeframes((np.clip(out, -1, 1) * 32767).astype("<i2").tobytes()); z.close()
    except OSError as err: print(err)
main(sys.argv[1])
