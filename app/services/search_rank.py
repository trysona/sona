"""Recherche façon Apple Music : le bon artiste d'abord, ses titres et albums
avec lui, sans les homonymes et inconnus que personne ne cherche.

Miroir de `rust/src/search.rs` : mêmes seuils, mêmes tests."""

from __future__ import annotations

import re

from app.providers.base import AlbumInfo, ArtistInfo, TrackInfo
from app.services.artist_search import _key, name_similarity, rank_artists
from app.services.search import ARTIST_MATCH_RATIO, _core_title

# Artistes demandés à la source avant le tri : les inconnus en partent, il doit rester de quoi remplir la liste.
ARTIST_POOL = 25
# Un artiste suivi par au moins autant de monde peut mener la recherche (ses titres et albums d'abord).
LEAD_FANS = 100_000


def _words(text: str) -> list[str]:
    return [w for w in (_key(part) for part in re.split(r"[\W_]+", text)) if w]


def _word_prefix(query: str, name: str) -> bool:
    """Le nom, mot à mot, commence par la saisie (« aya » → « Aya Nakamura », « schulz » → « Robin Schulz »)."""
    wanted, words = _key(query), _words(name)
    return bool(wanted) and any("".join(words[i:]).startswith(wanted) for i in range(len(words)))


def _whole_words(query: str, name: str) -> bool:
    """La saisie est le début du nom, mots entiers (« nina » → « Nina Simone », pas « Ninajirachi »)."""
    wanted, words = _key(query), _words(name)
    return any("".join(words[:i]) == wanted for i in range(1, len(words) + 1))


def _named_in(query: str, name: str) -> bool:
    """Le nom entier figure dans la saisie (« ninho jefe » → Ninho)."""
    wanted, words = _key(name), _words(query)
    return len(wanted) >= 3 and any(
        "".join(words[i:j]) == wanted for i in range(len(words)) for j in range(i + 1, len(words) + 1)
    )


