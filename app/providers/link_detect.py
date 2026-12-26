from __future__ import annotations

import re
from dataclasses import dataclass
from urllib.parse import urlparse

import httpx

from app.providers.base import TrackInfo

URL_RE = re.compile(r"https?://\S+")

# Seuls ces sites sont suivis : sinon un lien piégé ferait contacter n'importe quelle adresse par le serveur.
_SHORT_HOSTS = {"deezer.page.link", "link.deezer.com", "on.soundcloud.com"}

_DEEZER_RE = re.compile(
    r"deezer\.com/(?:[a-z]{2}/)?(track|album|artist|playlist)/(\d+)", re.IGNORECASE
)
_SPOTIFY_RE = re.compile(
    r"(?:open|play)\.spotify\.com/(?:intl-[a-z]{2}/)?(?:embed/)?(?:user/[^/\s]+/)?(track|album|artist|playlist)/([A-Za-z0-9]+)",
    re.IGNORECASE,
)
_SPOTIFY_URI_RE = re.compile(r"\bspotify:(?:user:[^:\s]+:)?(track|album|artist|playlist):([A-Za-z0-9]+)", re.IGNORECASE)
_APPLE_RE = re.compile(
    r"music\.apple\.com/([a-z]{2})/(album|artist|playlist)/[^/?]+/([A-Za-z0-9.]+)",
    re.IGNORECASE,
)
_YOUTUBE_WATCH_RE = re.compile(
    r"(?:music\.)?youtube\.com/watch\?[^ ]*\bv=([A-Za-z0-9_-]{6,})", re.IGNORECASE
)
_YOUTUBE_SHORT_RE = re.compile(r"youtu\.be/([A-Za-z0-9_-]{6,})", re.IGNORECASE)
_YOUTUBE_PLAYLIST_RE = re.compile(
    r"(?:music\.)?youtube\.com/playlist\?[^ ]*\blist=([A-Za-z0-9_-]+)", re.IGNORECASE
)
# SoundCloud : « compte/sets/playlist », « compte/likes », « compte/titre ».
_SOUNDCLOUD_RE = re.compile(
    r"(?:www\.|m\.)?soundcloud\.com/([A-Za-z0-9_-]+)(?:/(sets)/([A-Za-z0-9_-]+)|/(likes)\b|/([A-Za-z0-9_-]+))?",
    re.IGNORECASE,
)
# Pages du site, pas des comptes ; et pages d'un compte qui ne sont pas des titres.
_SOUNDCLOUD_RESERVED = frozenset({
    "discover", "search", "you", "stream", "charts", "upload", "settings", "pages", "mobile", "jobs",
    "terms-of-use", "imprint", "people", "tags", "stations", "messages", "notifications", "signin",
})
_SOUNDCLOUD_PAGES = frozenset({
    "tracks", "albums", "reposts", "followers", "following", "popular-tracks", "comments", "spotlight",
})


@dataclass(slots=True)
class DetectedLink:
    source: str  # "deezer" | "spotify" | "apple" | "youtube" | "soundcloud"
    kind: str  # "track" | "album" | "artist" | "playlist" | "likes" (SoundCloud)
    ref: str  # id, or for apple: "<store>:<id>", for youtube video id, for soundcloud the canonical URL


def spotify_uris_to_links(text: str) -> str:
    """Adresses de l'appli Spotify (`spotify:playlist:…`) écrites comme des liens du site."""
    return _SPOTIFY_URI_RE.sub(lambda m: f"https://open.spotify.com/{m[1].lower()}/{m[2]}", text)


def extract_first_url(text: str) -> str | None:
    match = URL_RE.search(text)
    return match.group(0) if match else None


def _parse(url: str) -> DetectedLink | None:
    m = _DEEZER_RE.search(url)
    if m:
        kind, ref = m.group(1).lower(), m.group(2)
        return DetectedLink("deezer", kind, ref)

    m = _SPOTIFY_RE.search(url)
    if m:
        kind, ref = m.group(1).lower(), m.group(2)
        return DetectedLink("spotify", kind, ref)

    m = _APPLE_RE.search(url)
    if m:
        kind = m.group(2).lower()
        ref = m.group(3)
        # Un lien de morceau Apple Music est un lien d'album avec ?i=<track_id>
        i_match = re.search(r"[?&]i=(\d+)", url)
        if i_match:
            return DetectedLink("apple", "track", i_match.group(1))
        return DetectedLink("apple", kind, ref)

    m = _YOUTUBE_PLAYLIST_RE.search(url)
    if m:
        return DetectedLink("youtube", "playlist", m.group(1))

    m = _YOUTUBE_WATCH_RE.search(url)
    if m:
        return DetectedLink("youtube", "track", m.group(1))

    m = _YOUTUBE_SHORT_RE.search(url)
    if m:
        return DetectedLink("youtube", "track", m.group(1))

    return _parse_soundcloud(url)


def _parse_soundcloud(url: str) -> DetectedLink | None:
    m = _SOUNDCLOUD_RE.search(url)
    if not m or m.group(1).lower() in _SOUNDCLOUD_RESERVED:
        return None
    user = m.group(1)
    # Adresse d'API (« api.soundcloud.com/tracks/123 », voir `track_url`).
    if user.lower() == "tracks" and (m.group(5) or "").isdigit():
        return DetectedLink("soundcloud", "track", f"https://api.soundcloud.com/tracks/{m.group(5)}")
    if m.group(2):
        return DetectedLink("soundcloud", "playlist", f"https://soundcloud.com/{user}/sets/{m.group(3)}")
    if m.group(4):
        return DetectedLink("soundcloud", "likes", f"https://soundcloud.com/{user}/likes")
    if m.group(5) and m.group(5).lower() not in _SOUNDCLOUD_PAGES:
        return DetectedLink("soundcloud", "track", f"https://soundcloud.com/{user}/{m.group(5)}")
    return None


async def resolve_link(text: str) -> DetectedLink | None:
    """Détecte un lien Deezer/Spotify/Apple Music/YouTube dans un texte libre.

    Résout aussi les liens courts Deezer (deezer.page.link / link.deezer.com)
    en suivant la redirection avant analyse.
    """
    url = extract_first_url(text)
    if not url:
        return None

    detected = _parse(url)
    if detected:
        return detected

    if (urlparse(url).hostname or "").lower() in _SHORT_HOSTS:
        try:
            async with httpx.AsyncClient(follow_redirects=True, timeout=10) as client:
                resp = await client.head(url)
                final_url = str(resp.url)
        except httpx.HTTPError:
            return None
        return _parse(final_url)

    return None


def track_url(track: TrackInfo) -> str | None:
    """URL publique canonique d'un morceau, ou None si on ne sait pas la bâtir.

    Inverse de `resolve_link` : ce que cette fonction produit doit être
    re-détectable par `_parse`, puisque c'est ainsi qu'un morceau choisi dans
    le panneau de suggestions (mode inline) revient à l'écran Morceau.
    """
    if track.source == "deezer":
        return f"https://www.deezer.com/track/{track.source_id}"
    if track.source == "spotify":
        return f"https://open.spotify.com/track/{track.source_id}"
    if track.source == "youtube":
        return f"https://www.youtube.com/watch?v={track.source_id}"
    if track.source == "soundcloud":
        return f"https://api.soundcloud.com/tracks/{track.source_id}"
    if track.source == "apple" and track.album_source_id:
        # Apple Music n'a pas d'URL de morceau isolée : c'est l'album + ?i=<id>.
        return f"https://music.apple.com/us/album/song/{track.album_source_id}?i={track.source_id}"
    return None
