import Foundation

// Miroir de `app/api/schemas.py` côté serveur Sona. `CodingKeys` explicites
// partout plutôt qu'un `keyDecodingStrategy(.convertFromSnakeCase)` global :
// Foundation convertit "cover_url" en "coverUrl", pas "coverURL" — silencieux
// avec un champ optionnel (juste `nil`), donc facile à rater sans ça.

/// État de la séparation voix / instru d'un titre sur le serveur :
/// `absent`, `queued`, `running`, `ready` ou `failed`.
struct KaraokeStatus: Decodable {
    var status: String
    var progress: Double?
    /// Séparations à faire avant celle-ci (en file).
    var ahead: Int?
    var error: String?
    /// Prêt : `fast` (passe rapide) ou `hq` (passe fine, définitive).
    var quality: String?
    /// Prêt en passe rapide : où en est la passe fine.
    var refining: Refining?

    struct Refining: Decodable {
        var status: String
        var progress: Double?
    }
}

/// File des séparations du serveur : en attente (au total et demandées
/// par ce compte) et celle en cours.
struct KaraokeQueue: Decodable {
    var queued: Int
    var mine: Int
    var running: Running?
    /// Réponse à « Vider la file » : séparations retirées.
    var removed: Int?

    struct Running: Decodable {
        var sourceId: String
        var quality: String
        var progress: Double
        var mine: Bool

        enum CodingKeys: String, CodingKey {
            case quality, progress, mine
            case sourceId = "source_id"
        }
    }
}

struct Track: Codable, Identifiable, Hashable {
    var source: String
    var sourceId: String
    var title: String
    var artist: String
    var album: String?
    var year: String?
    var durationSeconds: Int?
    var coverURL: String?
    var artistSourceId: String?
    var albumSourceId: String?
    /// Tempo (Deezer, fiche complète) : sert à l'AutoMix.
    var bpm: Double? = nil
    /// Disque et piste (albums en plusieurs disques) et artistes crédités
    /// (featuring) — absents de bien des listes, d'où les optionnels.
    var discNumber: Int? = nil
    var trackNumber: Int? = nil
    var artists: [TrackArtist]? = nil
    /// Exclus (titres inédits ajoutés à la main) : la `source` du titre vaut
    /// « exclusive », la fiche de l'artiste vient d'ailleurs (`artistSource`),
    /// `tag` est l'étiquette (« Exclu » / « Inédit ») et `quality` le format du
    /// meilleur fichier (« FLAC 24 bits / 96 kHz »).
    var artistSource: String? = nil
    var tag: String? = nil
    var exclusive: Bool? = nil
    var quality: String? = nil
    var lossless: Bool? = nil
    var versions: Int? = nil
    /// Identité sous laquelle un exclu est sorti (artiste à identités, ex. FEMTOGO).
    var persona: String? = nil
    /// Pas encore sorti (album annoncé) : grisé et impossible à lire. `releaseDate` :
    /// le jour de sa sortie (AAAA-MM-JJ). Absents = sorti.
    var released: Bool? = nil
    var releaseDate: String? = nil

    enum CodingKeys: String, CodingKey {
        case source, title, artist, album, year, bpm, artists
        case tag, exclusive, quality, lossless, versions, persona, released
        case releaseDate = "release_date"
        case artistSource = "artist_source"
        case discNumber = "disc_number"
        case trackNumber = "track_number"
        case sourceId = "source_id"
        case durationSeconds = "duration_seconds"
        case coverURL = "cover_url"
        case artistSourceId = "artist_source_id"
        case albumSourceId = "album_source_id"
    }

    var id: String { "\(source):\(sourceId)" }

    /// Source de la fiche artiste : celle du titre, sauf pour un exclu.
    var artistRouteSource: String { artistSource ?? source }
    var isExclusive: Bool { exclusive == true || source == "exclusive" }
    /// « Titre d'album » ajouté à la main : un titre normal, sans aucune pastille.
    var isAlbumTrack: Bool { isExclusive && tag == nil && artistSource != "exclusive" }
    var isReleased: Bool { released ?? true }

    var durationLabel: String {
        guard let s = durationSeconds else { return "--:--" }
        return String(format: "%d:%02d", s / 60, s % 60)
    }
}

// MARK: - Biographie, diagnostic de lecture, connexion d'appareil

/// Boucles vidéo Apple Music (flux HLS) et logo d'artiste (PNG transparent) :
/// selon l'album ou l'artiste, l'un ou l'autre peut manquer.
struct MotionVideo: Codable {
    var square: String?
    var tall: String?
    var wide: String?
    var logo: String?
    /// Couleur de marque de l'artiste (celle de son logo), en hexadécimal.
    var accent: String?
    /// Logo trop sombre pour le fond noir : on le dessine en blanc.
    var darkLogo: Bool?

    enum CodingKeys: String, CodingKey {
        case square, tall, wide, logo, accent
        case darkLogo = "dark_logo"
    }
}

struct ArtistBio: Codable {
    var text: String
    var url: String?
    var source: String?
}

/// Compte rendu du « Diagnostic de lecture » d'un titre (admin) : ce que YouTube et SoundCloud
/// ont renvoyé et pourquoi chaque source a été retenue ou écartée.
struct DiagnoseReport: Decodable {
    struct Reference: Decodable {
        var title: String?
        var artist: String?
        var album: String?
        var durationSeconds: Int?
        enum CodingKeys: String, CodingKey {
            case title, artist, album
            case durationSeconds = "duration_seconds"
        }
    }

    struct Candidate: Decodable, Identifiable {
        var title: String?
        var artist: String?
        var platform: String?
        var durationSeconds: Int?
        var outcome: String?
        var score: Double?
        var rejected: String?
        var id: String { "\(platform ?? "")|\(title ?? "")|\(artist ?? "")|\(durationSeconds ?? 0)|\(score ?? 0)" }
        enum CodingKeys: String, CodingKey {
            case title, artist, platform, outcome, score, rejected
            case durationSeconds = "duration_seconds"
        }
    }

    var ready: Bool?
    var message: String?
    var result: String?
    var track: Reference?
    var excluded: Int?
    var tried: [Candidate]?
    var found: [Candidate]?
}

struct DeviceLinkInfo: Codable {
    var userCode: String
    var name: String
    var expiresIn: Int?
    enum CodingKeys: String, CodingKey {
        case name
        case userCode = "user_code"
        case expiresIn = "expires_in"
    }
}

// MARK: - Exclus

struct ExclusiveListDTO: Codable {
    var tracks: [Track]
}

/// Identités d'un artiste dont la page est une discographie (`/artists/{src}/{id}/personas`).
struct ExclusivePersonasDTO: Codable {
    var personas: [String]
}

/// Une sortie (album, EP ou single) d'un artiste à identités.
struct ExclusiveRelease: Codable, Identifiable, Hashable {
    var persona: String
    var album: String
    var kind: String
    var order: Int
    var year: String?
    var trackCount: Int
    var durationSeconds: Int
    var coverURL: String?
    var tracks: [Track]

