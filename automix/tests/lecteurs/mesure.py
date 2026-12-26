"""Rejoue ce qu'on a entendu pendant un essai de `banc`, et cherche les blancs.   python mesure.py DOSSIER"""
import glob, os, sys
import numpy as np

def load(p):
    n = p[:-6]; L = open(p).read().split("\n"); rate = float(L[0]); B = np.array([[float(v) for v in l.split()] for l in L[1:] if l and "nan" not in l]); x = np.fromfile(n + ".f32", np.float32).reshape(-1, 2)
    T = np.array([[float(v) for v in l.split()] for l in open(n + ".temps").read().split("\n") if l]); return os.path.basename(n), rate, B, x, T

def main(d):
    P = [load(p) for p in sorted(glob.glob(d + "/*.blocs"))]; P = [p for p in P if len(p[4]) and len(p[2]) and p[1] > 0]; ev = [l.split(" ", 1) for l in open(d + "/evenements.txt").read().split("\n") if l]
    sr = 44100; h0 = min(p[4][0, 0] for p in P); h1 = max(p[4][-1, 0] for p in P); out = np.zeros((int((h1 - h0) * sr) + 1, 2), np.float32); notes = []; runs_all = []
    for name, rate, B, x, T in P:
        tape = np.zeros((int((B[:, 0].max() + 5) * rate), 2), np.float32)
        for at, s, n, _ in B: i = int(round(at * rate)); s = int(s); n = int(n); i >= 0 and tape[i:i + n].__setitem__(slice(None), x[s:s + n][:len(tape[i:i + n])])
        on = T[:, 2] > 0; off = T[:, 1] - T[:, 0]; k = 0; runs = []
        while k < len(T):
            if not on[k]: k += 1; continue
            j = k
            while j + 1 < len(T) and on[j + 1] and abs(off[j + 1] - off[j]) < .004: j += 1
            if j > k: runs.append((T[k, 0], T[j, 0], float(np.median(off[k:j + 1]))))
            k = j + 1
        ahead = [at + n / rate - np.interp(h, T[:, 0], T[:, 1]) for at, _, n, h in B if T[0, 0] < h < T[-1, 0]]; frames = B[:, 2]
        notes.append(f"{name}: {len(runs)} passages {[(round(a - h0, 2), round(b - h0, 2)) for a, b, _ in runs]} ; avance du calcul {np.median(ahead):.2f} s (max {max(ahead):.2f}) ; blocs de {int(np.median(frames))}")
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
    for h, t in ev: print(f"{float(h) - h0 if float(h) else 0:7.2f} {t}")
    print(f"BLANCS : {len(gaps)} {gaps[:12]} ; crête {np.abs(out).max():.2f}")
    try:
        import wave; z = wave.open(d + "/entendu.wav", "wb"); z.setnchannels(2); z.setsampwidth(2); z.setframerate(sr); z.writeframes((np.clip(out, -1, 1) * 32767).astype("<i2").tobytes()); z.close()
    except OSError as err: print(err)
main(sys.argv[1])