def tidy_artists(query: str, artists: list[ArtistInfo]) -> list[ArtistInfo]:
    """Les artistes d'une recherche.

    - l'artiste du nom exact mène, sauf si un artiste cent fois plus suivi commence par la saisie (« aya » → Aya Nakamura) ;
    - puis les noms qui commencent par la saisie, les noms ressemblants, et enfin les artistes proches donnés par la source,
      seulement quand la saisie vise un artiste connu (« la mala est » est un titre : aucun artiste n'a à sortir) ;
    - plus le nom est loin de la saisie, plus il faut être suivi pour rester. Un nom tapé (presque) en entier reste
      toujours : un artiste confidentiel se trouve en écrivant son nom.
    """
    wanted = _key(query)
    if not wanted or not artists:
        return list(artists)
    best = max(a.fans or 0 for a in artists)
    exact = max((a.fans or 0 for a in artists if _key(a.name) == wanted), default=None)
    # Tapé en entier, un artiste très suivi éclipse ses quasi-homonymes (Gazo et « Gazoz »).
    shade = exact if exact is not None and exact >= LEAD_FANS else 0
    seen_exact = False
    ranked: list[tuple[int, int, ArtistInfo]] = []
    for a in rank_artists(query, artists):
        fans, near = a.fans or 0, name_similarity(query, a.name)
        if _key(a.name) == wanted:
            # Les homonymes : le plus suivi, et ceux qui comptent à côté de lui.
            tier, floor = 0, max((exact or 0) // 20, min(1_000, best // 200)) if seen_exact else 0
            seen_exact = True
        elif near >= 0.9:
            tier, floor = 1, shade // 20
        elif _word_prefix(query, a.name):
            tier, floor = 1, max(min(1_000, best // 200), shade // (100 if _whole_words(query, a.name) else 20))
        elif near >= ARTIST_MATCH_RATIO or _named_in(query, a.name):
            tier, floor = 2, max(min(5_000, best // 200), shade // 20)
        else:
            tier, floor = 3, min(20_000, best // 50)
        if a.fans is None or fans >= floor:
            # Ressemblants et proches gardent l'ordre de la source.
            ranked.append((tier, -fans if tier <= 1 else 0, a))
    if not any(tier <= 2 and (a.fans is None or a.fans >= LEAD_FANS) for tier, _, a in ranked):
        ranked = [r for r in ranked if r[0] <= 2]
    ranked.sort(key=lambda r: r[:2])
    star = next(
        (r for r in ranked if r[0] == 1 and -r[1] >= LEAD_FANS and exact is not None and -r[1] >= 100 * exact), None
    )
    if star:
        ranked.remove(star)
        ranked.insert(0, star)
        # L'homonyme exact presque inconnu ne garde pas la deuxième place.
        if ranked[1][0] == 0 and (ranked[1][2].fans or 0) < 5_000:
            ranked.append(ranked.pop(1))
    return [a for _, _, a in ranked]


def lead_artist(query: str, ranked: list[ArtistInfo]) -> ArtistInfo | None:
    """L'artiste que vise la saisie, s'il est connu : nom exact, presque exact, ou premier(s) mot(s) entier(s) de son nom."""
    if not ranked or (ranked[0].fans or 0) < LEAD_FANS:
        return None
    first = ranked[0]
    return first if _whole_words(query, first.name) or name_similarity(query, first.name) >= ARTIST_MATCH_RATIO else None


def _on_topic(query: str, lead: ArtistInfo | None, items: list, text) -> list:
    """Une saisie de plusieurs mots dont un résultat au moins les porte tous (« la melo est gangx ») : ceux qui n'en ont
    pas la moitié sont hors sujet et sortent, les complets passent devant. Sans résultat complet (faute de frappe) ou
    avec un artiste visé, rien ne bouge."""
    wanted = _words(query)
    if lead is not None or len(wanted) < 2:
        return items
    hits = []
    for item in items:
        have = _words(text(item))
        # Le dernier mot est peut-être en cours de frappe : son début suffit. Les autres comptent entiers (« est » n'est
        # pas « Estação »).
        hits.append(sum(w in have for w in wanted[:-1]) + any(h.startswith(wanted[-1]) for h in have))
    if len(wanted) not in hits:
        return items
    kept = [(item, n) for item, n in zip(items, hits) if 2 * n >= len(wanted)]
    return [item for item, n in kept if n == len(wanted)] + [item for item, n in kept if n < len(wanted)]


def rank_tracks(query: str, lead: ArtistInfo | None, tracks: list[TrackInfo]) -> list[TrackInfo]:
    """Les titres de l'artiste visé d'abord, puis les autres (ses featurings, les homonymes), et les titres presque jamais
    écoutés à la fin. Un tube qui porte exactement le nom cherché (« Genesis » de Justice, plus écouté que ceux du
    groupe) reste devant."""
    wanted = _key(query)
    tracks = _on_topic(query, lead, tracks, lambda t: f"{t.title} {t.artist} {t.album or ''}")

    def own(t: TrackInfo) -> bool:
        return lead is not None and t.artist_source_id == lead.source_id

    best = max((t.popularity or 0 for t in tracks), default=0)
    own_best = max((t.popularity or 0 for t in tracks if own(t)), default=0)

    def tier(i: int, t: TrackInfo) -> int:
        heard, exact = t.popularity or 0, _core_title(t.title) == wanted
        unknown = t.popularity is not None and heard < best // 10
        if lead is not None and exact and heard >= own_best:
            return 0
        if own(t):
            return 1
        # Sans artiste visé, le premier résultat est celui de `tidy_results` : on n'y touche pas.
        if lead is None and (i == 0 or (exact and not unknown)):
            return 0
        return 3 if unknown else 2

    order = sorted(range(len(tracks)), key=lambda i: tier(i, tracks[i]))
    return [tracks[i] for i in order]


def rank_albums(query: str, lead: ArtistInfo | None, albums: list[AlbumInfo]) -> list[AlbumInfo]:
    """Les albums de l'artiste visé et ceux qui portent le nom cherché d'abord ; une même édition publiée deux fois ne sort
    qu'une fois (la plus complète) ; les homonymes inconnus de l'artiste visé passent à la fin."""
    wanted = _key(query)
    albums = _on_topic(query, lead, albums, lambda a: f"{a.title} {a.artist}")
    kept: dict[tuple[str, str, str | None], AlbumInfo] = {}
    for a in albums:
        key = (_key(a.title), _key(a.artist), a.record_type)
        if key not in kept or (a.track_count or 0) > (kept[key].track_count or 0):
            kept[key] = a

    def tier(a: AlbumInfo) -> int:
        artist = _key(a.artist)
        if (lead is not None and a.artist_source_id == lead.source_id) or (_core_title(a.title) == wanted and artist != wanted):
            return 0
        if artist == wanted:
            return 3 if lead else 1
        return 1 if _word_prefix(query, a.title) or _word_prefix(query, a.artist) else 2

    return sorted(kept.values(), key=tier)
