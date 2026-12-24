import Foundation
import UniformTypeIdentifiers

enum APIError: LocalizedError {
    case notConfigured
    case invalidResponse
    case server(status: Int, message: String)
    /// Compte banni ou suspendu (403 `{"error": "sanctioned", …}`) : l'app affiche l'écran de sanction.
    case sanctioned(Sanction)

    struct Sanction: Equatable {
        var status: String
        var reason: String?
        var until: String?
    }

    /// Erreur d'une réponse HTTP non réussie : une sanction est reconnue à son corps, tout le reste reste une erreur serveur.
    static func failure(status: Int, data: Data) -> APIError {
        if status == 403, let object = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any], object["error"] as? String == "sanctioned" {
            return .sanctioned(Sanction(status: object["status"] as? String ?? "banned", reason: object["reason"] as? String, until: object["until"] as? String))
        }
        return .server(status: status, message: serverMessage(from: data))
    }

    var errorDescription: String? {
        switch self {
        case .sanctioned(let sanction):
            return sanction.status == "suspended" ? "Ton compte est suspendu." : "Ton compte a été banni."
        case .notConfigured:
            return "Renseigne l'adresse du serveur et le jeton dans Réglages."
        case .invalidResponse:
            return "Réponse du serveur incompréhensible."
        case .server(let status, let message):
            switch status {
            // Le serveur explique le refus (hôte qui n'a pas ouvert les ajouts, compte en attente…) : on le dit tel quel.
            case 401: return message.isEmpty ? "Session expirée : reconnecte-toi." : message
            case 403: return message.isEmpty ? "Accès refusé." : message
            case 404: return message.isEmpty ? "Introuvable." : message
            case 502, 503, 504:
                // Sans texte : c'est le proxy HTTPS qui répond à la place de
                // l'API (arrêtée, en train de redémarrer, machine saturée).
                return message.isEmpty || message.hasPrefix("<")
                    ? "Le serveur ne répond pas pour l'instant (il redémarre peut-être). Réessaie dans un moment."
                    : message
            default: return message.isEmpty ? "Erreur \(status) du serveur." : message
            }
        }
    }

    /// FastAPI répond `{"detail": "…"}` : on n'affiche que ce texte-là, pas
    /// le JSON brut (qui finissait tel quel à l'écran).
    static func serverMessage(from data: Data) -> String {
        if let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] {
            if let detail = object["detail"] as? String { return detail }
            if let details = object["detail"] as? [[String: Any]],
               let first = details.first?["msg"] as? String { return first }
        }
        return String(data: data, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    }
}

/// Client de l'API privée Sona (voir `app/api/` côté serveur). Un seul
/// utilisateur, un seul jeton fixe — pas d'auth OAuth ni de session.
final class APIClient {
    static let shared = APIClient()

    private let session: URLSession
    private let decoder: JSONDecoder

    init(session: URLSession = .shared) {
        self.session = session
        self.decoder = JSONDecoder()
        // Chaque modèle porte ses propres `CodingKeys` (voir Models.swift) :
        // `.convertFromSnakeCase` transforme "cover_url" en "coverUrl", pas
        // "coverURL", et échoue silencieusement sur les champs optionnels.
    }

    private func request(
        _ path: String, method: String = "GET", query: [URLQueryItem] = [], bodyData: Data? = nil,
        authenticated: Bool = true
    ) throws -> URLRequest {
        guard let base = APIConfig.shared.baseURL, !authenticated || APIConfig.shared.isConfigured else {
            throw APIError.notConfigured
        }
        var components = URLComponents(url: base.appendingPathComponent(path), resolvingAgainstBaseURL: false)
        if !query.isEmpty { components?.queryItems = query }
        guard let url = components?.url else { throw APIError.invalidResponse }

        var req = URLRequest(url: url)
        req.httpMethod = method
        if authenticated {
            req.setValue("Bearer \(APIConfig.shared.bearer)", forHTTPHeaderField: "Authorization")
        }
        if let bodyData {
            req.setValue("application/json", forHTTPHeaderField: "Content-Type")
            req.httpBody = bodyData
        }
        return req
    }

    /// `JSONEncoder.encode<T: Encodable>` exige un type concret : un
    /// paramètre `Encodable` existentiel ne s'y prête pas (`Encodable` ne se
    /// conforme pas à lui-même). On encode donc le corps chez l'appelant,
    /// qui connaît le type concret, et on ne fait circuler que du `Data`.
    private func encode(_ body: some Encodable) throws -> Data {
        try JSONEncoder().encode(body)
    }

    /// Une connexion restée ouverte peut avoir été fermée par le serveur
    /// (ou son proxy HTTPS) entre deux requêtes : iOS le découvre en
    /// réutilisant la connexion et renvoie « The network connection was
    /// lost ». Une nouvelle tentative, sur une connexion neuve, passe.
    private func perform(_ original: URLRequest) async throws -> (Data, URLResponse) {
        var req = original
        // Compte Sona : le jeton d'accès Supabase est court ; on le renouvelle avant de l'envoyer.
        if req.value(forHTTPHeaderField: "Authorization") != nil, let fresh = try await SupabaseAuth.shared.freshAccessToken() {
            req.setValue("Bearer \(fresh)", forHTTPHeaderField: "Authorization")
        }
        do {
            return try await session.data(for: req)
        } catch let error as URLError where error.code == .networkConnectionLost {
            try await Task.sleep(for: .milliseconds(400))
            return try await session.data(for: req)
        }
    }

    private func send<T: Decodable>(_ req: URLRequest) async throws -> T {
        let (data, response) = try await perform(req)
        guard let http = response as? HTTPURLResponse else { throw APIError.invalidResponse }
        guard (200..<300).contains(http.statusCode) else {
            throw APIError.failure(status: http.statusCode, data: data)
        }
        return try decoder.decode(T.self, from: data)
    }

    private func sendNoContent(_ req: URLRequest) async throws {
        let (data, response) = try await perform(req)
        guard let http = response as? HTTPURLResponse else { throw APIError.invalidResponse }
        guard (200..<300).contains(http.statusCode) else {
            throw APIError.failure(status: http.statusCode, data: data)
        }
    }

    // MARK: - Compte

    func authConfig() async throws -> AuthConfig {
        var req = try request("/auth/config", authenticated: false)
        req.timeoutInterval = SupabaseAuth.timeout
        return try await send(req)
    }

    func loginWithLastfm(token: String) async throws -> LoginResponse {
        struct Body: Encodable { let token: String }
        let data = try encode(Body(token: token))
        return try await send(try request("/auth/lastfm", method: "POST", bodyData: data, authenticated: false))
    }

    /// Rattache au compte Sona connecté l'ancien compte dont l'appareil gardait la session.
    func linkLegacy(sessionToken: String) async throws {
        struct Body: Encodable { let session_token: String }
        let data = try encode(Body(session_token: sessionToken))
        try await sendNoContent(try request("/auth/link-legacy", method: "POST", bodyData: data))
    }

    func me() async throws -> AppAccount {
        var req = try request("/auth/me")
        req.timeoutInterval = SupabaseAuth.timeout
        return try await send(req)
    }

    func updateMe(scrobbleToLastfm: Bool) async throws -> AppAccount {
        struct Body: Encodable {
            let scrobbleToLastfm: Bool
            enum CodingKeys: String, CodingKey { case scrobbleToLastfm = "scrobble_to_lastfm" }
        }
        let data = try encode(Body(scrobbleToLastfm: scrobbleToLastfm))
        return try await send(try request("/auth/me", method: "PUT", bodyData: data))
    }