    enum CodingKeys: String, CodingKey {
        case persona, album, kind, order, year, tracks
        case trackCount = "track_count"
        case durationSeconds = "duration_seconds"
        case coverURL = "cover_url"
    }

    var id: String { "\(persona)\u{1F}\(album)" }
    var kindLabel: String {
        switch kind {
        case "ep": return "EP"
        case "single": return "Single"
        default: return "Album"
        }
    }
    /// Titre de la sortie sans son « (feat. X) », lu à part.
    var title: String { FeatSplit.split(album).title }
    var feat: String? { FeatSplit.split(album).feat }
}

/// `/artists/{src}/{id}/discography` : les identités dans l'ordre de la page, puis les sorties.
struct ExclusiveDiscography: Codable {
    var personas: [String]
    var releases: [ExclusiveRelease]
}

/// « Titre (feat. X) » : le feat se lit à part, sous le titre, comme sur une pochette.
enum FeatSplit {
    /// « Titre feat. X » sans parenthèses (YouTube, SoundCloud, exclus) : tout ce qui suit est l'invité.
    private static let loose = try? NSRegularExpression(
        pattern: #"\s+(?:feat\.?|ft\.?|featuring)\s+([^()\[\]]+)$"#, options: [.caseInsensitive]
    )
    private static let regex = try? NSRegularExpression(
        pattern: #"\s*[(\[]\s*(?:feat|ft|featuring)\.?\s+([^)\]]+)[)\]]"#, options: [.caseInsensitive]
    )

    static func split(_ text: String) -> (title: String, feat: String?) {
        let range = NSRange(text.startIndex..., in: text)
        guard let match = regex?.firstMatch(in: text, range: range) ?? loose?.firstMatch(in: text, range: range),
              let whole = Range(match.range, in: text), let guest = Range(match.range(at: 1), in: text)
        else { return (text, nil) }
        var title = text
        title.removeSubrange(whole)
        return (title.trimmingCharacters(in: .whitespaces), String(text[guest]).trimmingCharacters(in: .whitespaces))
    }

    /// Clé de comparaison : sans feat, sans accents ni ponctuation.
    static func key(_ text: String) -> String {
        split(text).title.folding(options: [.diacriticInsensitive, .caseInsensitive], locale: nil)
            .filter { $0.isLetter || $0.isNumber }
    }
}

extension String {
    /// Sans accents ni casse, pour comparer et chercher.
    var folded: String { folding(options: [.diacriticInsensitive, .caseInsensitive], locale: nil) }
}

/// Suggestion pendant la frappe (`/search/suggest`) : un artiste ou un titre.
struct SearchSuggestion: Codable, Identifiable, Hashable {
    var kind: String
    var text: String
    var subtitle: String?
    var pictureURL: String?
    var source: String
    var sourceId: String
    var artistSourceId: String?

    enum CodingKeys: String, CodingKey {
        case kind, text, subtitle, source
        case pictureURL = "picture_url"
        case sourceId = "source_id"
        case artistSourceId = "artist_source_id"
    }

    var id: String { "\(kind):\(source):\(sourceId)" }
}

struct ExclusiveStatusDTO: Codable {
    var enabled: Bool
    var canAdd: Bool

    enum CodingKeys: String, CodingKey {
        case enabled
        case canAdd = "can_add"
    }
}

/// Un fichier d'un exclu (le MP3 d'origine, un FLAC ajouté…).
struct ExclusiveVersionDTO: Codable, Identifiable, Hashable {
    var id: String
    var label: String
    var lossless: Bool
    var size: Int
    var main: Bool

    var sizeLabel: String { ByteCountFormatter.string(fromByteCount: Int64(size), countStyle: .file) }
}

struct ExclusiveVersionsDTO: Codable {
    var versions: [ExclusiveVersionDTO]
}

/// Artiste crédité sur un titre (`role` : « main » ou « featured »).
struct TrackArtist: Codable, Hashable {
    var name: String
    var sourceId: String?
    var role: String?

    enum CodingKeys: String, CodingKey {
        case name, role
        case sourceId = "source_id"
    }
}

extension Track {
    /// Le titre à l'écran, sans son « (feat. X) » : les invités s'affichent avec l'artiste. `title` reste intact (recherche
    /// du son, des paroles, statistiques).
    var shownTitle: String {
        let split = FeatSplit.split(title)
        return split.title.isEmpty ? title : split.title
    }

    /// « Ziak (feat. Gazo) » : les invités, lus sur la fiche ou dans le titre, qui ne sont pas déjà dans le nom de
    /// l'artiste. `extra` : artistes lus ailleurs quand la fiche n'en porte pas.
    func artistLine(extra: [TrackArtist]? = nil) -> String {
        let others = featuredArtists(extra: extra)
        // Un titre en commun : « Gazo & Tiakola », « Werenoi, Damso & Ninho » ; les invités restent en « feat. ».
        let mains = [artist] + others.filter { $0.role == "main" }.map(\.name)
        let feats = others.filter { $0.role != "main" }.map(\.name)
        let line = mains.count > 1 ? mains.dropLast().joined(separator: ", ") + " & " + mains[mains.count - 1] : artist
        return feats.isEmpty ? line : "\(line) (feat. \(feats.joined(separator: ", ")))"
    }

    /// Les invités à montrer : ceux qui ne sont pas déjà dans le nom de l'artiste.
    func featuredArtists(extra: [TrackArtist]? = nil) -> [TrackArtist] {
        let all = (artists?.isEmpty == false ? artists : extra) ?? []
        let split = FeatSplit.split(title)
        let inTitle = split.title.isEmpty ? nil : split.feat
        guard !all.isEmpty || inTitle != nil else { return [] }
        let seen = " " + Track.words("\(artist) \(split.title)") + " "
        let named = inTitle.map { " " + Track.words($0) + " " } ?? ""
        var out = all.filter { a in
            let w = Track.words(a.name)
            return !w.isEmpty && !seen.contains(" " + w + " ")
        }
        // Le titre dit qui est l'invité, même quand la fiche le compte parmi les artistes principaux.
        for i in out.indices where named.contains(" " + Track.words(out[i].name) + " ") { out[i].role = "featured" }
        // Fiche sans ses artistes (listes, recherche) : les noms du titre suffisent.
        for name in Track.names(inTitle) {
            let w = Track.words(name)
            let known = out.contains { a in
                let other = Track.words(a.name)
                return (" " + w + " ").contains(" " + other + " ") || (" " + other + " ").contains(" " + w + " ")
            }
            if !w.isEmpty, !known, !seen.contains(" " + w + " ") { out.append(TrackArtist(name: name, sourceId: nil, role: "featured")) }
        }
        return out
    }

