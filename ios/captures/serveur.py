"""Faux serveur Sona pour les captures du simulateur (voir .github/workflows/ios-captures.yml) : de quoi remplir les écrans
et lire vraiment un son et un clip, sans compte ni donnée de personne."""
import json
import re
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlparse
from urllib.request import urlopen

ICI = Path(__file__).parent
POCHETTE = "https://cdn-images.dzcdn.net/images/cover/311bba0fc112d15f72c8b5a65f0456c1/1000x1000-000000-80-0-0.jpg"


def titre(i, nom, artiste, source="deezer", **plus):
    return {"source": source, "source_id": str(i), "title": nom, "artist": artiste, "album": "Démo", "duration_seconds": 600,
            "cover_url": POCHETTE, "artist_source_id": "77", "album_source_id": "9", **plus}


# Seul le titre 1 a un clip.
TITRES = [titre(1, "Un titre au nom assez long pour devoir défiler dans le lecteur", "Artiste avec clip"),
          titre(2, "Titre sans clip", "Artiste"), titre(3, "Encore un titre", "Artiste"), titre(4, "Le dernier", "Artiste")]
EXCLUS = [titre("e1", "Nuit blanche", "Zecki", "exclusive", tag="Inédit", exclusive=True, lossless=True, artist_source="exclusive"),
          titre("e2", "Démo 2019", "Zecki", "exclusive", tag="Exclu", exclusive=True, artist_source="exclusive"),
          titre("e3", "Au loin", "Ademo", "exclusive", tag="Exclu", exclusive=True, artist_source_id="78")]

RADIOS = [(31061, "Rap français"), (30991, "Pop"), (31021, "Années 2000"), (30771, "Électro"), (37151, "Afro"), (36801, "R&B")]
COMMUNS = [titre(i, nom, "Premier", artists=[{"name": "Premier", "source_id": "77", "role": "main"}, {"name": "Second", "source_id": "78", "role": "main"}, *plus])
           for i, nom, plus in ((5, "Ouverture", []), (6, "À deux", []), (7, "Avec du monde", [{"name": "Invité", "source_id": "79", "role": "featured"}]))]


def deezer(chemin, garde={}):
    """Ce que le vrai serveur prendrait chez Deezer (données publiques), pour des rangées qui ressemblent à la vie."""
    if chemin not in garde:
        try:
            with urlopen(f"https://api.deezer.com/{chemin}", timeout=15) as page:
                garde[chemin] = json.load(page)
        except (OSError, ValueError):
            garde[chemin] = {}
    return garde[chemin]


def titres(liste):
    return [{"source": "deezer", "source_id": str(t["id"]), "title": t["title"], "artist": t["artist"]["name"], "album": t["album"]["title"],
             "duration_seconds": t["duration"], "cover_url": t["album"]["cover_xl"], "artist_source_id": str(t["artist"]["id"]),
             "album_source_id": str(t["album"]["id"])} for t in liste.get("data", [])]


def selection(numero):
    liste = deezer(f"playlist/{numero}?limit=60")
    return liste and {"source": "deezer", "source_id": numero, "title": liste["title"], "artist": "Deezer", "cover_url": liste["picture_xl"],
                      "track_count": liste["nb_tracks"], "duration_seconds": liste["duration"], "tracks": titres(liste["tracks"])}