    func logout() async throws {
        try await sendNoContent(try request("/auth/logout", method: "POST"))
    }

    // MARK: - Santé de la lecture (admin)

    func streamingStatus() async throws -> StreamingStatus {
        try await send(try request("/admin/streaming"))
    }

    func uploadYouTubeCookies(_ content: String) async throws -> AdminResult {
        struct Body: Encodable { let content: String }
        return try await send(try request("/admin/youtube-cookies", method: "POST", bodyData: try encode(Body(content: content))))
    }

    func streamingSelftest() async throws -> AdminResult {
        try await send(try request("/admin/streaming/selftest", method: "POST"))
    }

    func updateYtdlp() async throws -> AdminResult {
        try await send(try request("/admin/ytdlp/update", method: "POST"))
    }

    // MARK: - Recherche

    func search(query: String? = nil, queryId: String? = nil, offset: Int = 0) async throws -> SearchResponse {
        var items = [URLQueryItem(name: "offset", value: "\(offset)")]
        if let query { items.append(URLQueryItem(name: "q", value: query)) }
        if let queryId { items.append(URLQueryItem(name: "query_id", value: queryId)) }
        return try await send(try request("/search", query: items))
    }

    func searchArtists(query: String, limit: Int = 8) async throws -> [Artist] {
        try await send(try request("/search/artists", query: [
            URLQueryItem(name: "q", value: query),
            URLQueryItem(name: "limit", value: "\(limit)"),
        ]))
    }

    func searchAlbums(query: String, limit: Int = 8) async throws -> [Album] {
        try await send(try request("/search/albums", query: [
            URLQueryItem(name: "q", value: query),
            URLQueryItem(name: "limit", value: "\(limit)"),
        ]))
    }

    /// Quelques artistes puis titres pour la saisie en cours (au mieux : vide si la source est lente).
    func searchSuggest(query: String, limit: Int = 8) async throws -> [SearchSuggestion] {
        try await send(try request("/search/suggest", query: [
            URLQueryItem(name: "q", value: query),
            URLQueryItem(name: "limit", value: "\(limit)"),
        ]))
    }

    func resolve(text: String) async throws -> ResolvedLink {
        struct Body: Encodable { let text: String }
        let data = try encode(Body(text: text))
        return try await send(try request("/resolve", method: "POST", bodyData: data))
    }

    // MARK: - Fiches

    func track(source: String, id: String) async throws -> Track {
        try await send(try request("/tracks/\(source)/\(id)"))
    }

    func album(source: String, id: String) async throws -> Album {
        try await send(try request("/albums/\(source)/\(id)"))
    }

    /// Autres éditions d'un album (deluxe, remasterisé…).
    func albumVersions(source: String, id: String) async throws -> [Album] {
        try await send(try request("/albums/\(source)/\(id)/versions"))
    }

    /// Artistes crédités, puis (`details`) label, genres, compositeurs…
    func credits(for track: Track, details: Bool = true) async throws -> TrackCredits {
        let query = details ? [] : [URLQueryItem(name: "details", value: "false")]
        return try await send(try request("/tracks/\(track.source)/\(track.sourceId)/credits", query: query))
    }

    func playlist(source: String, id: String) async throws -> Album {
        try await send(try request("/playlists/\(source)/\(id)"))
    }

    func artist(source: String, id: String) async throws -> Artist {
        try await send(try request("/artists/\(source)/\(id)"))
    }

    func artistTopTracks(source: String, id: String) async throws -> [Track] {
        try await send(try request("/artists/\(source)/\(id)/top-tracks"))
    }

    func artistAlbums(source: String, id: String) async throws -> ArtistAlbums {
        try await send(try request("/artists/\(source)/\(id)/albums"))
    }

    /// Vide (pas une erreur) pour les sources sans donnée d'artistes
    /// similaires — tout sauf Deezer.
    func relatedArtists(source: String, id: String) async throws -> [Artist] {
        try await send(try request("/artists/\(source)/\(id)/related"))
    }

    /// Nouveau tirage à chaque appel (le « mix » Deezer de l'artiste, ou ses
    /// titres populaires mélangés pour les autres sources).
    /// La suite à partir de `seed` (tempos qui
    /// s'enchaînent, artistes alternés), sans les titres de `exclude`.
    func djRadio(seed: Track, exclude: [String]) async throws -> [Track] {
        try await send(try request("/djradio/\(seed.source)/\(seed.sourceId)", query: [
            URLQueryItem(name: "title", value: seed.title),
            URLQueryItem(name: "artist", value: seed.artist),
            URLQueryItem(name: "exclude", value: exclude.joined(separator: ",")),
        ]))
    }

    func artistRadio(source: String, id: String) async throws -> [Track] {
        try await send(try request("/artists/\(source)/\(id)/radio"))
    }

    // MARK: - Paroles

    /// `nil` quand le serveur ne connaît pas de paroles pour ce morceau
    /// (404) : un cas normal, pas une erreur à afficher comme telle.
    /// `refresh` : ignorer le cache du serveur (« Chercher d'autres paroles »).
    func lyrics(for track: Track, refresh: Bool = false, duration override: Int? = nil) async throws -> Lyrics? {
        var items = [
            URLQueryItem(name: "title", value: track.title),
            URLQueryItem(name: "artist", value: track.artist),
        ]
        if refresh { items.append(URLQueryItem(name: "refresh", value: "true")) }
        if let album = track.album { items.append(URLQueryItem(name: "album", value: album)) }
        if let duration = override ?? track.durationSeconds, duration > 0 {
            items.append(URLQueryItem(name: "duration", value: "\(duration)"))
        }
        do {
            return try await send(try request("/lyrics", query: items))
        } catch APIError.server(let status, _) where status == 404 {
            return nil
        }
    }

    // MARK: - Stats d'écoute

    func submitPlays(_ plays: [PlayPayload]) async throws {
        struct Body: Encodable { let plays: [PlayPayload] }
        let data = try encode(Body(plays: plays))
        try await sendNoContent(try request("/plays", method: "POST", bodyData: data))
    }

    /// « En train d'écouter » sur Last.fm, dès qu'un titre démarre.
    /// « En train d'écouter » (Last.fm et amis) ; `position` quand on
    /// reprend un titre en cours.
    func nowPlaying(_ track: Track, position: Double = 0) async throws {
        struct Body: Encodable {
            let title: String
            let artist: String
            let album: String?
            let durationSeconds: Int?
            let source: String
            let sourceId: String
            let coverURL: String?
            let artistSourceId: String?
            let albumSourceId: String?
            let positionSeconds: Double
            enum CodingKeys: String, CodingKey {
                case title, artist, album, source
                case durationSeconds = "duration_seconds"
                case sourceId = "source_id"
                case coverURL = "cover_url"
                case artistSourceId = "artist_source_id"
                case albumSourceId = "album_source_id"
                case positionSeconds = "position_seconds"
            }
        }
        let data = try encode(Body(
            title: track.title, artist: track.artist, album: track.album, durationSeconds: track.durationSeconds,
            source: track.source, sourceId: track.sourceId, coverURL: track.coverURL,
            artistSourceId: track.artistSourceId, albumSourceId: track.albumSourceId, positionSeconds: position
        ))
        try await sendNoContent(try request("/plays/now", method: "POST", bodyData: data))
    }