    /// « Niska & Gazo », « Niska, Gazo and SDM » → les noms, un par un.
    private static func names(_ feat: String?) -> [String] {
        guard let feat else { return [] }
        return feat.replacingOccurrences(of: #"\s*,\s*|\s+(?:&|and|et|x)\s+"#, with: "\u{1F}", options: [.regularExpression, .caseInsensitive])
            .components(separatedBy: "\u{1F}").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
    }

    private static func words(_ text: String) -> String {
        text.folding(options: [.diacriticInsensitive, .caseInsensitive], locale: nil)
            .components(separatedBy: CharacterSet.alphanumerics.inverted)
            .filter { !$0.isEmpty }
            .joined(separator: " ")
    }
}

extension Album {
    /// « FLEURS (feat. Tiakola) » : l'invité passe du nom de l'album à la ligne de l'artiste, comme pour un titre.
    var shownTitle: String { FeatSplit.split(title).title.isEmpty ? title : FeatSplit.split(title).title }
    var artistLine: String {
        guard shownTitle != title, let feat = FeatSplit.split(title).feat else { return artist }
        return "\(artist) (feat. \(feat))"
    }
}

/// Crédits détaillés d'un titre (`/tracks/{source}/{id}/credits`).
struct TrackCredits: Codable {
    var artists: [TrackArtist]
    var credits: [CreditGroup]
    var album: String?
    var label: String?
    var releaseDate: String?
    var genres: [String]
    var isrc: String?
    var discNumber: Int?
    var trackNumber: Int?
    var durationSeconds: Int?

    enum CodingKeys: String, CodingKey {
        case artists, credits, album, label, genres, isrc
        case releaseDate = "release_date"
        case discNumber = "disc_number"
        case trackNumber = "track_number"
        case durationSeconds = "duration_seconds"
    }
}

struct CreditGroup: Codable, Hashable {
    var role: String
    var names: [String]
}

struct Album: Codable, Identifiable, Hashable {
    var source: String
    var sourceId: String
    var title: String
    var artist: String
    var artistSourceId: String?
    var year: String?
    var coverURL: String?
    var trackCount: Int?
    var durationSeconds: Int?
    var tracks: [Track]
    /// Album annoncé : `releaseAt` est l'instant de sortie (ISO 8601, minuit à Paris),
    /// pour le compte à rebours.
    var releaseDate: String? = nil
    var upcoming: Bool? = nil
    var releaseAt: String? = nil
    /// Album en commun : ses artistes (`artist` les nomme déjà tous).
    var artists: [TrackArtist]? = nil

    enum CodingKeys: String, CodingKey {
        case source, title, artist, artists, year, tracks, upcoming
        case sourceId = "source_id"
        case artistSourceId = "artist_source_id"
        case coverURL = "cover_url"
        case trackCount = "track_count"
        case durationSeconds = "duration_seconds"
        case releaseDate = "release_date"
        case releaseAt = "release_at"
    }

    var id: String { "\(source):\(sourceId)" }

    /// Instant de sortie tant qu'il est à venir ; `nil` une fois l'album sorti.
    var releaseMoment: Date? {
        guard upcoming == true, let date = releaseAt.flatMap(ReleaseClock.parse), date > Date() else { return nil }
        return date
    }
}

struct Artist: Codable, Identifiable, Hashable {
    var source: String
    var sourceId: String
    var name: String
    var pictureURL: String?
    /// Nombre de fans Deezer — `nil` pour les autres sources.
    var fans: Int?

    enum CodingKeys: String, CodingKey {
        case source, name, fans
        case sourceId = "source_id"
        case pictureURL = "picture_url"
    }

    var id: String { "\(source):\(sourceId)" }
}

/// Radio thématique Deezer (`/browse/radios`) : une station sans fin, dont
/// `/radios/{id}/tracks` renvoie un nouveau tirage à chaque appel.
struct RadioStation: Codable, Identifiable, Hashable {
    var id: String
    var title: String
    var pictureURL: String?

    enum CodingKeys: String, CodingKey {
        case id, title
        case pictureURL = "picture_url"
    }
}

/// Paroles (`/lyrics`, source LRCLIB côté serveur). `time` en secondes
/// depuis le début quand `synced`, `nil` sinon.
struct Lyrics: Codable, Hashable {
    struct Word: Codable, Hashable {
        var time: Double
        var text: String
        /// Fin du mot quand la source la donne (sinon : le mot suivant).
        var end: Double? = nil
    }

    struct Line: Codable, Hashable {
        var time: Double?
        var text: String
        /// Mot par mot quand la source le donne (sinon estimé par l'app).
        var words: [Word]?
        var end: Double? = nil
    }

    var synced: Bool
    var instrumental: Bool
    var lines: [Line]
    /// « word » (mot par mot), « line » (ligne par ligne) ou « none ».
    var sync: String? = nil
    /// « lrclib », « netease », « musixmatch ».
    var source: String? = nil
    /// Code ISO 639-1, quand le serveur reconnaît la langue.
    var language: String? = nil
    /// Synchro devinée (sources moins précises) : le dire sous les paroles.
    var approximate: Bool? = nil

    /// Nom de la source à afficher sous les paroles.
    var sourceName: String? {
        switch source {
        case "lrclib": "LRCLIB"
        case "netease": "NetEase"
        case "musixmatch": "Musixmatch"
        default: source
        }
    }
}

struct RadioGroup: Codable, Identifiable, Hashable {
    var title: String
    var radios: [RadioStation]

    var id: String { title }
}

struct SearchResponse: Codable {
    var queryId: String
    var provider: String?
    var total: Int
    var tracks: [Track]

    enum CodingKeys: String, CodingKey {
        case provider, total, tracks
        case queryId = "query_id"
    }
}

enum ResolvedKind: String, Codable {
    case track, album, artist, playlist
}

struct ResolvedLink: Codable {
    var kind: ResolvedKind
    var track: Track?
    var album: Album?
    var artist: Artist?
}

struct ArtistAlbums: Codable {
    /// Sorties annoncées, de la plus proche à la plus lointaine.
    var upcoming: [Album]? = nil
    var albums: [Album]
    var singles: [Album]
    /// Éditions écartées des deux listes (deluxe, remasterisé…).
    var otherVersions: [Album]? = nil

    enum CodingKeys: String, CodingKey {
        case upcoming, albums, singles
        case otherVersions = "other_versions"
    }
}

struct LibraryItem: Codable, Identifiable, Hashable {
    var kind: String
    var source: String
    var sourceId: String
    var title: String
    var subtitle: String?
    var coverURL: String?
    var addedAt: String
    /// Fiche complète d'un titre, quand le serveur l'a : rien à redemander.
    var track: Track?

    enum CodingKeys: String, CodingKey {
        case kind, source, title, subtitle, track
        case sourceId = "source_id"
        case coverURL = "cover_url"
        case addedAt = "added_at"
    }

    var id: String { "\(kind):\(source):\(sourceId)" }
}

struct LibraryPage: Codable {
    var total: Int
    var items: [LibraryItem]
}

struct HistoryItem: Codable, Identifiable, Hashable {
    var source: String
    var sourceId: String
    var title: String
    var subtitle: String?
    var coverURL: String?
    var viewedAt: String

    enum CodingKeys: String, CodingKey {
        case source, title, subtitle
        case sourceId = "source_id"
        case coverURL = "cover_url"
        case viewedAt = "viewed_at"
    }

