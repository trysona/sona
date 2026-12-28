"""Compare les analyses à la vérité du corpus généré.   python evaluate.py CORPUS ANALYSES [autre_dossier]"""
import glob, json, os, sys
import numpy as np

def f1(ref, est, tol=.07):
    ref, est = np.array([r for r in ref if r > 5]), np.array([e for e in est if e > 5])
    if len(ref) == 0 or len(est) == 0: return 0.
    used = np.zeros(len(est), bool); hit = 0
    for r in ref:
        d = np.abs(est - r); d[used] = 9; i = d.argmin()
        if d[i] <= tol: used[i] = True; hit += 1
    return 2 * hit / (len(ref) + len(est))
def offset(ref, est):
    ref, est = np.array(ref), np.array(est); d = np.array([est[np.abs(est - r).argmin()] - r for r in ref]); return d[np.abs(d) < .07] * 1000

def main():
    c, a = sys.argv[1:3]; rows = []
    print(f"{'titre':10}{'bpm':>7}{'trouvé':>8}{'conf':>6} fixe {'F temps':>8}{'F mes.':>8}{'écart ms':>9}{'±':>6}{'conf mes.':>10}  phr  clé        voix(P/R)  fin       début")
    for p in sorted(glob.glob(c + "/*.truth.json")):
        n = os.path.basename(p)[:-11]; q = f"{a}/{n}.json"
        if not os.path.exists(q): continue
        t, r = json.load(open(p)), json.load(open(q)); b = r["beats"]; db = b[r["downbeat"]::r["meter"]]; end = t["end"]
        o = offset([x for x in t["beats"] if x < end - .2], b) if b else np.array([0.]); fb, fd = f1(t["beats"][:-1], [x for x in b if x < end - .1]), f1(t["downbeats"][:-1], [x for x in db if x < end - .1])
        ph = db[r["phrase"] % 4::4]; fp = np.mean([min(abs(np.array(ph) - x)) < .1 for x in t["phrases"]]) if len(ph) else 0
        v = np.array(r["voice"]) > .1; tv = np.zeros(len(v), bool)
        for z in t["voice"]: tv[int(z[0] * 2): int(np.ceil(z[1] * 2))] = True
        P, R = (v & tv).sum() / max(1, v.sum()), (v & tv).sum() / max(1, tv.sum()); k = r["key"]
        rows.append((fb, fd, abs(np.median(o)) if len(o) else 99, fp, r["tempoConfidence"], r["downbeatConfidence"]))
        print(f"{n:10}{t['bpm']:7.1f}{r['bpm']:8.2f}{r['tempoConfidence']:6.2f} {'oui' if r['steady'] else 'non'}  {fb:8.2f}{fd:8.2f}{np.median(o) if len(o) else 99:9.1f}{np.std(o) if len(o) else 0:6.1f}{r['downbeatConfidence']:10.2f} {fp:4.1f}  {k['number']}{'A' if k['minor'] else 'B'}/{t['key']}{'A' if t['minor'] else 'B'} {k['confidence']:.2f}  {P:.2f}/{R:.2f}  {r['ending']:7} {r['opening']}")
    R = np.array(rows); print(f"\nmoyennes : F temps {R[:,0].mean():.3f}  F mesures {R[:,1].mean():.3f}  écart médian {np.median(R[:,2]):.1f} ms  phrases {R[:,3].mean():.2f}")
if __name__ == "__main__": main()