    /// Pause : plus « en train d'écouter » pour les amis.
    func stopNowPlaying() async throws {
        try await sendNoContent(try request("/plays/now", method: "DELETE"))
    }

    func recentPlays(limit: Int = 50) async throws -> [RecentPlay] {
        try await send(try request("/plays/recent", query: [URLQueryItem(name: "limit", value: "\(limit)")]))
    }

    func stats(period: String, offset: Int) async throws -> StatsReport {
        try await send(try request("/stats", query: [
            URLQueryItem(name: "period", value: period),
            URLQueryItem(name: "offset", value: "\(offset)"),
            URLQueryItem(name: "tz", value: TimeZone.current.identifier),
        ]))
    }

    func recap(period: String, offset: Int) async throws -> Recap {
        try await send(try request("/stats/recap", query: [
            URLQueryItem(name: "period", value: period),
            URLQueryItem(name: "offset", value: "\(offset)"),
            URLQueryItem(name: "tz", value: TimeZone.current.identifier),
        ]))
    }

    func announcements() async throws -> [Announcement] {
        try await send(try request("/announcements"))
    }

    func sonadumpInfo() async throws -> SonadumpInfo {
        try await send(try request("/stats/sonadump", query: [URLQueryItem(name: "tz", value: TimeZone.current.identifier)]))
    }

    /// Extrait officiel de 30 s d'un titre (bande-son du Sonadump), s'il en existe un.
    func preview(title: String, artist: String, source: String, sourceId: String) async throws -> String? {
        struct Answer: Decodable { let url: String? }
        let answer: Answer = try await send(try request("/stats/preview", query: [
            URLQueryItem(name: "title", value: title),
            URLQueryItem(name: "artist", value: artist),
            URLQueryItem(name: "source", value: source),
            URLQueryItem(name: "source_id", value: sourceId),
        ]))
        return answer.url
    }

    /// « Lui dire coucou » : demande d'ami anonyme. Renvoie le nouvel état.
    func sosieHello() async throws -> String {
        struct Answer: Decodable { let state: String }
        let answer: Answer = try await send(try request("/stats/sosie/hello", method: "POST"))
        return answer.state
    }

    func lastfmImportStatus() async throws -> LastfmImportStatus {
        try await send(try request("/stats/import/lastfm"))
    }

    func startLastfmImport() async throws -> LastfmImportStatus {
        try await send(try request("/stats/import/lastfm", method: "POST"))
    }

    // MARK: - Radios

    func radioGroups() async throws -> [RadioGroup] {
        try await send(try request("/browse/radios"))
    }

    func radioTracks(id: String) async throws -> [Track] {
        try await send(try request("/radios/\(id)/tracks"))
    }

    // MARK: - Bibliothèque

    func library(kind: String, offset: Int = 0, limit: Int = 50) async throws -> LibraryPage {
        try await send(try request("/library/\(kind)", query: [
            URLQueryItem(name: "offset", value: "\(offset)"),
            URLQueryItem(name: "limit", value: "\(limit)"),
        ]))
    }

    func addToLibrary(kind: String, source: String, sourceId: String) async throws {
        struct Body: Encodable { let source: String; let sourceId: String
            enum CodingKeys: String, CodingKey { case source; case sourceId = "source_id" }
        }
        let data = try encode(Body(source: source, sourceId: sourceId))
        try await sendNoContent(try request("/library/\(kind)", method: "POST", bodyData: data))
    }

    func removeFromLibrary(kind: String, source: String, sourceId: String) async throws {
        try await sendNoContent(try request("/library/\(kind)/\(source)/\(sourceId)", method: "DELETE"))
    }

    // MARK: - Playlists de l'app

    func playlists() async throws -> [UserPlaylist] {
        try await send(try request("/me/playlists"))
    }

    func userPlaylist(id: Int) async throws -> UserPlaylist {
        try await send(try request("/me/playlists/\(id)"))
    }

    func createPlaylist(name: String, tracks: [Track] = []) async throws -> UserPlaylist {
        struct Body: Encodable { let name: String; let tracks: [Track] }
        let data = try encode(Body(name: name, tracks: tracks))
        return try await send(try request("/me/playlists", method: "POST", bodyData: data))
    }

    func renamePlaylist(id: Int, name: String) async throws -> UserPlaylist {
        struct Body: Encodable { let name: String }
        let data = try encode(Body(name: name))
        return try await send(try request("/me/playlists/\(id)", method: "PATCH", bodyData: data))
    }

    func setPlaylistVisibility(id: Int, visibility: String) async throws -> UserPlaylist {
        struct Body: Encodable { let visibility: String }
        let data = try encode(Body(visibility: visibility))
        return try await send(try request("/me/playlists/\(id)", method: "PATCH", bodyData: data))
    }

    func deletePlaylist(id: Int) async throws {
        try await sendNoContent(try request("/me/playlists/\(id)", method: "DELETE"))
    }

    func addToPlaylist(id: Int, tracks: [Track]) async throws -> UserPlaylist {
        struct Body: Encodable { let tracks: [Track] }
        let data = try encode(Body(tracks: tracks))
        return try await send(try request("/me/playlists/\(id)/tracks", method: "POST", bodyData: data))
    }

    func removeFromPlaylist(id: Int, entryId: Int) async throws -> UserPlaylist {
        try await send(try request("/me/playlists/\(id)/tracks/\(entryId)", method: "DELETE"))
    }

    func reorderPlaylist(id: Int, entryIds: [Int]) async throws -> UserPlaylist {
        struct Body: Encodable { let entryIds: [Int]
            enum CodingKeys: String, CodingKey { case entryIds = "entry_ids" }
        }
        let data = try encode(Body(entryIds: entryIds))
        return try await send(try request("/me/playlists/\(id)/order", method: "PUT", bodyData: data))
    }

    /// Resynchronise : relit la playlist d'origine et ajoute les titres
    /// apparus depuis (en tâche de fond ; les corrections sont gardées).
    func reimportPlaylist(id: Int) async throws -> UserPlaylist {
        try await send(try request("/me/playlists/\(id)/sync", method: "POST"))
    }

    // MARK: - Liens de partage

    /// Lien vers une page publique (pochette, extraits de 30 s) ; sans
    /// `expiresInHours`, il ne périme pas (il reste révocable).
    func createShare(kind: String, source: String, id: String, expiresInHours: Int?) async throws -> SonaShare {
        struct Body: Encodable {
            let kind: String
            let source: String
            let id: String
            let expiresInHours: Int?
            enum CodingKeys: String, CodingKey {
                case kind, source, id
                case expiresInHours = "expires_in_hours"
            }
        }
        let data = try encode(Body(kind: kind, source: source, id: id, expiresInHours: expiresInHours))
        return try await send(try request("/me/shares", method: "POST", bodyData: data))
    }

    func shares() async throws -> [SonaShare] {
        try await send(try request("/me/shares"))
    }

    func revokeShare(token: String) async throws {
        try await sendNoContent(try request("/me/shares/\(token)", method: "DELETE"))
    }

    func openShare(token: String) async throws -> SharedContent {
        try await send(try request("/shares/\(token)"))
    }

    /// Rapport d'import titre par titre (`status` : found, uncertain, missing).
    func importReport(playlistId: Int, status: String? = nil) async throws -> ImportReport {
        let query = status.map { [URLQueryItem(name: "status", value: $0)] } ?? []
        return try await send(try request("/me/playlists/\(playlistId)/import", query: query))
    }