    var id: String { "\(source):\(sourceId):\(viewedAt)" }
}

struct HistoryPage: Codable {
    var total: Int
    var items: [HistoryItem]
}

struct UserSettingsDTO: Codable {
    var quality: String
    var format: String
    var autoplay: Bool
    /// Absents si le serveur n'a pas encore le sosie musical.
    var sosieEnabled: Bool?
    var sosieShowLocation: Bool?

    enum CodingKeys: String, CodingKey {
        case quality, format, autoplay
        case sosieEnabled = "sosie_enabled"
        case sosieShowLocation = "sosie_show_location"
    }
}

/// `/stats/sonadump` : le récap de l'année est-il consultable ?
struct SonadumpInfo: Codable, Hashable {
    var available: Bool
    var name: String
    var year: Int
    var offset: Int
}

/// Bloc `sonadump` du récap de l'année (serveur : `app/services/sonadump.py`, voir docs/SONADUMP.md).
struct Sonadump: Codable, Hashable {
    struct Step: Codable, Hashable {
        var minutes: Int
        var label: String
        var phrase: String
        var intensity: Double
    }

    struct DayMinutes: Codable, Hashable {
        var date: String
        var minutes: Int
    }

    struct Streak: Codable, Hashable {
        var days: Int
        var start: String?
        var end: String?
    }

    struct Session: Codable, Hashable {
        var minutes: Int
        var date: String
    }

    struct Pioneer: Codable, Hashable {
        var artist: String
        var listenersNow: Int

        enum CodingKeys: String, CodingKey {
            case artist
            case listenersNow = "listeners_now"
        }
    }

    struct MonthTrack: Codable, Hashable {
        var month: Int
        var title: String
        var artist: String
    }

    struct Sonotype: Codable, Hashable {
        var name: String
        var description: String
        var tags: [String]
    }

    struct Twin: Codable, Hashable {
        var percent: Int
        var sharedArtists: [String]
        var country: String?
        var area: String?
        var canSayHello: Bool
        var state: String
        var displayName: String?

        enum CodingKeys: String, CodingKey {
            case percent, country, area, state
            case sharedArtists = "shared_artists"
            case canSayHello = "can_say_hello"
            case displayName = "display_name"
        }
    }

    var name: String
    var year: Int
    var minutesLadder: [Step]
    var minutesPerDay: Int
    var listenersPercentile: Int?
    var dailyMinutes: [DayMinutes]
    var streak: Streak
    var hourHistogram: [Int]
    var topHour: Int?
    var longestSession: Session?
    var discoveredCount: Int
    var pioneer: Pioneer?
    var pioneerPercentile: Int?
    var monthlyTracks: [MonthTrack]
    var sonotype: Sonotype?
    var sosie: Twin?
    var sosieStatus: String
    var sosieMessage: String?

    enum CodingKeys: String, CodingKey {
        case name, year, streak, pioneer, sonotype, sosie
        case minutesLadder = "minutes_ladder"
        case minutesPerDay = "minutes_per_day"
        case listenersPercentile = "listeners_percentile"
        case dailyMinutes = "daily_minutes"
        case hourHistogram = "hour_histogram"
        case topHour = "top_hour"
        case longestSession = "longest_session"
        case discoveredCount = "discovered_count"
        case pioneerPercentile = "pioneer_percentile"
        case monthlyTracks = "monthly_tracks"
        case sosieStatus = "sosie_status"
        case sosieMessage = "sosie_message"
    }
}

// MARK: - Stats d'écoute (`/plays`, `/stats`)

/// Écoute terminée envoyée au serveur — aussi stockée telle quelle en
/// attente d'envoi quand le réseau manque (voir `Scrobbler`).
struct PlayPayload: Codable, Hashable {
    var title: String
    var artist: String
    var album: String?
    var source: String
    var sourceId: String
    var artistSourceId: String?
    var albumSourceId: String?
    var coverURL: String?
    var durationSeconds: Int?
    var listenedSeconds: Int
    var playedAt: String
    /// Lieu approximatif (carte des écoutes), arrondi à ~1 km.
    var lat: Double? = nil
    var lon: Double? = nil

    enum CodingKeys: String, CodingKey {
        case title, artist, album, source, lat, lon
        case sourceId = "source_id"
        case artistSourceId = "artist_source_id"
        case albumSourceId = "album_source_id"
        case coverURL = "cover_url"
        case durationSeconds = "duration_seconds"
        case listenedSeconds = "listened_seconds"
        case playedAt = "played_at"
    }
}

struct RecentPlay: Codable, Identifiable, Hashable {
    var playedAt: String
    var title: String
    var artist: String
    var album: String?
    var source: String?
    var sourceId: String?
    var artistSourceId: String?
    var albumSourceId: String?
    var coverURL: String?
    var durationSeconds: Int?
    var origin: String

    enum CodingKeys: String, CodingKey {
        case title, artist, album, source, origin
        case playedAt = "played_at"
        case sourceId = "source_id"
        case artistSourceId = "artist_source_id"
        case albumSourceId = "album_source_id"
        case coverURL = "cover_url"
        case durationSeconds = "duration_seconds"
    }

    var id: String { "\(playedAt)|\(title)|\(artist)" }
}

struct RankedStat: Codable, Identifiable, Hashable {
    var name: String
    var subtitle: String?
    var plays: Int
    var minutes: Int
    var coverURL: String?
    var source: String?
    var sourceId: String?
    /// Photo de l'artiste, vérifiée par son nom côté serveur.
    var pictureURL: String?

    enum CodingKeys: String, CodingKey {
        case name, subtitle, plays, minutes, source
        case coverURL = "cover_url"
        case sourceId = "source_id"
        case pictureURL = "picture_url"
    }

    var id: String { "\(name)|\(subtitle ?? "")" }
}

/// Récap en story (serveur : `app/services/recap.py`).
struct Recap: Codable, Hashable {
    struct Personality: Codable, Hashable {
        var title: String
        var emoji: String
        var description: String
        var traits: [String: Double]
    }

    struct Day: Codable, Hashable {
        var label: String
        var minutes: Int
    }

    struct Rank: Codable, Hashable {
        var rank: Int
        var total: Int
    }

    var period: String
    var offset: Int
    var label: String
    var plays: Int
    var minutes: Int
    var previousMinutes: Int
    var artists: Int
    var tracks: Int
    var topArtists: [RankedStat]
    var topTracks: [RankedStat]
    var topAlbums: [RankedStat]
    var discoveries: [RankedStat]
    var discoveredCount: Int
    var topHour: Int?
    var topWeekday: String?
    var streakDays: Int
    var biggestDay: Day?
    var firstTrack: Track?
    var favouriteTrack: Track?
    var personality: Personality?
    var friendsRank: Rank?
    /// Présent seulement pour le récap de l'année d'une édition Sonadump.
    var sonadump: Sonadump?

