"""Rend et mesure chaque paire avec l'ancien et le nouvel AutoMix.

    python bench.py CORPUS ANALYSES ANALYSES_SERVEUR SORTIE --tool automix --legacy legacy [--no-lyrics] [--style soft]

CORPUS : `nom.wav` et `nom.truth.json` (voir generate.py). La vérité ne sert qu'à mesurer ; ses zones chantées remplacent aussi
les paroles synchronisées que les applications connaissent (`--no-lyrics` pour s'en passer).
"""
import argparse, json, os, subprocess, sys
from concurrent.futures import ProcessPoolExecutor
import numpy as np, soundfile as sf
from scipy.signal import lfilter, sosfilt, butter

PAIRS = [  # (catégorie, premier, second)
    ("rap → rap", "rap1", "rap2"), ("rap → rap", "rap2", "rap3"), ("rap → reggaeton", "rap2", "regg1"), ("reggaeton → rap", "regg1", "rap1"), ("rap → trap", "rap3", "trap1"),
    ("trap → trap", "trap1", "trap2"), ("trap → trap", "trap2", "trap1"), ("trap (fondu) → trap", "trap3", "trap1"), ("trap → drum and bass", "trap2", "dnb1"), ("pop → pop", "pop1", "pop2"),
    ("pop → pop", "pop2", "silence1"), ("pop → pop longue intro", "pop4", "pop3"), ("pop chantée jusqu'au bout", "pop4", "house1"), ("pop → house", "pop3", "house3"), ("house → house", "house1", "house2"),
    ("house → house", "house3", "house1"), ("house → pop", "house2", "pop4"), ("techno → techno", "techno1", "techno2"), ("house → techno", "house2", "techno1"), ("drum and bass", "dnb1", "dnb2"),
    ("tonalités opposées", "house1", "house3"), ("rock → rock (joué)", "rock1", "rock2"), ("rock → live", "rock3", "live1"), ("live → rock", "live1", "rock1"), ("acoustique (tempo variable)", "acou1", "acou2"),
    ("acoustique → ballade", "acou2", "ball1"), ("ballade → pop", "ball2", "pop1"), ("ballade → ballade", "ball1", "ball2"), ("valse → pop", "waltz1", "pop1"), ("ambiant → house", "amb1", "house1"),
    ("intro parlée", "rap1", "spoken1"), ("long silence de fin", "silence1", "pop2"), ("titre très court", "short1", "trap1"), ("rap → acoustique", "spoken1", "acou1"), ("reggaeton → house", "regg2", "house2"), ("rock → ballade", "rock2", "ball2"),
]

def biquad(kind, f, q=.7071, sr=44100): return butter(2, min(f, sr * .45), kind, fs=sr)
def kweight(x, sr):
    # BS.1770 : étagère aiguë puis passe-haut.
    b, a = [1.53512485958697, -2.69169618940638, 1.19839281085285], [1, -1.69065929318241, .73248077421585]; y = lfilter(b, a, x, axis=0); return lfilter([1, -2, 1], [1, -1.99004745483398, .99007225036621], y, axis=0)
def loud(x, sr, win=.4, hop=.1):
    y = (kweight(x, sr) ** 2).sum(1); c = np.concatenate([[0], np.cumsum(y)]); n, h = int(win * sr), int(hop * sr); i = np.arange(0, len(y) - n, h); return i / sr + win / 2, -.691 + 10 * np.log10((c[i + n] - c[i]) / n + 1e-12)

def stretch(x, sr, rates):
    """rates : [(début en sortie, vitesse)]. WSOLA de ffmpeg, équivalent du mode « timeDomain » d'AVPlayer."""
    if all(abs(r - 1) < 1e-4 for _, r in rates): return x
    cmd = ";".join(f"{t:.3f} atempo tempo {r:.5f}" for t, r in rates[1:]); f = (f"asendcmd=c='{cmd}'," if cmd else "") + f"atempo={rates[0][1]:.5f}"
    p = subprocess.run(["ffmpeg", "-v", "error", "-f", "f32le", "-ar", str(sr), "-ac", "2", "-i", "-", "-af", f, "-f", "f32le", "-"], input=x.astype(np.float32).tobytes(), capture_output=True); return np.frombuffer(p.stdout, np.float32).reshape(-1, 2)