    /// Corrige un titre importé : « accept », « remove », « replace » (`track`)
    /// ou « link » (`url` YouTube / SoundCloud).
    func fixImportItem(playlistId: Int, itemId: Int, action: String, track: Track? = nil, url: String? = nil) async throws -> ImportItem {
        struct Body: Encodable { let action: String; let track: Track?; let url: String? }
        let data = try encode(Body(action: action, track: track, url: url))
        return try await send(try request("/me/playlists/\(playlistId)/import/\(itemId)", method: "POST", bodyData: data))
    }

    /// Lance l'import (en tâche de fond côté serveur) : la playlist revient
    /// tout de suite, `importStatus == "importing"`, à suivre jusqu'à la fin.
    /// `url` : un lien, ou le contenu d'un fichier Exportify (`name` : celui du fichier).
    func importPlaylist(url: String, name: String? = nil) async throws -> UserPlaylist {
        struct Body: Encodable { let url: String; let name: String? }
        let data = try encode(Body(url: url, name: name))
        return try await send(try request("/me/playlists/import", method: "POST", bodyData: data))
    }

    // MARK: - Accueil & amis

    func mixes(refresh: Bool = false) async throws -> [Mix] {
        try await send(try request("/home/mixes", query: refresh ? [URLQueryItem(name: "refresh", value: "true")] : []))
    }

    /// « Reconnaître un titre » : l'extrait enregistré (WAV) est identifié par le serveur.
    func recognize(audio: Data) async throws -> RecognizeResult {
        var req = try request("/recognize", method: "POST", bodyData: audio)
        req.setValue("audio/wav", forHTTPHeaderField: "Content-Type")
        req.timeoutInterval = 60
        return try await send(req)
    }

    /// « Si tu aimes ce titre » : radio d'artistes proches jamais écoutés.
    func discoverRadio(source: String, artistId: String, artist: String) async throws -> [Track] {
        try await send(try request("/discover/radio/\(source)/\(artistId)", query: [URLQueryItem(name: "artist", value: artist)]))
    }

    // MARK: - Page publique « J'écoute »

    func publicLink() async throws -> PublicLink {
        try await send(try request("/me/public-link"))
    }

    /// Crée le lien (ou en change : l'ancien ne marche plus).
    func createPublicLink() async throws -> PublicLink {
        try await send(try request("/me/public-link", method: "POST"))
    }

    func deletePublicLink() async throws {
        try await sendNoContent(try request("/me/public-link", method: "DELETE"))
    }

    /// Adresse de la page publique d'un lien.
    func publicPageURL(_ token: String) -> URL? {
        APIConfig.shared.baseURL?.appendingPathComponent("p/\(token)")
    }

    func friends() async throws -> [Friend] {
        try await send(try request("/friends"))
    }

    func friend(id: Int) async throws -> Friend {
        try await send(try request("/friends/\(id)"))
    }

    func updateMe(shareListening: Bool) async throws -> AppAccount {
        struct Body: Encodable { let shareListening: Bool
            enum CodingKeys: String, CodingKey { case shareListening = "share_listening" }
        }
        let data = try encode(Body(shareListening: shareListening))
        return try await send(try request("/auth/me", method: "PUT", bodyData: data))
    }

    // MARK: - Stats en direct & serveur

    func liveStats() async throws -> LiveStats {
        try await send(try request("/stats/live", query: [URLQueryItem(name: "tz", value: TimeZone.current.identifier)]))
    }

    /// Version (commit) du serveur : pour savoir s'il est à jour.
    func health() async throws -> ServerHealth {
        try await send(try request("/health", authenticated: false))
    }

    /// Playlist lue dans la bibliothèque Musique de l'iPhone (liste complète).
    /// `updating` : met à jour cette playlist Sona au lieu d'en créer une.
    func importDevicePlaylist(name: String, tracks: [DeviceTrack], updating: Int? = nil, applePlaylistId: String? = nil) async throws -> UserPlaylist {
        struct Body: Encodable { let name: String; let tracks: [DeviceTrack]; let playlist_id: Int?; let apple_playlist_id: String? }
        let data = try encode(Body(name: name, tracks: tracks, playlist_id: updating, apple_playlist_id: applePlaylistId))
        return try await send(try request("/me/playlists/import-tracks", method: "POST", bodyData: data))
    }

    // MARK: - Écoute ensemble

    func createParty() async throws -> PartyState {
        try await send(try request("/party", method: "POST"))
    }

    func activeParties() async throws -> [PartySummary] {
        try await send(try request("/party/active"))
    }

    func partyInvites() async throws -> [PartyInvite] {
        try await send(try request("/party/invites"))
    }

    func inviteFriend(code: String, accountId: Int) async throws {
        try await sendNoContent(try request("/party/\(code)/invite-friend", method: "POST", bodyData: try encode(["account_id": accountId])))
    }

    func declineInvite(code: String) async throws {
        try await sendNoContent(try request("/party/\(code)/decline", method: "POST"))
    }

    func partyState(code: String) async throws -> PartyState {
        try await send(try request("/party/\(code)"))
    }

    func joinParty(code: String) async throws -> PartyState {
        try await send(try request("/party/\(code)/join", method: "POST"))
    }

    func leaveParty(code: String) async throws {
        try await sendNoContent(try request("/party/\(code)/leave", method: "POST"))
    }

    func setPartyState(code: String, track: Track?, position: Double, paused: Bool, upcoming: [Track], seq: Int, device: String) async throws -> PartyState {
        struct Body: Encodable { let track: Track?; let position: Double; let paused: Bool; let upcoming: [Track]; let seq: Int; let device: String; let take: Bool }
        // L'iPhone qui pilote est celui que la personne a en main : il reprend la main s'il le faut.
        let data = try encode(Body(track: track, position: position, paused: paused, upcoming: upcoming, seq: seq, device: device, take: true))
        return try await send(try request("/party/\(code)/state", method: "POST", bodyData: data))
    }

    func proposeToParty(code: String, track: Track) async throws -> PartyState {
        struct Body: Encodable { let track: Track }
        let data = try encode(Body(track: track))
        return try await send(try request("/party/\(code)/queue", method: "POST", bodyData: data))
    }

    func consumePartyQueue(code: String, ids: [Int]) async throws -> PartyState {
        struct Body: Encodable { let ids: [Int] }
        let data = try encode(Body(ids: ids))
        return try await send(try request("/party/\(code)/queue/consume", method: "POST", bodyData: data))
    }

    func reactInParty(code: String, emoji: String) async throws -> PartyState {
        struct Body: Encodable { let emoji: String }
        let data = try encode(Body(emoji: emoji))
        return try await send(try request("/party/\(code)/react", method: "POST", bodyData: data))
    }

    func skipInParty(code: String) async throws -> PartyState {
        try await send(try request("/party/\(code)/skip", method: "POST"))
    }

    func chatInParty(code: String, text: String) async throws -> PartyState {
        try await send(try request("/party/\(code)/chat", method: "POST", bodyData: try encode(["text": text])))
    }

    // MARK: - Stations publiques

    func stations() async throws -> [StationSummary] {
        try await send(try request("/stations"))
    }

    func stationState(code: String) async throws -> StationState {
        try await send(try request("/stations/\(code)"))
    }