    enum CodingKeys: String, CodingKey {
        case period, offset, label, plays, minutes, artists, tracks, discoveries, personality, sonadump
        case previousMinutes = "previous_minutes"
        case topArtists = "top_artists"
        case topTracks = "top_tracks"
        case topAlbums = "top_albums"
        case discoveredCount = "discovered_count"
        case topHour = "top_hour"
        case topWeekday = "top_weekday"
        case streakDays = "streak_days"
        case biggestDay = "biggest_day"
        case firstTrack = "first_track"
        case favouriteTrack = "favourite_track"
        case friendsRank = "friends_rank"
    }
}

struct StatBucket: Codable, Hashable {
    var label: String
    var plays: Int
    var minutes: Int
}

struct StatsReport: Codable, Hashable {
    var period: String
    var offset: Int
    var label: String
    var plays: Int
    var minutes: Int
    var artists: Int
    var tracks: Int
    var albums: Int
    var previousPlays: Int
    var topArtists: [RankedStat]
    var topTracks: [RankedStat]
    var topAlbums: [RankedStat]
    var timeline: [StatBucket]
    var hours: [Int]
    var weekdays: [Int]
    var discoveries: [RankedStat]
    var topHour: Int?
    var topWeekday: String?
    var streakDays: Int
    var firstPlay: String?

    enum CodingKeys: String, CodingKey {
        case period, offset, label, plays, minutes, artists, tracks, albums, timeline, hours, weekdays, discoveries
        case previousPlays = "previous_plays"
        case topArtists = "top_artists"
        case topTracks = "top_tracks"
        case topAlbums = "top_albums"
        case topHour = "top_hour"
        case topWeekday = "top_weekday"
        case streakDays = "streak_days"
        case firstPlay = "first_play"
    }
}

struct LastfmImportStatus: Codable, Hashable {
    var configured: Bool
    var running: Bool
    var page: Int
    var totalPages: Int
    var imported: Int
    var error: String?
    var finishedAt: String?

    enum CodingKeys: String, CodingKey {
        case configured, running, page, imported, error
        case totalPages = "total_pages"
        case finishedAt = "finished_at"
    }
}

// MARK: - Comptes (`/auth`, `/admin`)

struct AppAccount: Codable, Identifiable, Hashable {
    var id: Int?
    var username: String
    var displayName: String?
    var avatarURL: String?
    var status: String
    var isAdmin: Bool
    var scrobbleToLastfm: Bool
    var createdAt: String?
    var shareListening: Bool?
    /// Compte Sona (et non un ancien compte Last.fm). Absent des anciens serveurs.
    var sona: Bool?
    /// Propriétaire de Sona. Absent des anciens serveurs : les administrateurs en tiennent lieu.
    var isOwner: Bool?
    var managesPlayback: Bool { isOwner ?? isAdmin }

    enum CodingKeys: String, CodingKey {
        case id, username, status, sona
        case displayName = "display_name"
        case avatarURL = "avatar_url"
        case isAdmin = "is_admin"
        case isOwner = "is_owner"
        case scrobbleToLastfm = "scrobble_to_lastfm"
        case createdAt = "created_at"
        case shareListening = "share_listening"
    }

    var name: String { displayName ?? username }
    /// Sous le nom, dans Réglages.
    var kindLabel: String { sona == true ? "Compte Sona" : "Last.fm · \(username)" }
}

struct AuthConfig: Codable {
    var lastfmEnabled: Bool
    var authURL: String?
    var apiKey: String?
    /// Compte Sona (Supabase) : adresse du projet et clé PUBLIQUE (« anon »). Absents : seule la connexion Last.fm existe.
    var supabaseURL: String?
    var supabaseAnonKey: String?
    /// Identifiant client Google (public) : présent, l'app ouvre Google elle-même et revient par trysona.fr.
    var googleClientID: String?

    enum CodingKeys: String, CodingKey {
        case lastfmEnabled = "lastfm_enabled"
        case authURL = "auth_url"
        case apiKey = "api_key"
        case supabaseURL = "supabase_url"
        case supabaseAnonKey = "supabase_anon_key"
        case googleClientID = "google_client_id"
    }
}

struct LoginResponse: Codable {
    var sessionToken: String
    var account: AppAccount

    enum CodingKeys: String, CodingKey {
        case account
        case sessionToken = "session_token"
    }
}

// MARK: - Playlists de l'app

/// Playlist de l'utilisateur (créée dans l'app ou importée). `entries`
/// n'est rempli que par la fiche détaillée.
struct UserPlaylist: Codable, Identifiable, Hashable {
    var id: Int
    var name: String
    var description: String?
    var coverURL: String?
    var covers: [String]
    var origin: String?
    var trackCount: Int
    var durationSeconds: Int
    var importStatus: String
    var importTotal: Int?
    var importDone: Int
    var importMissing: Int
    var importError: String?
    var updatedAt: String
    var entries: [PlaylistEntry]?
    /// private / friends (visible des amis) / collaborative (modifiable par eux).
    var visibility: String?
    var isOwner: Bool?
    var ownerName: String?
    var canEdit: Bool?
    /// Rapport d'import : titres retenus mais à vérifier ; ajoutés par la
    /// dernière resynchronisation ; date de celle-ci ; lien d'origine.
    var importUncertain: Int? = nil
    var importAdded: Int? = nil
    var syncedAt: String? = nil
    var originURL: String? = nil

    enum CodingKeys: String, CodingKey {
        case id, name, description, covers, origin, entries, visibility
        case importUncertain = "import_uncertain"
        case importAdded = "import_added"
        case syncedAt = "synced_at"
        case originURL = "origin_url"
        case isOwner = "is_owner"
        case ownerName = "owner_name"
        case canEdit = "can_edit"
        case coverURL = "cover_url"
        case trackCount = "track_count"
        case durationSeconds = "duration_seconds"
        case importStatus = "import_status"
        case importTotal = "import_total"
        case importDone = "import_done"
        case importMissing = "import_missing"
        case importError = "import_error"
        case updatedAt = "updated_at"
    }

    var isImporting: Bool { importStatus == "importing" }
    var mine: Bool { isOwner ?? true }
    var editable: Bool { canEdit ?? true }
    var visibilityLabel: String {
        switch visibility {
        case "friends": "Visible par tes amis"
        case "collaborative": "À plusieurs"
        default: "Privée"
        }
    }
    var importFailed: Bool { importStatus == "failed" }
    var tracks: [Track] { (entries ?? []).map(\.track) }

    /// « Spotify », « Apple Music », « Deezer »… — d'où vient la playlist.
    var originLabel: String? {
        switch origin {
        case "spotify": "Spotify"
        case "apple": "Apple Music"
        case "deezer": "Deezer"
        case "youtube": "YouTube"
        case "soundcloud": "SoundCloud"
        default: nil
        }
    }

    /// Importée depuis un lien : elle se resynchronise.
    var canSync: Bool { originURL != nil && originLabel != nil }
    var hasImportReport: Bool { origin != nil && !isImporting && !importFailed }
}

/// Un titre du rapport d'import : lu à la source, retenu (ou pas), et pourquoi.
struct ImportItem: Codable, Identifiable, Hashable {
    var id: Int
    var position: Int
    /// « found », « uncertain » ou « missing ».
    var status: String
    var reason: String?
    var original: Track
    var matched: Track?
    var entryId: Int?
    var fixed: Bool