def legacy_render(a, b, p, ga, gb, sr):
    """L'ancien moteur : deux lecteurs, volumes et filtres changés toutes les 25 ms, retour du tempo en 20 paliers."""
    pre = 12; s0 = max(0, p["aStart"] - pre); L = p["length"]; n = int(L * sr); A = a[int(s0 * sr): int((p["aStart"] + L) * sr)].copy() * ga; A = np.pad(A, ((0, max(0, int((p["aStart"] - s0 + L) * sr) - len(A))), (0, 0)))
    r = p["rate"]; src = b[int(p["bStart"] * sr): int((p["bStart"] + (L + 30) * r) * sr)]; B = stretch(src, sr, [(0, r)] + [(L * r + .4 * k, r + (1 - r) * k / 20) for k in range(1, 21)])[: int((L + 12) * sr)] * gb
    k0 = int((p["aStart"] - s0) * sr); F = p["frames"]; step = int(.025 * sr); mz = {}
    def run(x, key, kind, f):
        if f <= (20 if kind == "high" else 0) or (kind == "low" and f >= 18900): return x
        c = biquad(kind, f, sr=sr); z = mz.get(key, np.zeros((2, 2))); y, mz[key] = lfilter(*c, x, axis=0, zi=z); return y
    d = max(1, int(F[0][5] * sr)) if F else 1; echo = np.zeros((n + d + step, 2)); fa, fb = A[k0:k0 + n], B[:n]; oa, ob = np.zeros_like(fa), np.zeros_like(fb)
    for i, f in enumerate(F):
        s, e = i * step, min((i + 1) * step, n)
        if s >= n: break
        xa = run(run(fa[s:e], "ah", "high", f[2]), "al", "low", f[3]); xb = run(run(fb[s:e], "bh", "high", f[7]), "bl", "low", f[8])
        if f[4] > 0: w = echo[s:e]; m = len(xa); echo[s + d: s + d + m] += xa[:, ::-1] * .6 + w[:m] * .45; xa = xa * f[6] + w[:m] * f[4]
        else: xa = xa * f[6]
        oa[s:e], ob[s:e] = xa * f[0], xb * f[1]
    out = np.zeros((k0 + len(B), 2)); out[:k0] = A[:k0]; out[k0:] = B; out[k0:k0 + n] = 0; out[k0:k0 + n] += oa; out[k0:k0 + len(ob)] += ob; return out, k0 / sr

def clicks(x, sr):
    """Discontinuités : dérivée seconde très au-dessus de son voisinage immédiat."""
    d = np.abs(np.diff(x.mean(1), 3)); w = int(.004 * sr); c = np.concatenate([[0], np.cumsum(d)]); m = (c[2 * w:] - c[:-2 * w]) / (2 * w); q = d[w: w + len(m)]; return np.flatnonzero((q > 14 * m[: len(q)]) & (q > .02)) / sr

def measure(mix, at, L, sr, ta, tb, mapA, mapB, gainA, gainB, lowA, lowB, srcA, srcB):
    """at : instant du WAV où le second entre. mapA(t), mapB(t) : positions dans les titres. gain*, low* : niveaux (dB) à l'instant t."""
    r = {}; ts = np.arange(0, L, .05); aud = np.array([gainA(t) > -20 and gainB(t) > -20 for t in ts]); r["overlap"] = float(aud.sum() * .05)
    act = lambda z, x: any(s <= x <= e for s, e in z)
    r["voice_overlap"] = float(sum(.05 for t in ts if gainA(t) > -12 and gainB(t) > -12 and act(ta["voice"], mapA(t)) and act(tb["voice"], mapB(t))))
    r["bass_overlap"] = float(sum(.05 for t in ts if gainA(t) + lowA(t) > -9 and gainB(t) + lowB(t) > -9 and act(ta["bass"], mapA(t)) and act(tb["bass"], mapB(t))))
    last = mapA(L); tl, vl = loud(srcA, sr, 1.0, .5); full = np.median(vl) - 11; r["voice_cut"] = float(sum(.5 for q, v in zip(tl, vl) if q > last and v > full and act(ta["voice"], q))) if ta["end"] - last > .3 else 0.; r["content_cut"] = float(max(0, ta["end"] - last))
    # Écart des temps, là où les deux s'entendent (au double ou à la moitié près).
    grid = np.arange(-22, L + 14, .02); tab = {id(m): [m(t) for t in grid] for m in (mapA, mapB)}; inv = lambda m, x: np.interp(x, tab[id(m)], grid); ba = np.array(ta["beats"][:-1]); bb = np.array(tb["beats"][:-1]); lo, hi = (ts[aud].min(), min(ts[aud].max(), float(inv(mapA, ta['end'] - .3)))) if aud.any() else (0, 0)
    def heard(m, xs):  # tous les instants où l'on entend ces positions : une mesure répétée passe plusieurs fois
        v = np.array(tab[id(m)]); xs = np.asarray(xs, float); return [float(grid[i] + (x - v[i]) / (v[i + 1] - v[i]) * .02) for x in xs for i in np.flatnonzero((v[:-1] <= x) & (x < v[1:]) & (np.diff(v) < .1))]
    pa, pb = ([x for x in heard(m, z) if lo <= x <= hi] for m, z in ((mapA, ba), (mapB, bb))); r["beats"] = None
    if len(pa) > 2 and len(pb) > 2: s, l = (pa, pb) if len(pa) <= len(pb) else (pb, pa); d = np.array([min(abs(np.array(l) - x)) for x in s]) * 1000; r["beats"] = float(np.quantile(d, .9)); r["beats_med"] = float(np.median(d))
    t, v = loud(mix, sr, 1.0, .1); before = v[(t < at) & (t > at - 10)]; after = v[(t > at + L) & (t < at + L + 11)]; mid = v[(t >= at - .5) & (t <= at + L + 1)]
    if len(before) and len(after) and len(mid): lo2, hi2 = min(np.quantile(before, .3), np.quantile(after, .3)), max(np.quantile(before, .9), np.quantile(after, .9)); r["dip"] = float(max(0, lo2 - mid.min())); r["bump"] = float(max(0, mid.max() - hi2))
    else: r["dip"] = r["bump"] = 0.
    r["clip"] = int((np.abs(mix) >= .999).sum()); c = clicks(mix, sr); c = c[(c > at - 18) & (c < at + L + 3)]
    # Un transitoire déjà présent dans les titres n'est pas un clic.
    known = np.concatenate([[at + x for x in heard(mapA, clicks(srcA, sr))] or [-9], [at + x for x in heard(mapB, clicks(srcB, sr))] or [-9]]); r["clicks"] = int(sum(np.min(np.abs(known - x)) > .02 for x in c)); return r