    /// `action` : vote, skip, react ou chat.
    func stationAction(code: String, _ action: String, body: [String: String] = [:]) async throws -> StationState {
        try await send(try request("/stations/\(code)/\(action)", method: "POST", bodyData: try encode(body)))
    }

    func soirees() async throws -> [Soiree] {
        try await send(try request("/soirees"))
    }

    /// Note de 1 à 5 ; 0 la retire.
    func stationRate(code: String, key: String, score: Int) async throws -> StationState {
        struct Body: Encodable { let key: String; let score: Int }
        return try await send(try request("/stations/\(code)/rate", method: "POST", bodyData: try encode(Body(key: key, score: score))))
    }

    func stationCatalog(code: String) async throws -> [StationChoice] {
        try await send(try request("/stations/\(code)/catalog"))
    }

    func leaveStation(code: String) async throws {
        try await sendNoContent(try request("/stations/\(code)/leave", method: "POST"))
    }

    /// Analyse audio pour l'AutoMix ; nil tant qu'elle n'est pas prête.
    func analysis(source: String, id: String) async -> TrackAnalysis? {
        try? await send(try request("/analysis/\(source)/\(id)"))
    }

    // MARK: - Extras

    func releases() async throws -> [Release] {
        try await send(try request("/releases"))
    }

    /// Sorties annoncées chez tes artistes, la plus proche d'abord.
    func upcomingReleases() async throws -> [Album] {
        try await send(try request("/releases/upcoming"))
    }

    /// Instrumentale YouTube du titre (à la même durée), ou nil.
    func instrumental(for track: Track) async -> (source: String, id: String)? {
        struct Found: Decodable { let source: String; let sourceId: String
            enum CodingKeys: String, CodingKey { case source; case sourceId = "source_id" } }
        var query = [
            URLQueryItem(name: "title", value: track.title),
            URLQueryItem(name: "artist", value: track.artist),
        ]
        if let duration = track.durationSeconds { query.append(URLQueryItem(name: "duration", value: "\(duration)")) }
        guard let found: Found = try? await send(try request("/instrumental/\(track.source)/\(track.sourceId)", query: query))
        else { return nil }
        return (found.source, found.sourceId)
    }

    // MARK: - Karaoké (voix / instru séparées par IA)

    /// Titre écouté maintenant en mode chant : le serveur le met en tête de
    /// sa file de séparation et répond tout de suite avec l'état.
    func karaokeRequest(_ track: Track) async throws -> KaraokeStatus {
        try await send(try request("/karaoke/\(track.source)/\(track.sourceId)", method: "POST"))
    }

    func karaokeStatus(_ track: Track) async throws -> KaraokeStatus {
        try await send(try request("/karaoke/\(track.source)/\(track.sourceId)"))
    }

    /// Titres suivants de la file : séparés d'avance, après le titre en cours.
    func karaokePrepare(_ tracks: [Track]) async {
        struct Ref: Encodable { let source: String; let source_id: String }
        struct Body: Encodable { let tracks: [Ref] }
        // Liste vide : le serveur retire simplement les titres « à venir »
        // demandés avant (mode chant coupé).
        guard let data = try? encode(Body(tracks: tracks.prefix(5).map { Ref(source: $0.source, source_id: $0.sourceId) })),
              let req = try? request("/karaoke/prepare", method: "POST", bodyData: data) else { return }
        _ = try? await perform(req)
    }

    /// File des séparations du serveur (menu karaoké).
    func karaokeQueue() async throws -> KaraokeQueue {
        try await send(try request("/karaoke/queue"))
    }

    /// Vide sa file de séparations (toute la file pour un administrateur).
    func clearKaraokeQueue() async throws -> KaraokeQueue {
        try await send(try request("/karaoke/queue", method: "DELETE"))
    }

    /// Une des deux pistes séparées (`vocals` ou `instrumental`), en m4a.
    func karaokeStemRequest(_ track: Track, stem: String, quality: String) throws -> URLRequest {
        var req = try request(
            "/stream/\(track.source)/\(track.sourceId)/karaoke/\(stem)",
            query: [URLQueryItem(name: "quality", value: quality)]
        )
        req.timeoutInterval = 60
        return req
    }

    func moments(for track: Track) async throws -> [TrackMoment] {
        try await send(try request("/moments/\(track.source)/\(track.sourceId)"))
    }

    func addMoment(for track: Track, position: Double, emoji: String, text: String?) async throws {
        struct Body: Encodable { let position: Double; let emoji: String; let text: String? }
        try await sendNoContent(try request(
            "/moments/\(track.source)/\(track.sourceId)", method: "POST",
            bodyData: try encode(Body(position: position, emoji: emoji, text: text))
        ))
    }

    func deleteMoment(_ id: Int) async throws {
        try await sendNoContent(try request("/moments/\(id)", method: "DELETE"))
    }

    func listeningPlaces() async throws -> [ListeningPlace] {
        try await send(try request("/map"))
    }

    // MARK: - Sona Connect

    func connectSync(
        deviceId: String, name: String, state: ConnectPlayback?, claim: Bool, wait: Double = 0
    ) async throws -> ConnectSyncResponse {
        struct Body: Encodable {
            let device_id: String
            let name: String
            let kind = "iphone"
            let state: ConnectPlayback?
            let claim: Bool
            let wait: Double
        }
        let data = try encode(Body(device_id: deviceId, name: name, state: state, claim: claim, wait: wait))
        var req = try request("/connect/sync", method: "POST", bodyData: data)
        // Attente côté serveur (jusqu'à `wait` s) : délai du client au-delà.
        req.timeoutInterval = wait + 20
        return try await send(req)
    }

    func connectCommand(
        from deviceId: String, to target: String, action: String, position: Double? = nil, volume: Double? = nil,
        index: Int? = nil, queue: [Track]? = nil, name: String? = nil, on: Bool? = nil
    ) async throws {
        struct Body: Encodable {
            let device_id: String
            let target: String
            let action: String
            let position: Double?
            let volume: Double?
            let index: Int?
            let queue: [Track]?
            let name: String?
            let on: Bool?
        }
        let data = try encode(Body(
            device_id: deviceId, target: target, action: action, position: position, volume: volume, index: index,
            queue: queue, name: name, on: on
        ))
        try await sendNoContent(try request("/connect/command", method: "POST", bodyData: data))
    }

    /// « Appareils » : les appareils enregistrés du compte.
    func connectSaved() async throws -> [SavedDevice] {
        try await send(try request("/connect/saved"))
    }

    func connectSave(deviceId: String) async throws -> SavedDevice {
        struct Body: Encodable { let device_id: String }
        let data = try encode(Body(device_id: deviceId))
        return try await send(try request("/connect/saved", method: "POST", bodyData: data))
    }

    func connectRename(deviceId: String, name: String) async throws -> SavedDevice {
        struct Body: Encodable { let name: String }
        let data = try encode(Body(name: name))
        return try await send(try request("/connect/saved/\(deviceId)", method: "PATCH", bodyData: data))
    }

    /// « À suivre » sur un autre appareil.
    func connectQueue(deviceId: String) async throws -> ConnectQueue {
        try await send(try request("/connect/devices/\(deviceId)/queue"))
    }

    func connectForget(deviceId: String) async throws {
        // Identifiants de Sona Connect : lettres, chiffres et tirets.
        try await sendNoContent(try request("/connect/saved/\(deviceId)", method: "DELETE"))
    }