    enum CodingKeys: String, CodingKey {
        case id, position, status, reason, original, matched, fixed
        case entryId = "entry_id"
    }
}

/// Lien de partage public d'un titre, d'un album ou d'une playlist.
struct SonaShare: Codable, Identifiable, Hashable {
    var token: String
    var url: String
    var kind: String
    var source: String
    var sourceId: String
    var title: String
    var subtitle: String?
    var coverURL: String?
    var createdAt: String
    var expiresAt: String?
    var views: Int
    var active: Bool

    enum CodingKeys: String, CodingKey {
        case token, url, kind, source, title, subtitle, views, active
        case sourceId = "id"
        case coverURL = "cover_url"
        case createdAt = "created_at"
        case expiresAt = "expires_at"
    }

    var id: String { token }
    var kindLabel: String {
        switch kind {
        case "album": "Album"
        case "playlist": "Playlist"
        default: "Titre"
        }
    }
}

/// Lien de partage reçu, ouvert dans l'app (`encre://share?token=…`).
struct SharedContent: Codable {
    var kind: String
    var source: String
    var sourceId: String
    var title: String
    var subtitle: String?
    var coverURL: String?
    var tracks: [Track]

    enum CodingKeys: String, CodingKey {
        case kind, source, title, subtitle, tracks
        case sourceId = "id"
        case coverURL = "cover_url"
    }
}

struct ImportReport: Codable {
    var playlist: UserPlaylist
    var counts: [String: Int]
    var items: [ImportItem]
}

struct PlaylistEntry: Codable, Identifiable, Hashable {
    var entryId: Int
    var track: Track

    enum CodingKeys: String, CodingKey {
        case track
        case entryId = "entry_id"
    }

    var id: Int { entryId }
}

// MARK: - Accueil

/// Mix « Faits pour toi » (Mix du jour, Découvertes, En boucle).
struct Mix: Codable, Identifiable, Hashable {
    var id: String
    var title: String
    var subtitle: String
    var covers: [String]
    var tracks: [Track]
}

// MARK: - Amis

struct FriendNowPlaying: Codable, Hashable {
    var track: Track
    var startedAt: String

    enum CodingKeys: String, CodingKey {
        case track
        case startedAt = "started_at"
    }
}

struct FriendPlay: Codable, Hashable, Identifiable {
    var playedAt: String
    var title: String
    var artist: String
    var album: String?
    var coverURL: String?
    var source: String?
    var sourceId: String?
    var artistSourceId: String?
    var albumSourceId: String?
    var durationSeconds: Int?

    enum CodingKeys: String, CodingKey {
        case title, artist, album, source
        case playedAt = "played_at"
        case coverURL = "cover_url"
        case sourceId = "source_id"
        case artistSourceId = "artist_source_id"
        case albumSourceId = "album_source_id"
        case durationSeconds = "duration_seconds"
    }

    var id: String { "\(playedAt)|\(title)" }

    /// Relisible si la source est connue (écoutes faites dans l'app).
    var track: Track? {
        guard let source, let sourceId, !source.isEmpty else { return nil }
        return Track(
            source: source, sourceId: sourceId, title: title, artist: artist, album: album, year: nil,
            durationSeconds: durationSeconds, coverURL: coverURL,
            artistSourceId: artistSourceId, albumSourceId: albumSourceId
        )
    }
}

struct FriendRanked: Codable, Hashable, Identifiable {
    var name: String
    var subtitle: String?
    var plays: Int
    var coverURL: String?
    var source: String?
    var sourceId: String?

    enum CodingKeys: String, CodingKey {
        case name, subtitle, plays, source
        case coverURL = "cover_url"
        case sourceId = "source_id"
    }

    var id: String { "\(name)|\(subtitle ?? "")" }
}

struct Friend: Codable, Hashable, Identifiable {
    var accountId: Int
    var username: String
    var displayName: String?
    var avatarURL: String?
    var nowPlaying: FriendNowPlaying?
    var lastPlay: FriendPlay?
    var compatibility: Int?
    // Profil détaillé seulement :
    var sharedArtists: [String]?
    var topArtists: [FriendRanked]?
    var topTracks: [FriendRanked]?
    var recent: [FriendPlay]?
    var playlists: [UserPlaylist]?

    enum CodingKeys: String, CodingKey {
        case username, compatibility, recent, playlists
        case accountId = "account_id"
        case displayName = "display_name"
        case avatarURL = "avatar_url"
        case nowPlaying = "now_playing"
        case lastPlay = "last_play"
        case sharedArtists = "shared_artists"
        case topArtists = "top_artists"
        case topTracks = "top_tracks"
    }

    var id: Int { accountId }
    var name: String { displayName ?? username }
}

struct LovedImportStatus: Codable, Equatable {
    var running: Bool
    var total: Int
    var done: Int
    var added: Int
    var missing: Int
    var error: String?
}

// MARK: - Stats en direct

struct LiveNowPlaying: Codable, Hashable {
    var title: String
    var artist: String
    var coverURL: String?
    var startedAt: String

    enum CodingKeys: String, CodingKey {
        case title, artist
        case coverURL = "cover_url"
        case startedAt = "started_at"
    }
}

struct LastfmSync: Codable, Hashable {
    var connected: Bool
    var enabled: Bool
    var username: String?
    var nowPlayingAt: String?
    var nowPlayingTitle: String?
    var scrobbledAt: String?
    var scrobbledCount: Int
    var lastTitle: String?
    var error: String?
    var errorAt: String?

    enum CodingKeys: String, CodingKey {
        case connected, enabled, username, error
        case nowPlayingAt = "now_playing_at"
        case nowPlayingTitle = "now_playing_title"
        case scrobbledAt = "scrobbled_at"
        case scrobbledCount = "scrobbled_count"
        case lastTitle = "last_title"
        case errorAt = "error_at"
    }
}

struct LiveStats: Codable, Hashable {
    var nowPlaying: LiveNowPlaying?
    var todayPlays: Int
    var todayMinutes: Int
    var recent: [RecentPlay]
    var lastfm: LastfmSync

    enum CodingKeys: String, CodingKey {
        case recent, lastfm
        case nowPlaying = "now_playing"
        case todayPlays = "today_plays"
        case todayMinutes = "today_minutes"
    }
}

struct ServerHealth: Codable {
    var status: String
    var version: String?
}

/// Titre lu dans la bibliothèque Musique de l'iPhone, envoyé pour import.
struct DeviceTrack: Codable {
    var title: String
    var artist: String
    var album: String?
    var durationSeconds: Int?
    var appleId: String?

    enum CodingKeys: String, CodingKey {
        case title, artist, album
        case durationSeconds = "duration_seconds"
        case appleId = "apple_id"
    }
}


// MARK: - Écoute ensemble

struct PartyMember: Codable, Hashable {
    var id: Int?
    var name: String
    var avatarURL: String?
    var isHost: Bool?
    var away: Bool?

