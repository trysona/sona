#!/usr/bin/env python3
"""Mixe deux titres avec le vrai cœur d'AutoMix et explique le choix.

    python3 automix/mixer.py premier.mp3 second.m4a [-o mix.wav] [--style auto|soft|normal|energetic] [--paroles premier.lrc second.lrc]

Le résultat contient les 12 s avant et les 12 s après la transition. Il faut ffmpeg, cmake et un compilateur C++.
Tout reste sur l'ordinateur ; rien n'est envoyé ni gardé.
"""
import argparse, json, os, re, shutil, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))


def tool():
    build = os.path.join(HERE, "build")
    exe = next((p for p in (os.path.join(build, n) for n in ("automix", "automix.exe", "Release/automix.exe")) if os.path.isfile(p)), None)
    if exe and os.path.getmtime(exe) > max(os.path.getmtime(os.path.join(HERE, "core", f)) for f in os.listdir(os.path.join(HERE, "core"))): return exe
    print("Compilation de l'outil…", file=sys.stderr)
    subprocess.run(["cmake", "-S", HERE, "-B", build, "-DCMAKE_BUILD_TYPE=Release"], check=True, stdout=subprocess.DEVNULL)
    subprocess.run(["cmake", "--build", build, "--config", "Release", "--target", "automix", "-j", "4"], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return next(p for p in (os.path.join(build, n) for n in ("automix", "automix.exe", "Release/automix.exe")) if os.path.isfile(p))


def lyrics(path):
    """Fichier .lrc : [mm:ss.cc] texte."""
    lines = []
    for raw in open(path, encoding="utf-8", errors="replace"):
        text = re.sub(r"\[[^\]]*\]", "", raw).strip()
        lines += [{"time": int(m) * 60 + float(s), "length": len(text) if any(c.isalpha() for c in text) else 0} for m, s in re.findall(r"\[(\d+):(\d+(?:\.\d+)?)\]", raw)]
    return sorted(lines, key=lambda x: x["time"])


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("premier"); ap.add_argument("second"); ap.add_argument("-o", default="mix.wav")
    ap.add_argument("--style", default="auto", choices=["auto", "soft", "normal", "energetic"]); ap.add_argument("--paroles", nargs=2, metavar=("A.lrc", "B.lrc"))
    o = ap.parse_args()
    for need in ("ffmpeg", "cmake"):
        if not shutil.which(need): sys.exit(f"Il manque {need}.")
    exe = tool()
    with tempfile.TemporaryDirectory() as d:
        at = lambda n: os.path.join(d, n)
        for k, src in (("a", o.premier), ("b", o.second)):
            if subprocess.run(["ffmpeg", "-v", "error", "-i", src, "-vn", "-ac", "2", "-ar", "44100", "-c:a", "pcm_s16le", at(k + ".wav")]).returncode: sys.exit(f"Illisible : {src}")
            subprocess.run([exe, "analyze", at(k + ".wav"), "-o", at(k + ".json")], check=True, stderr=subprocess.DEVNULL)
        a, b = (json.load(open(at(k + ".json"))) for k in "ab")
        ask = {"style": o.style, "gainA": min(0, -10 - a["loudness"]), "gainB": min(0, -10 - b["loudness"])}
        if o.paroles: ask.update(lyricsA=lyrics(o.paroles[0]), lyricsB=lyrics(o.paroles[1]))
        json.dump(ask, open(at("r.json"), "w"))
        subprocess.run([exe, "plan", at("a.json"), at("b.json"), "-r", at("r.json"), "-o", at("p.json")], check=True)
        p = json.load(open(at("p.json")))
        print(f"{p['label']} (note {p['score']:.2f})", *p["reasons"], sep="\n  ")
        if p["technique"] == "none": return print("Pas de mix : les deux titres s'enchaînent simplement.")
        print(f"  Le second titre entre à {p['aEntry']:.1f} s du premier ; la transition dure {p['length']:.1f} s.")
        subprocess.run([exe, "render", at("a.wav"), at("b.wav"), at("a.json"), at("b.json"), "-r", at("r.json"), "-o", o.o], check=True, stderr=subprocess.DEVNULL)
        print("Écoute :", os.path.abspath(o.o))


if __name__ == "__main__": main()