    func smartPlaylists() async throws -> [SmartPlaylist] {
        try await send(try request("/smart", query: [URLQueryItem(name: "tz", value: TimeZone.current.identifier)]))
    }

    func smartPlaylist(_ id: String) async throws -> [Track] {
        try await send(try request("/smart/\(id)", query: [URLQueryItem(name: "tz", value: TimeZone.current.identifier)]))
    }

    func blend(with friendId: Int) async throws -> Blend {
        try await send(try request("/friends/\(friendId)/blend"))
    }

    func voteInParty(code: String, itemId: Int) async throws -> PartyState {
        try await send(try request("/party/\(code)/queue/\(itemId)/vote", method: "POST"))
    }

    // MARK: - TV / PS5

    func tvScreens() async throws -> [TVScreen] {
        try await send(try request("/tv"))
    }

    func pairTV(code: String) async throws -> TVScreen {
        struct Body: Encodable { let code: String }
        return try await send(try request("/tv/pair", method: "POST", bodyData: try encode(Body(code: code))))
    }

    func unpairTV(_ screenId: String) async throws {
        try await sendNoContent(try request("/tv/\(screenId)", method: "DELETE"))
    }

    func playOnTV(_ screenId: String, tracks: [Track]) async throws {
        struct Body: Encodable { let tracks: [Track] }
        try await sendNoContent(try request("/tv/\(screenId)/play", method: "POST", bodyData: try encode(Body(tracks: tracks))))
    }

    func controlTV(_ screenId: String, action: String, seconds: Double? = nil, volume: Int? = nil) async throws {
        struct Body: Encodable { let action: String; let seconds: Double?; let volume: Int? }
        try await sendNoContent(try request(
            "/tv/\(screenId)/control", method: "POST",
            bodyData: try encode(Body(action: action, seconds: seconds, volume: volume))
        ))
    }

    func tvState(_ screenId: String) async throws -> TVState {
        try await send(try request("/tv/\(screenId)/state"))
    }

    // MARK: - Titres aimés Last.fm

    func lovedImportStatus() async throws -> LovedImportStatus {
        try await send(try request("/library/lastfm-loved/import"))
    }

    func startLovedImport() async throws -> LovedImportStatus {
        try await send(try request("/library/lastfm-loved/import", method: "POST"))
    }

    // MARK: - Historique

    func history(offset: Int = 0, limit: Int = 50) async throws -> HistoryPage {
        try await send(try request("/history", query: [
            URLQueryItem(name: "offset", value: "\(offset)"),
            URLQueryItem(name: "limit", value: "\(limit)"),
        ]))
    }

    func clearHistory() async throws {
        try await sendNoContent(try request("/history", method: "DELETE"))
    }

    // MARK: - Réglages

    func getSettings() async throws -> UserSettingsDTO {
        try await send(try request("/settings"))
    }

    // MARK: - Préférences du compte (partagées entre appareils)

    /// Une préférence du compte et le moment (ms, donné par le serveur) de sa dernière écriture.
    struct Pref<V: Decodable>: Decodable {
        let value: V
        let updatedAt: Int64
        enum CodingKeys: String, CodingKey { case value; case updatedAt = "updated_at" }
    }
    typealias PinsPrefDTO = Pref<[Pin]>

    struct PrefsDTO: Decodable {
        struct Items: Decodable {
            let pins: Pref<[Pin]>?
            let searches: Pref<[String]>?
            let newsSeen: Pref<Int>?
            let lyricsOffsets: Pref<[String: Double]>?
            enum CodingKeys: String, CodingKey {
                case pins, searches
                case newsSeen = "news_seen"
                case lyricsOffsets = "lyr_offsets"
            }
        }
        let prefs: Items
    }

    func prefs() async throws -> PrefsDTO {
        try await send(try request("/prefs"))
    }

    /// Hors de `setPref` : Swift n'accepte pas un type déclaré dans une fonction générique.
    private struct PrefBody<V: Encodable>: Encodable { let value: V }

    func setPref<V: Codable>(_ key: String, _ value: V) async throws -> Pref<V> {
        try await send(try request("/prefs/\(key)", method: "PUT", bodyData: try encode(PrefBody(value: value))))
    }

    func setPins(_ pins: [Pin]) async throws -> PinsPrefDTO {
        try await setPref("pins", pins)
    }

    func updateSettings(quality: String? = nil, format: String? = nil, autoplay: Bool? = nil,
                        sosieEnabled: Bool? = nil, sosieShowLocation: Bool? = nil) async throws -> UserSettingsDTO {
        struct Body: Encodable {
            let quality: String?; let format: String?; let autoplay: Bool?
            let sosie_enabled: Bool?; let sosie_show_location: Bool?
        }
        let data = try encode(Body(quality: quality, format: format, autoplay: autoplay,
                                   sosie_enabled: sosieEnabled, sosie_show_location: sosieShowLocation))
        return try await send(try request("/settings", method: "PUT", bodyData: data))
    }

    // MARK: - Streaming

    /// Demande au serveur de télécharger et vérifier le morceau, sans
    /// l'envoyer. Long délai : un premier téléchargement peut prendre du
    /// temps ; un morceau déjà prêt répond immédiatement.
    func prepareStream(source: String, id: String, quality: String = PlaybackQuality.current, format: String = "auto") async throws {
        var query = [
            URLQueryItem(name: "quality", value: quality),
            URLQueryItem(name: "format", value: format),
        ]
        if let version = ExclusiveVersionChoice.shared.version(source: source, id: id) {
            query.append(URLQueryItem(name: "version", value: version))
        }
        var req = try request("/stream/\(source)/\(id)/prepare", method: "POST", query: query)
        req.timeoutInterval = 180
        try await sendNoContent(req)
    }

    /// Titres que la personne va sans doute lancer : le serveur cherche leur adresse d'avance, sans rien télécharger.
    func listenAhead(_ tracks: [Track], quality: String = PlaybackQuality.current) async throws {
        struct Item: Encodable {
            let source: String
            let sourceId: String
            enum CodingKeys: String, CodingKey { case source, sourceId = "source_id" }
        }
        struct Body: Encodable { let tracks: [Item] }
        try await sendNoContent(try request(
            "/stream/ahead", method: "POST", query: [URLQueryItem(name: "quality", value: quality)],
            bodyData: JSONEncoder().encode(Body(tracks: tracks.map { Item(source: $0.source, sourceId: $0.sourceId) }))
        ))
    }

    /// URL + en-têtes à passer à `AVURLAsset` pour lire un morceau : le
    /// serveur télécharge (si besoin), vérifie l'audio puis le sert avec
    /// support des requêtes `Range`, indispensable pour qu'`AVPlayer` puisse
    /// démarrer la lecture avant d'avoir tout reçu.
    /// « Mauvaise version ? » : le serveur écarte la source servie pour ce
    /// titre (et son cache) ; la prochaine lecture en cherche une autre.
    func reportWrongVersion(_ track: Track) async throws {
        try await sendNoContent(try request("/stream/\(track.source)/\(track.sourceId)/wrong-version", method: "POST"))
    }