    enum CodingKeys: String, CodingKey {
        case id, name, away
        case avatarURL = "avatar_url"
        case isHost = "is_host"
    }
}

struct PartyQueueItem: Codable, Hashable, Identifiable {
    var id: Int
    var track: Track
    var by: String
    var votes: Int?
    var voted: Bool?
}

struct PartyReaction: Codable, Hashable, Identifiable {
    var id: Int
    var emoji: String
    var by: String
    var age: Double
}

struct PartyState: Codable, Equatable {
    var code: String
    var isHost: Bool
    var hostName: String?
    var members: [PartyMember]
    var track: Track?
    var paused: Bool
    var position: Double
    var serverTime: Double
    var queue: [PartyQueueItem]
    var reactions: [PartyReaction]
    var version: Int
    var seq: Int?
    var device: String?
    var hostAway: Bool?
    var skip: LiveSkip?
    var messages: [LiveMessage]?
    var commands: [PartyCommand]?
    /// `host`, `moderator` ou `listener`.
    var role: String?

    enum CodingKeys: String, CodingKey {
        case code, members, track, paused, position, queue, reactions, version, seq, device, skip, messages, commands, role
        case hostAway = "host_away"
        case isHost = "is_host"
        case hostName = "host_name"
        case serverTime = "server_time"
    }
}

struct PartyInvite: Codable, Equatable {
    var code: String
    var from: String
    var avatarURL: String?

    enum CodingKeys: String, CodingKey {
        case code, from
        case avatarURL = "avatar_url"
    }
}

struct PartyCommand: Codable, Hashable, Identifiable {
    var id: Int
    var action: String
    var by: String
}

struct LiveSkip: Codable, Hashable {
    var votes: Int
    var needed: Int
    var voted: Bool
}

struct LiveMessage: Codable, Hashable, Identifiable {
    var id: Int
    var uid: String?
    var by: String
    var text: String
    var mine: Bool
}

// MARK: - Stations publiques

struct StationChoice: Codable, Hashable, Identifiable {
    var key: String
    var track: Track
    var votes: Int?
    var voted: Bool?
    var id: String { key }
}

/// Soirée d'écoute : un album, à l'heure dite, pour tout le monde. Avant l'heure, `tracks` est la liste annoncée.
struct Soiree: Codable, Hashable, Identifiable {
    struct Item: Codable, Hashable {
        var key: String?
        var title: String
        var playing: Bool?
        var played: Bool?
        var mine: Int?
        var average: Double?
        var count: Int?
    }

    var code: String?
    /// avant, attente, direct ou finie.
    var state: String
    var title: String
    var artist: String
    var cover: String
    var opens: Double
    var tracks: [Item]
    var listeners: Int?
    var id: String { code ?? title }
}

struct StationState: Codable, Equatable {
    var code: String
    var name: String
    var track: Track?
    var position: Double
    var listeners: Int
    var choices: [StationChoice]
    var wildcard: StationChoice?
    var next: Track?
    var skip: LiveSkip
    var reactions: [PartyReaction]
    var messages: [LiveMessage]
    var canParticipate: Bool
    var soiree: Soiree?

    enum CodingKeys: String, CodingKey {
        case code, name, track, position, listeners, choices, wildcard, next, skip, reactions, messages, soiree
        case canParticipate = "can_participate"
    }
}

struct StationSummary: Codable, Hashable, Identifiable {
    var code: String
    var name: String
    var listeners: Int
    var track: Track?
    var id: String { code }
}

struct PartySummary: Codable, Hashable, Identifiable {
    var code: String
    var hostName: String?
    var hostAvatarURL: String?
    var members: Int
    var track: Track?
    var joined: Bool

    enum CodingKeys: String, CodingKey {
        case code, members, track, joined
        case hostName = "host_name"
        case hostAvatarURL = "host_avatar_url"
    }

    var id: String { code }
}

// MARK: - Extras (sorties, moments, carte)

struct Release: Codable, Hashable, Identifiable {
    var source: String
    var sourceId: String
    var title: String
    var artist: String
    var artistSourceId: String?
    var coverURL: String?
    var releaseDate: String
    var kind: String
    var trackCount: Int?

    enum CodingKeys: String, CodingKey {
        case source, title, artist, kind
        case sourceId = "source_id"
        case artistSourceId = "artist_source_id"
        case coverURL = "cover_url"
        case releaseDate = "release_date"
        case trackCount = "track_count"
    }

    var id: String { "\(source):\(sourceId)" }
}

extension ISO8601DateFormatter {
    static let day: ISO8601DateFormatter = {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withFullDate]
        return formatter
    }()
}

struct TrackMoment: Codable, Hashable, Identifiable {
    var id: Int
    var position: Double
    var emoji: String
    var text: String?
    var name: String
    var avatarURL: String?
    var isMe: Bool

    enum CodingKeys: String, CodingKey {
        case id, position, emoji, text, name
        case avatarURL = "avatar_url"
        case isMe = "is_me"
    }
}

struct ListeningPlace: Codable, Hashable, Identifiable {
    struct TopTrack: Codable, Hashable {
        var title: String
        var artist: String?
        var plays: Int
    }

    var lat: Double
    var lon: Double
    var plays: Int
    var topArtist: String?
    var topTracks: [TopTrack]
    var coverURL: String?
    var track: Track?

    enum CodingKeys: String, CodingKey {
        case lat, lon, plays, track
        case topArtist = "top_artist"
        case topTracks = "top_tracks"
        case coverURL = "cover_url"
    }

    var id: String { "\(lat),\(lon)" }
}

// MARK: - TV / PS5

struct TVScreen: Codable, Hashable, Identifiable {
    var screenId: String
    var name: String

    enum CodingKeys: String, CodingKey {
        case name
        case screenId = "screen_id"
    }

    var id: String { screenId }
}

/// Ce que joue l'écran : position, durée, état, titre et volume, relevés
/// par le serveur auprès de l'appli YouTube de la PS5 / TV.
struct TVState: Decodable {
    struct Playing: Decodable {
        var source: String
        var sourceId: String
        enum CodingKeys: String, CodingKey {
            case source
            case sourceId = "source_id"
        }
    }

    var connected: Bool
    var state: String
    var position: Double
    var duration: Double
    var track: Playing?
    var volume: Int?
}

// MARK: - AutoMix

/// Analyse audio d'un titre (serveur) : sonie (LUFS), début réel, moment où
/// il retombe (outro) et fin réelle, en secondes.
struct TrackAnalysis: Codable, Hashable {
    var loudness: Double
    var start: Double
    var mixOut: Double
    var end: Double
    var duration: Double
    /// Tempo mesuré dans l'audio, un temps et un premier temps de mesure (secondes
    /// depuis le début du fichier) : de quoi poser deux titres sur la même grille.
    var bpm: Double? = nil
    var beatOffset: Double? = nil
    var downbeat: Double? = nil
    /// Tonalité en code Camelot (« 8A ») et en toutes lettres (« A minor »).
    var key: String? = nil
    var keyName: String? = nil
    var keyConfidence: Double? = nil
    var tempoConfidence: Double? = nil

