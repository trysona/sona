package fr.trysona.sona.net

import kotlinx.serialization.encodeToString

/** Appels typés de l'API (équivalent de `APIClient.swift`, ajoutés au fil des écrans portés). */
object SonaApi {
    private val json get() = Api.json

    suspend fun search(query: String?, queryId: String? = null, offset: Int = 0): SearchResponse =
        Api.get("/search", mapOf("q" to query, "query_id" to queryId, "offset" to offset.toString()))

    suspend fun searchArtists(query: String, limit: Int = 8): List<Artist> =
        Api.get("/search/artists", mapOf("q" to query, "limit" to limit.toString()))

    suspend fun searchAlbums(query: String, limit: Int = 8): List<Album> =
        Api.get("/search/albums", mapOf("q" to query, "limit" to limit.toString()))

    suspend fun suggest(query: String, limit: Int = 8): List<SearchSuggestion> =
        Api.get("/search/suggest", mapOf("q" to query, "limit" to limit.toString()))

    suspend fun resolve(text: String): ResolvedLink =
        Api.post("/resolve", json.encodeToString(mapOf("text" to text)))

    suspend fun album(source: String, id: String): Album = Api.get("/albums/$source/$id")
    suspend fun playlist(source: String, id: String): Album = Api.get("/playlists/$source/$id")
    suspend fun artist(source: String, id: String): Artist = Api.get("/artists/$source/$id")
    suspend fun artistTopTracks(source: String, id: String): List<Track> = Api.get("/artists/$source/$id/top-tracks")
    suspend fun artistAlbums(source: String, id: String): ArtistAlbums = Api.get("/artists/$source/$id/albums")
    suspend fun relatedArtists(source: String, id: String): List<Artist> = Api.get("/artists/$source/$id/related")
    suspend fun artistBio(source: String, id: String): ArtistBio = Api.get("/artists/$source/$id/bio")
    suspend fun artistMotion(source: String, id: String): MotionVideo = Api.get("/artists/$source/$id/motion")
    suspend fun artistRadio(source: String, id: String): List<Track> = Api.get("/artists/$source/$id/radio")

    suspend fun djRadio(seed: Track, exclude: List<String>): List<Track> =
        Api.get("/djradio/${seed.source}/${seed.sourceId}", mapOf("title" to seed.title, "artist" to seed.artist, "exclude" to exclude.joinToString(",")))

    suspend fun radioGroups(): List<RadioGroup> = Api.get("/browse/radios")
    suspend fun radioTracks(id: String): List<Track> = Api.get("/radios/$id/tracks")

    /** `null` : pas de paroles connues (404). */
    suspend fun lyrics(track: Track, refresh: Boolean = false): Lyrics? = try {
        Api.get<Lyrics>("/lyrics", buildMap {
            put("title", track.title); put("artist", track.artist)
            if (refresh) put("refresh", "true")
            track.album?.let { put("album", it) }
            track.durationSeconds?.takeIf { it > 0 }?.let { put("duration", it.toString()) }
        })
    } catch (e: ApiError.Server) { if (e.status == 404) null else throw e }

    suspend fun library(kind: String, offset: Int = 0, limit: Int = 50): LibraryPage =
        Api.get("/library/$kind", mapOf("offset" to offset.toString(), "limit" to limit.toString()))

    suspend fun addToLibrary(kind: String, source: String, sourceId: String) {
        Api.send("/library/$kind", "POST", body = json.encodeToString(SourceBody(source, sourceId)))
    }

    suspend fun removeFromLibrary(kind: String, source: String, sourceId: String) {
        Api.send("/library/$kind/$source/$sourceId", "DELETE")
    }

    suspend fun submitPlays(plays: List<PlayPayload>) { Api.send("/plays", "POST", body = json.encodeToString(PlaysBody(plays))) }

    suspend fun nowPlaying(t: Track, position: Double) {
        Api.send("/plays/now", "POST", body = json.encodeToString(NowPlayingBody(
            t.title, t.artist, t.album, t.durationSeconds, t.source, t.sourceId, t.coverUrl, t.artistSourceId, t.albumSourceId, position)))
    }

    suspend fun stopNowPlaying() { Api.send("/plays/now", "DELETE") }

    suspend fun settings(): UserSettings = Api.get("/settings")

    suspend fun prepareStream(source: String, id: String, quality: String) {
        Api.send("/stream/$source/$id/prepare", "POST", mapOf("quality" to quality, "format" to "auto"))
    }

    fun streamUrl(source: String, id: String, quality: String): String =
        Api.url("/stream/$source/$id", mapOf("quality" to quality, "format" to "auto")).toString()
}
