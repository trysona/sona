"""Classement de la recherche (mêmes cas que `rust/src/search.rs`), relevés sur Deezer en décembre 2026."""

from __future__ import annotations

from app.providers.base import AlbumInfo, ArtistInfo, TrackInfo
from app.services.search_rank import lead_artist, rank_albums, rank_tracks, tidy_artists


def artist(source_id: str, name: str, fans: int) -> ArtistInfo:
    return ArtistInfo(source="deezer", source_id=source_id, name=name, picture_url=None, fans=fans)


def names(query: str, *found: tuple[str, int]) -> list[str]:
    return [a.name for a in tidy_artists(query, [artist(n, n, f) for n, f in found])]


def track(title: str, artist_id: str, heard: int) -> TrackInfo:
    found = TrackInfo(
        source="deezer", source_id=title, title=title, artist=artist_id, album=None, year=None, duration_seconds=180,
        cover_url=None, artist_source_id=artist_id,
    )
    found.popularity = heard
    return found


def test_unknown_artists_do_not_pollute_the_search():
    assert names(
        "gazo", ("Gazo", 2_247_494), ("Ninho", 9_167_466), ("GAZO", 84), ("gazo", 97), ("Gazoz", 1_500), ("Kai Du M", 6_639),
        ("LVZ", 114_270),
    ) == ["Gazo", "Ninho", "LVZ"]
    assert names("aya", ("Aya Nakamura", 2_841_559), ("Anitta", 7_434_135), ("AYA", 118), ("aya", 1_302), ("Aya", 35)) == [
        "Aya Nakamura", "Anitta", "aya",
    ]
    assert names("nina", ("Nina Simone", 2_573_041), ("Nina", 3_449), ("NINA ", 69), ("Nina Nesbitt", 43_694)) == [
        "Nina Simone", "Nina Nesbitt", "Nina",
    ]
    assert names("favé", ("Favé", 509_013), ("FAVE", 45_135), ("Dave", 548_240), ("Fave", 18)) == ["Favé", "FAVE", "Dave"]


def test_a_name_typed_in_full_is_always_found():
    assert names("ziakhus", ("Ziak", 638_684), ("Ziakhus", 56)) == ["Ziakhus", "Ziak"]
    assert names("eiak", ("Ziak", 638_684), ("Sia", 9_000_000))[0] == "Ziak"
    assert names("ninho jefe", ("Ninho", 9_167_466)) == ["Ninho"]


def test_searching_a_title_shows_no_unrelated_artist():
    assert names("la mala est", ("Mulatu Astatke", 58_801), ("La mala times", 17), ("Calle 13", 1_259_559)) == []


def test_songs_of_the_wanted_artist_come_first():
    genesis = lead_artist("genesis", [artist("g", "Genesis", 900_000)])
    found = rank_tracks("genesis", genesis, [
        track("Genesis", "justice", 900), track("Autre", "x", 850), track("Mama", "g", 700), track("Genesis", "inconnu", 20),
    ])
    assert [(t.title, t.artist) for t in found] == [("Genesis", "justice"), ("Mama", "g"), ("Autre", "x"), ("Genesis", "inconnu")]
    assert lead_artist("music sounds", [artist("m", "Music Sounds", 40)]) is None
    found = rank_tracks("autre chose", None, [track("A", "a", 900), track("B", "b", 10), track("C", "c", 500)])
    assert [t.title for t in found] == ["A", "C", "B"]
    # Un album écrit en entier : ses titres d'abord, puis ce qui s'en approche.
    songs = [track("La mélo du quartier", "x", 500), track("Lady Mélody", "x", 500), track("SOBAD", "x", 500)]
    for song, album in zip(songs, ("Mon berger", "Mon paradis", "LA MELO EST GANGX")):
        song.album = album
    assert [t.title for t in rank_tracks("la melo est gangx", None, songs)] == ["SOBAD", "La mélo du quartier"]


def test_albums_of_the_wanted_artist_come_first():
    def album(title: str, name: str, artist_id: str, count: int) -> AlbumInfo:
        return AlbumInfo(
            source="deezer", source_id=title, title=title, artist=name, artist_source_id=artist_id, year=None, cover_url=None,
            track_count=count, duration_seconds=None, record_type="album",
        )

    sch = lead_artist("sch", [artist("s", "SCH", 3_014_312)])
    found = rank_albums("sch", sch, [
        album("School", "Madonna", "m", 2), album("Perdu", "Sch", "inconnu", 3), album("A7", "SCH", "s", 14), album("A7", "SCH", "s", 16),
    ])
    assert [(a.title, a.track_count) for a in found] == [("A7", 16), ("School", 2), ("Perdu", 3)]
    # Un album écrit en entier : les albums sans rapport ne sortent plus.
    everything = [
        album("LA MELO EST GANGX", "Gazo", "g", 13), album("LA MELO EST DANS LA BOUNCE", "Genezio", "n", 1),
        album("Estação Melodia", "Luiz Melodia", "l", 12), album("Megőrülök Érted", "Mystery Gang", "y", 9),
    ]
    assert [a.title for a in rank_albums("la melo est gangx", None, everything)] == [
        "LA MELO EST GANGX", "LA MELO EST DANS LA BOUNCE",
    ]
    assert len(rank_albums("la mello est gangz", None, everything)) == 4