    enum CodingKeys: String, CodingKey {
        case loudness, start, end, duration, bpm, downbeat, key
        case mixOut = "mix_out"
        case beatOffset = "beat_offset"
        case keyName = "key_name"
        case keyConfidence = "key_confidence"
        case tempoConfidence = "tempo_confidence"
    }
}

// MARK: - Blend et playlists intelligentes

struct Blend: Codable, Hashable {
    var title: String
    var friendName: String
    var friendAvatarURL: String?
    var compatibility: Int?
    var sharedTracks: Int
    var sharedArtists: [String]
    var tracks: [Track]

    enum CodingKeys: String, CodingKey {
        case title, compatibility, tracks
        case friendName = "friend_name"
        case friendAvatarURL = "friend_avatar_url"
        case sharedTracks = "shared_tracks"
        case sharedArtists = "shared_artists"
    }
}

struct SmartPlaylist: Codable, Hashable, Identifiable {
    var id: String
    var title: String
    var subtitle: String
    var icon: String
    var count: Int
    var covers: [String]
}

// MARK: - Sona Connect

struct ConnectDevice: Codable, Hashable, Identifiable {
    var id: String
    var name: String
    var kind: String
    var isMe: Bool
    var playing: Bool
    var track: Track?
    var volume: Double?
    /// Position dans son titre au relevé (chaque appareil a sa lecture).
    var position: Double?
    /// Options de lecture de l'appareil (nil : il ne les donne pas).
    var shuffle: Bool?
    var repeatMode: String?
    var liked: Bool?
    var buffering: Bool?
    /// Hauteur d'image du clip quand c'est lui qui joue sur l'appareil (sa position est alors celle du clip) ; nil sinon.
    var clip: Int?

    enum CodingKeys: String, CodingKey {
        case id, name, kind, playing, track, volume, position, shuffle, liked, buffering, clip
        case isMe = "is_me"
        case repeatMode = "repeat"
    }
}

/// File d'attente d'un autre appareil (« À suivre » de la télécommande).
struct ConnectQueue: Codable, Hashable {
    var index: Int
    var name: String?
    var queue: [Track]
}

/// Appareil enregistré dans « Appareils » (PC…) : gardé sur le compte,
/// même éteint ; un appui le pilote quand il est allumé.
struct SavedDevice: Codable, Hashable, Identifiable {
    var id: String
    var name: String
    var kind: String
    var online: Bool
    var playing: Bool
    var track: Track?
    var volume: Double?
    var position: Double?
    var seenSeconds: Double?
    /// Nom choisi dans « Appareils » (sinon celui que donne l'appareil).
    var renamed: Bool?

    enum CodingKeys: String, CodingKey {
        case id, name, kind, online, playing, track, volume, position, renamed
        case seenSeconds = "seen_seconds"
    }
}

struct ConnectSession: Codable, Hashable {
    var deviceId: String
    var deviceName: String
    var queue: [Track]
    var index: Int
    var name: String?
    var track: Track
    var position: Double
    var paused: Bool
    var ageSeconds: Double
    var buffering: Bool?

    enum CodingKeys: String, CodingKey {
        case queue, index, name, track, position, paused, buffering
        case deviceId = "device_id"
        case deviceName = "device_name"
        case ageSeconds = "age_seconds"
    }
}

struct ConnectCommand: Codable, Hashable {
    var action: String
    var from: String?
    var position: Double?
    var volume: Double?
    var queue: [Track]?
    var index: Int?
    var name: String?
}

struct ConnectSyncResponse: Codable {
    var devices: [ConnectDevice]
    var activeDeviceId: String?
    var session: ConnectSession?
    var commands: [ConnectCommand]
    /// Appareils posés sur le même réseau qui demandent l'accès au compte (casque Quest, TV…).
    var loginRequests: [DeviceLoginRequest]?

    enum CodingKeys: String, CodingKey {
        case devices, session, commands
        case activeDeviceId = "active_device_id"
        case loginRequests = "login_requests"
    }
}

/// Un appareil voisin qui veut se connecter : « Autoriser » remplace le QR code.
struct DeviceLoginRequest: Codable, Hashable, Identifiable {
    var userCode: String
    var name: String
    var expiresIn: Int?

    var id: String { userCode }

    enum CodingKeys: String, CodingKey {
        case name
        case userCode = "user_code"
        case expiresIn = "expires_in"
    }
}

/// Symbole d'un appareil Sona Connect : iPhone, casque (Meta Quest), télévision (Android TV) ou ordinateur.
func connectDeviceSymbol(_ kind: String) -> String {
    switch kind {
    case "iphone": return "iphone"
    case "quest": return "visionpro"
    case "tv": return "tv"
    default: return "laptopcomputer"
    }
}

struct ConnectPlayback: Codable {
    var queue: [Track]
    var index: Int
    var position: Double
    var paused: Bool
    var volume: Double?
    var name: String?
    var shuffle: Bool?
    var repeatMode: String?
    var buffering: Bool?

    enum CodingKeys: String, CodingKey {
        case queue, index, position, paused, volume, name, shuffle, buffering
        case repeatMode = "repeat"
    }
}

// MARK: - Santé de la lecture

struct StreamingStatus: Codable {
    struct Health: Codable {
        var state: String
        var cause: String?
        var causeLabel: String?
        var advice: String?
        var recentOk: Int
        var recentFailures: Int
        var lastSuccessSeconds: Double?

        enum CodingKeys: String, CodingKey {
            case state, cause, advice
            case causeLabel = "cause_label"
            case recentOk = "recent_ok"
            case recentFailures = "recent_failures"
            case lastSuccessSeconds = "last_success_seconds"
        }
    }

    struct Ytdlp: Codable {
        struct Update: Codable {
            var checkedAt: Double
            var result: String
            var message: String

            enum CodingKeys: String, CodingKey {
                case result, message
                case checkedAt = "checked_at"
            }
        }

        var version: String?
        var lastUpdate: Update?

        enum CodingKeys: String, CodingKey {
            case version
            case lastUpdate = "last_update"
        }
    }

    struct Cookies: Codable {
        var present: Bool
        var updatedAt: Double?
        var loggedIn: Bool?

        enum CodingKeys: String, CodingKey {
            case present
            case updatedAt = "updated_at"
            case loggedIn = "logged_in"
        }
    }

    var health: Health
    var ytdlp: Ytdlp
    var cookies: Cookies
}

/// Réponse des actions d'admin (cookies, essai, mise à jour).
struct AdminResult: Codable {
    var message: String?
    var ok: Bool?
    var loggedIn: Bool?

    enum CodingKeys: String, CodingKey {
        case message, ok
        case loggedIn = "logged_in"
    }
}

/// Lien de la page publique « J'écoute » (`/me/public-link`).
struct PublicLink: Decodable {
    let token: String?
}

/// Résultat de « Reconnaître un titre » (`/recognize`).
struct RecognizeResult: Decodable {
    struct Found: Decodable {
        var title: String
        var artist: String
        var album: String?
        var coverURL: String?
        enum CodingKeys: String, CodingKey { case title, artist, album; case coverURL = "cover_url" }
    }
    var found: Found?
    var track: Track?
}