def second(p):
    """Position dans le second titre à l'instant t : sa tête peut entrer à une autre vitesse, ou répéter des mesures."""
    h = p.get("head")
    if not h: return lambda t: p["bStart"] + t
    T, A = [z["t"] for z in h], [z["a"] for z in h]; return lambda t: float(np.interp(t, T, A)) if 0 <= t < p["hand"] else p["bHand"] + t - p["hand"] if t > 0 else A[0] + t

def one(job):
    i, (cat, x, y), o = job; n = f"{i:02d}-{x}-{y}"; wa, wb = f"{o.corpus}/{x}.wav", f"{o.corpus}/{y}.wav"; ta, tb = (json.load(open(f"{o.corpus}/{q}.truth.json")) for q in (x, y)); sa, sb = f"{o.server}/{x}.json", f"{o.server}/{y}.json"
    la, lb = json.load(open(sa))["loudness"], json.load(open(sb))["loudness"]; ga, gb = min(0, -10 - la), min(0, -10 - lb); a, sr = sf.read(wa, dtype="float32", always_2d=True); b, _ = sf.read(wb, dtype="float32", always_2d=True); a, b = [np.repeat(q, 2, 1) if q.shape[1] == 1 else q for q in (a, b)]
    lines = lambda t: [dict(time=x, length=n) for x, n in sorted(t["lines"] + [[e, 0] for _, e in t["voice"]])] if "lines" in t else [q for s, e in t["voice"] for q in [dict(time=float(v), length=30) for v in np.arange(s, e - .5, 2.5)] + [dict(time=e, length=0)]]
    req = dict(style=o.style, gainA=ga, gainB=gb, **({} if o.no_lyrics else dict(lyricsA=lines(ta), lyricsB=lines(tb)))); rq = f"{o.out}/{n}.req.json"; json.dump(req, open(rq, "w")); res = dict(name=n, category=cat, a=x, b=y); new, pj = f"{o.out}/{n}.new.wav", f"{o.out}/{n}.plan.json"
    if os.path.exists(new): os.remove(new)
    q = subprocess.run([o.tool, "render", wa, wb, f"{o.analyses}/{x}.json", f"{o.analyses}/{y}.json", "-r", rq, "-o", new, "--plan", pj], capture_output=True, text=True); p = json.load(open(pj)); mix, _ = sf.read(new, dtype="float32", always_2d=True); lane = lambda k, d=0.: (lambda t, P=p["lanes"].get(k, []): np.interp(t, [z["t"] for z in P], [z["v"] for z in P]) if P else d)
    if p["technique"] == "none": p["map"] = [dict(t=0, a=len(a) / sr), dict(t=1, a=len(a) / sr + 1)]; p["aLead"] = len(a) / sr; p["lead"] = p["length"] = 0
    m = p["map"]; at = min(12, p["aLead"]) + p["lead"]; res["new"] = measure(mix, at, max(.5, p["length"]), sr, ta, tb, lambda t: np.interp(t, [z["t"] for z in m], [z["a"] for z in m]) + max(0, t - m[-1]["t"]) + min(0, t - m[0]["t"]), second(p), lane("aVolume"), lane("bVolume"), lane("aLow"), lane("bLow"), a, b)
    res["new"].update(technique=p["technique"], label=p["label"], length=p["length"], matched=p["beatMatched"], reasons=p["reasons"], score=p["score"], at=at)
    old = f"{o.out}/{n}.old.wav"; lp = json.loads(subprocess.run([o.legacy, sa, sb], capture_output=True, text=True).stdout); F = lp["frames"]; db = lambda g: 20 * np.log10(max(1e-4, g)); fr = lambda t: F[int(np.clip(t / .025, 0, len(F) - 1))]
    mix, at = legacy_render(a, b, lp, 10 ** (ga / 20), 10 ** (gb / 20), sr); sf.write(old, np.clip(mix, -1, 1), sr, subtype="PCM_16"); hp = lambda f: -40 * np.log10(max(1, f / 80)) if f > 25 else 0.
    res["old"] = measure(mix, at, lp["length"], sr, ta, tb, lambda t: lp["aStart"] + t, lambda t: lp["bStart"] + t * lp["rate"], lambda t: db(fr(t)[0] * (1 if fr(t)[4] == 0 else fr(t)[6])), lambda t: db(fr(t)[1]), lambda t: hp(fr(t)[2]), lambda t: hp(fr(t)[7]), a, b); res["old"].update(technique=lp["style"], length=lp["length"], matched=lp["aligned"], rate=lp["rate"], at=at)
    return res