    /// `live: false` : le fichier complet vérifié, jamais le relais direct de
    /// YouTube (téléchargement hors ligne).
    func streamRequest(
        source: String, id: String, quality: String = PlaybackQuality.current, format: String = "auto", live: Bool = true
    ) throws -> (url: URL, headers: [String: String]) {
        guard let base = APIConfig.shared.baseURL, APIConfig.shared.isConfigured else {
            throw APIError.notConfigured
        }
        var components = URLComponents(
            url: base.appendingPathComponent("/stream/\(source)/\(id)"), resolvingAgainstBaseURL: false
        )
        components?.queryItems = [
            URLQueryItem(name: "quality", value: quality),
            URLQueryItem(name: "format", value: format),
        ]
        if !live { components?.queryItems?.append(URLQueryItem(name: "live", value: "false")) }
        if let version = ExclusiveVersionChoice.shared.version(source: source, id: id) {
            components?.queryItems?.append(URLQueryItem(name: "version", value: version))
        }
        guard let url = components?.url else { throw APIError.invalidResponse }
        return (url, ["Authorization": "Bearer \(APIConfig.shared.bearer)"])
    }

    // MARK: - Clips

    /// Hauteur d'image demandée pour les clips : assez nette sur un iPhone, sans peser sur le réseau mobile.
    static let clipHeight = 720

    /// La page Clips : tes titres, ce qui tourne sur Sona, les nouvelles sorties.
    func clipsHome() async throws -> ClipsHome { try await send(try request("/clips/home")) }

    func albumClips(source: String, id: String) async throws -> ClipGallery {
        try await send(try request("/clips/album/\(source)/\(id)"))
    }

    func artistClips(source: String, id: String) async throws -> ClipGallery {
        try await send(try request("/clips/artist/\(source)/\(id)"))
    }

    /// Le clip d'un titre (le serveur le cherche au premier appel) : adresses de l'image et du son.
    /// `mix` : l'image va suivre la musique, le serveur prépare dès maintenant le calage du morceau dans le clip.
    func clipInfo(source: String, id: String, height: Int = APIClient.clipHeight, mix: Bool = false) async throws -> ClipInfo {
        var query = [
            URLQueryItem(name: "h", value: "\(height)"),
            URLQueryItem(name: "q", value: PlaybackQuality.current),
        ]
        if mix { query.append(URLQueryItem(name: "mix", value: "true")) }
        return try await send(try request("/tracks/\(source)/\(id)/clip", query: query))
    }

    /// URL + en-têtes à passer à `AVURLAsset` pour lire l'image ou le son d'un clip (`path` vient de `ClipInfo`).
    func clipAsset(path: String, height: Int = APIClient.clipHeight) throws -> (url: URL, headers: [String: String]) {
        guard let base = APIConfig.shared.baseURL, APIConfig.shared.isConfigured else { throw APIError.notConfigured }
        var components = URLComponents(url: base.appendingPathComponent(path), resolvingAgainstBaseURL: false)
        components?.queryItems = [
            URLQueryItem(name: "h", value: "\(height)"),
            URLQueryItem(name: "q", value: PlaybackQuality.current),
        ]
        guard let url = components?.url else { throw APIError.invalidResponse }
        return (url, ["Authorization": "Bearer \(APIConfig.shared.bearer)"])
    }
}

// MARK: - Exclus et qualité audio

/// Qualité audio choisie dans Réglages (« lossless », « best » ou « standard »),
/// gardée sur l'iPhone et synchronisée avec le compte : le serveur s'en sert
/// pour choisir le fichier (FLAC d'un exclu, musique locale en lossless…).
enum PlaybackQuality {
    static let key = "sona.quality"
    static var current: String { UserDefaults.standard.string(forKey: key) ?? "best" }

    static func set(_ quality: String) {
        UserDefaults.standard.set(quality, forKey: key)
    }

    /// Relit le réglage du compte (au lancement, à l'ouverture des Réglages).
    static func refresh() async {
        if let settings = try? await APIClient.shared.getSettings() { set(settings.quality) }
    }

    static let choices: [(id: String, label: String, detail: String)] = [
        ("lossless", "Lossless", "Le fichier sans perte quand il existe (exclus en FLAC, ta musique locale)"),
        ("best", "Meilleure disponible", "La meilleure qualité trouvée"),
        ("standard", "Standard", "Débit réduit, pour économiser les données"),
    ]

    static var label: String { choices.first { $0.id == current }?.label ?? "Meilleure disponible" }
}

/// Version d'un exclu choisie à la main (menu « Qualité » du titre), sinon le
/// serveur décide d'après `PlaybackQuality`.
final class ExclusiveVersionChoice: @unchecked Sendable {
    static let shared = ExclusiveVersionChoice()
    private let lock = NSLock()
    private var chosen: [String: String] = [:]

    func version(source: String, id: String) -> String? {
        guard source == "exclusive" else { return nil }
        lock.lock(); defer { lock.unlock() }
        return chosen[id]
    }

    func set(_ version: String?, for id: String) {
        lock.lock(); defer { lock.unlock() }
        chosen[id] = version
    }
}

/// Place d'un exclu dans une discographie (page d'artiste à identités).
struct ExclusiveReleaseInfo: Equatable {
    var persona = ""
    var album = ""
    /// `album`, `ep` ou `single`.
    var albumKind = "album"
    var trackNumber: Int?
    var releaseOrder: Int?
}

extension APIClient {
    func exclusivesStatus() async throws -> ExclusiveStatusDTO {
        try await send(try request("/exclusives/status"))
    }

    func exclusives() async throws -> [Track] {
        let list: ExclusiveListDTO = try await send(try request("/exclusives"))
        return list.tracks
    }

    /// Les exclus d'un artiste (page artiste) ; `name` rattache aussi ceux saisis sans fiche.
    func artistExclusives(source: String, id: String, name: String) async throws -> [Track] {
        let list: ExclusiveListDTO = try await send(try request(
            "/artists/\(source)/\(id)/exclusives", query: [URLQueryItem(name: "name", value: name)]
        ))
        return list.tracks
    }

    /// Les identités d'un artiste (vide : sa page est la page habituelle).
    func artistPersonas(source: String, id: String) async throws -> [String] {
        let result: ExclusivePersonasDTO = try await send(try request("/artists/\(source)/\(id)/personas"))
        return result.personas
    }

    /// Sorties (albums, EP, singles) d'un artiste à identités, bâties sur ses fichiers.
    func artistDiscography(source: String, id: String) async throws -> ExclusiveDiscography {
        try await send(try request("/artists/\(source)/\(id)/discography"))
    }

    func exclusiveVersions(id: String) async throws -> [ExclusiveVersionDTO] {
        let result: ExclusiveVersionsDTO = try await send(try request("/exclusives/\(id)/versions"))
        return result.versions
    }

    /// Envoie le fichier tel quel (le corps de la requête est l'audio), depuis le disque.
    private func upload(_ path: String, query: [URLQueryItem], file: URL, mime: String) async throws -> Track {
        var req = try request(path, method: "POST", query: query)
        req.setValue(mime, forHTTPHeaderField: "Content-Type")
        req.timeoutInterval = 900
        let (data, response) = try await session.upload(for: req, fromFile: file)
        guard let http = response as? HTTPURLResponse else { throw APIError.invalidResponse }
        guard (200..<300).contains(http.statusCode) else {
            throw APIError.failure(status: http.statusCode, data: data)
        }
        return try decoder.decode(Track.self, from: data)
    }

    private static func audioMime(for file: URL) -> String {
        UTType(filenameExtension: file.pathExtension.lowercased())?.preferredMIMEType ?? "application/octet-stream"
    }

