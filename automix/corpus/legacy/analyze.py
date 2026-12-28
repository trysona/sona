"""Analyse d'aujourd'hui (celle du serveur), pour l'ancien AutoMix.   python analyze.py DOSSIER SORTIE   (depuis la racine du dépôt)"""
import glob, json, os, sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path
sys.path.insert(0, str(Path(__file__).parents[3]))
from app.services import audio_analysis  # noqa: E402

def one(job):
    a = audio_analysis.analyze(Path(job[0]), "ffmpeg"); d = a.__dict__ if hasattr(a, "__dict__") else {k: getattr(a, k) for k in a.__slots__}
    d = dict(d); d.setdefault("end", d.pop("end_time", None)); json.dump(d, open(job[1], "w"))

if __name__ == "__main__":
    src, out = sys.argv[1:3]; os.makedirs(out, exist_ok=True); files = sys.argv[3:] or glob.glob(src + "/*.wav")
    with ProcessPoolExecutor(4) as ex: list(ex.map(one, [(f, f"{out}/{os.path.basename(f)[:-4]}.json") for f in files]))