def main():
    ap = argparse.ArgumentParser(); [ap.add_argument(k) for k in ("corpus", "analyses", "server", "out")]; ap.add_argument("--tool", default="automix"); ap.add_argument("--legacy", default="legacy"); ap.add_argument("--no-lyrics", action="store_true"); ap.add_argument("--style", default="normal"); ap.add_argument("--only", default=""); ap.add_argument("--pairs", help="JSON : [[catégorie, premier, second], …], à la place des paires fabriquées"); o = ap.parse_args(); os.makedirs(o.out, exist_ok=True)
    with ProcessPoolExecutor(4) as ex: R = list(ex.map(one, [(i, p, o) for i, p in enumerate(json.load(open(o.pairs)) if o.pairs else PAIRS) if o.only in "-".join(p[1:])]))
    json.dump(R, open(f"{o.out}/results.json", "w"), ensure_ascii=False); f = lambda v: "   –" if v is None else f"{v:5.0f}"
    print(f"{'paire':28} | {'ancien':8} s    temps voix2 coupe basse2 creux bosse clics | {'nouveau':10} s    temps voix2 coupe basse2 creux bosse clics")
    for r in R: print(f"{r['name'][:28]:28} | " + " | ".join(f"{r[k]['technique'][:10]:10}{r[k]['length']:5.1f} {f(r[k]['beats'])}{'*' if r[k]['matched'] else ' '} {r[k]['voice_overlap']:4.1f} {r[k]['voice_cut']:4.1f} {r[k]['bass_overlap']:4.1f} {r[k]['dip']:5.1f} {r[k]['bump']:4.1f} {r[k]['clicks']:3d}{' SAT' if r[k]['clip'] else ''}" for k in ("old", "new")))
    for k in ("old", "new"):
        q = [r[k] for r in R]; al = [x["beats"] for x in q if x["matched"] and x["beats"] is not None]; print(k, dict(cales=len(al), ecart_max_ms=round(max(al, default=0), 1), ecart_median_ms=round(float(np.median(al)), 1) if al else None, sous_15ms=sum(v < 15 for v in al), voix_superposees_s=round(sum(x["voice_overlap"] for x in q), 1), voix_coupee_s=round(sum(x["voice_cut"] for x in q), 1), basses_superposees_s=round(sum(x["bass_overlap"] for x in q), 1), creux_moyen_dB=round(np.mean([x["dip"] for x in q]), 1), bosse_moyenne_dB=round(np.mean([x["bump"] for x in q]), 1), satures=sum(x["clip"] > 0 for x in q), clics=sum(x["clicks"] for x in q), duree_moyenne=round(np.mean([x["length"] for x in q]), 1)))
if __name__ == "__main__": main()