    func addExclusive(
        file: URL, title: String, artist: String, artistSource: String?, artistSourceId: String?, year: String, kind: String,
        release: ExclusiveReleaseInfo = ExclusiveReleaseInfo()
    ) async throws -> Track {
        var query = [
            URLQueryItem(name: "title", value: title),
            URLQueryItem(name: "artist", value: artist),
            URLQueryItem(name: "year", value: year),
            URLQueryItem(name: "kind", value: kind),
            URLQueryItem(name: "filename", value: file.lastPathComponent),
        ]
        if let artistSource, let artistSourceId {
            query.append(URLQueryItem(name: "artist_source", value: artistSource))
            query.append(URLQueryItem(name: "artist_source_id", value: artistSourceId))
        }
        if !release.persona.isEmpty { query.append(URLQueryItem(name: "persona", value: release.persona)) }
        if !release.album.isEmpty { query.append(URLQueryItem(name: "album", value: release.album)) }
        if !release.persona.isEmpty && !release.album.isEmpty {
            query.append(URLQueryItem(name: "album_kind", value: release.albumKind))
        }
        if let number = release.trackNumber { query.append(URLQueryItem(name: "track_number", value: "\(number)")) }
        if let order = release.releaseOrder { query.append(URLQueryItem(name: "release_order", value: "\(order)")) }
        return try await upload("/exclusives", query: query, file: file, mime: Self.audioMime(for: file))
    }

    func addExclusiveVersion(id: String, file: URL) async throws -> Track {
        try await upload(
            "/exclusives/\(id)/versions", query: [URLQueryItem(name: "filename", value: file.lastPathComponent)],
            file: file, mime: Self.audioMime(for: file)
        )
    }

    func deleteExclusiveVersion(id: String, version: String) async throws {
        try await sendNoContent(try request("/exclusives/\(id)/versions/\(version)", method: "DELETE"))
    }

    func deleteExclusive(id: String) async throws {
        try await sendNoContent(try request("/exclusives/\(id)", method: "DELETE"))
    }

    /// `release` nil : la place de l'exclu dans une discographie ne bouge pas ; sinon elle est remplacée
    /// (champs vides = le titre sort de sa sortie).
    func updateExclusive(
        id: String, title: String, artist: String, artistSource: String?, artistSourceId: String?, year: String, kind: String?,
        release: ExclusiveReleaseInfo? = nil
    ) async throws {
        struct Body: Encodable {
            let title: String, artist: String, year: String, kind: String?
            let artistSource: String?, artistSourceId: String?
            let release: ExclusiveReleaseInfo?
            enum CodingKeys: String, CodingKey {
                case title, artist, year, kind, persona, album
                case artistSource = "artist_source"
                case artistSourceId = "artist_source_id"
                case albumKind = "album_kind"
                case trackNumber = "track_number"
                case releaseOrder = "release_order"
            }
            func encode(to encoder: Encoder) throws {
                var c = encoder.container(keyedBy: CodingKeys.self)
                try c.encode(title, forKey: .title)
                try c.encode(artist, forKey: .artist)
                try c.encode(year, forKey: .year)
                try c.encodeIfPresent(kind, forKey: .kind)
                // Absents quand l'éditeur n'a pas de fiche choisie : le lien existant reste.
                try c.encodeIfPresent(artistSource, forKey: .artistSource)
                try c.encodeIfPresent(artistSourceId, forKey: .artistSourceId)
                guard let release else { return }
                // Envoyés `null` compris : c'est ainsi qu'un titre quitte sa sortie.
                let placed = !release.persona.isEmpty && !release.album.isEmpty
                try c.encode(release.persona.isEmpty ? nil : release.persona, forKey: .persona)
                try c.encode(release.album.isEmpty ? nil : release.album, forKey: .album)
                try c.encode(placed ? release.albumKind : nil, forKey: .albumKind)
                try c.encode(release.trackNumber, forKey: .trackNumber)
                try c.encode(release.releaseOrder, forKey: .releaseOrder)
            }
        }
        let data = try encode(Body(
            title: title, artist: artist, year: year, kind: kind,
            artistSource: artistSource, artistSourceId: artistSourceId, release: release
        ))
        try await sendNoContent(try request("/exclusives/\(id)", method: "PATCH", bodyData: data))
    }

    func setExclusiveCover(id: String, image: Data, mime: String) async throws {
        var req = try request("/exclusives/\(id)/cover", method: "POST")
        req.setValue(mime, forHTTPHeaderField: "Content-Type")
        req.httpBody = image
        try await sendNoContent(req)
    }
}

// MARK: - Biographie, diagnostic, appareils

extension APIClient {
    /// Biographie (Wikipédia) ; 404 quand aucune page de musicien n'est trouvée.
    func artistBio(source: String, id: String) async throws -> ArtistBio {
        try await send(try request("/artists/\(source)/\(id)/bio"))
    }

    /// Pochette animée Apple Music d'un album ; 404 quand il n'y en a pas.
    func albumMotion(source: String, id: String) async throws -> MotionVideo {
        try await send(try request("/albums/\(source)/\(id)/motion"))
    }

    /// Boucle d'un album en MP4 (`tall` 3:4 ou `square` 1:1, convertie par le
    /// serveur), gardée dans les caches : l'écran verrouillé n'accepte qu'un fichier local.
    func albumMotionFile(source: String, id: String, kind: String) async throws -> URL {
        let folder = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("AnimatedArtwork", isDirectory: true)
        let name = "\(source)-\(id)-\(kind)".replacingOccurrences(of: "/", with: "_")
        let file = folder.appendingPathComponent("\(name).mp4")
        if FileManager.default.fileExists(atPath: file.path) { return file }
        var req = try request("/albums/\(source)/\(id)/motion/\(kind).mp4")
        req.timeoutInterval = 120
        let (data, response) = try await perform(req)
        guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode) else {
            throw APIError.invalidResponse
        }
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try data.write(to: file, options: .atomic)
        return file
    }

    /// Portrait animé Apple Music d'un artiste ; 404 quand il n'y en a pas.
    func artistMotion(source: String, id: String) async throws -> MotionVideo {
        try await send(try request("/artists/\(source)/\(id)/motion"))
    }

    func diagnose(source: String, id: String) async throws -> DiagnoseReport {
        var req = try request("/admin/diagnose/\(source)/\(id)", method: "POST")
        req.timeoutInterval = 150
        return try await send(req)
    }

    func unrejectSources(source: String, id: String) async throws {
        try await sendNoContent(try request("/admin/diagnose/\(source)/\(id)/unreject", method: "POST"))
    }

    func useSource(source: String, id: String, url: String) async throws {
        struct Body: Encodable { let url: String }
        let data = try encode(Body(url: url))
        try await sendNoContent(try request("/admin/diagnose/\(source)/\(id)/use-source", method: "POST", bodyData: data))
    }

    func deviceLinkInfo(code: String) async throws -> DeviceLinkInfo {
        try await send(try request("/auth/device/\(code)"))
    }

    func answerDeviceLink(code: String, approve: Bool) async throws {
        struct Body: Encodable {
            let userCode: String
            enum CodingKeys: String, CodingKey { case userCode = "user_code" }
        }
        let data = try encode(Body(userCode: code))
        try await sendNoContent(try request("/auth/device/\(approve ? "approve" : "deny")", method: "POST", bodyData: data))
    }
}