def reponse(chemin):
    if trouve := re.fullmatch(r"/playlists/deezer/(\d+)", chemin):
        return selection(trouve[1]) or None
    if chemin == "/plays/recent":
        return [{**t, "played_at": f"2026-12-26T{20 - i // 4:02}:00:00Z", "origin": "app"} for i, t in enumerate((selection("3272614282") or {}).get("tracks", [])[:30])]
    if chemin == "/smart/forgotten":
        return (selection("5175061384") or {}).get("tracks", [])[:30]
    if trouve := re.fullmatch(r"/artists/deezer/(\d+)/radio", chemin):
        return titres(deezer(f"artist/{trouve[1]}/radio?limit=25"))
    if chemin.startswith("/djradio/") or chemin.startswith("/browse/radios/"):
        return (selection("9087294502") or {}).get("tracks", [])[:30]
    if chemin == "/releases":
        return [{"source": "deezer", "source_id": t["album_source_id"], "title": t["album"], "artist": t["artist"], "artist_source_id": t["artist_source_id"],
                 "cover_url": t["cover_url"], "release_date": "2026-12-25", "kind": "single", "track_count": 1}
                for t in (selection("1071669561") or {}).get("tracks", [])[:10]]
    if chemin == "/auth/config":
        return {"lastfm_enabled": False, "auth_url": None, "supabase_url": "http://localhost:8900", "supabase_anon_key": "captures"}
    if chemin == "/exclusives":
        return {"tracks": EXCLUS}
    if chemin == "/home/mixes":
        vrais = (selection("3272614282") or {}).get("tracks") or TITRES
        return [{"id": cle, "title": nom, "subtitle": "Artiste, Zecki, Ademo", "covers": [t["cover_url"] for t in vrais[i:i + 4]], "tracks": vrais[i:i + 30]}
                for i, (cle, nom) in enumerate((("daily", "Mix du jour"), ("discoveries", "Découvertes"), ("repeat", "En boucle")))]
    if chemin == "/prefs":
        return {"prefs": {"pins": {"updated_at": 2, "value": [
            {"kind": "playlist", "source": "user", "id": "4", "title": "Soirée", "cover": POCHETTE},
            {"kind": "artist", "source": "deezer", "id": "77", "title": "Premier", "cover": POCHETTE, "round": True},
            {"kind": "album", "source": "deezer", "id": "9", "title": "Album en commun", "cover": POCHETTE},
            {"kind": "other", "source": "", "id": "#/dplaylist/deezer/12", "href": "#/dplaylist/deezer/12", "title": "Rap de nuit", "cover": POCHETTE},
            {"kind": "album", "source": "deezer", "id": "10", "title": "Cinquième, pas dans le widget", "cover": POCHETTE}]}}}
    if chemin == "/browse/radios":
        return [{"title": "Genres", "radios": [{"id": str(i), "title": nom, "picture_url": None} for i, nom in RADIOS]}]
    if chemin == "/albums/deezer/9":
        return {"source": "deezer", "source_id": "9", "title": "Album en commun", "artist": "Premier & Second", "artist_source_id": "77", "year": "2026",
                "cover_url": POCHETTE, "track_count": len(COMMUNS), "duration_seconds": 600, "tracks": COMMUNS,
                "artists": [{"name": "Premier", "source_id": "77", "role": "main"}, {"name": "Second", "source_id": "78", "role": "main"}]}
    if chemin == "/library/track":
        return {"total": len(TITRES), "items": [{"kind": "track", "added_at": "2026-12-20T10:00:00Z", "source": t["source"], "source_id": t["source_id"], "title": t["title"],
                                                 "subtitle": t["artist"], "cover_url": POCHETTE, "track": t} for t in titres(deezer("artist/5288900/radio?limit=25")) or TITRES[1:]]}
    if chemin == "/search":
        return {"query_id": "q", "provider": "deezer", "total": len(TITRES), "tracks": TITRES}
    if trouve := re.fullmatch(r"/tracks/deezer/(\w+)/clip", chemin):
        if trouve[1] != "1":
            return {"available": False}
        return {"available": True, "title": "Clip", "duration_seconds": 600, "video_path": "/clip/image", "audio_path": "/clip/son", "mix": "ready", "shift": 0}
    return None


class Serveur(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def do_GET(self):
        chemin = urlparse(self.path).path
        if chemin.startswith("/stream/") and chemin.count("/") == 3 or chemin == "/clip/son":
            return self.fichier(ICI / "son.m4a", "audio/mp4")
        if chemin == "/clip/image":
            return self.fichier(ICI / "image.mp4", "video/mp4")
        corps = reponse(chemin)
        self.envoie(200 if corps is not None else 404, json.dumps(corps if corps is not None else {"detail": "absent"}).encode())

    do_HEAD = do_GET

    def do_POST(self):
        self.rfile.read(int(self.headers.get("Content-Length") or 0))
        self.envoie(200, b"{}")

    do_PUT = do_PATCH = do_DELETE = do_POST

    def fichier(self, ou, genre):
        tout = ou.read_bytes()
        plage = re.match(r"bytes=(\d+)-(\d*)", self.headers.get("Range") or "")
        if not plage:
            return self.envoie(200, tout, genre)
        debut, fin = int(plage[1]), min(int(plage[2] or len(tout) - 1), len(tout) - 1)
        self.envoie(206, tout[debut:fin + 1], genre, {"Content-Range": f"bytes {debut}-{fin}/{len(tout)}"})

    def envoie(self, code, corps, genre="application/json", plus=None):
        self.send_response(code)
        for nom, valeur in {"Content-Type": genre, "Content-Length": len(corps), "Accept-Ranges": "bytes", **(plus or {})}.items():
            self.send_header(nom, str(valeur))
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(corps)


if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1]) if len(sys.argv) > 1 else 8900), Serveur).serve_forever()
