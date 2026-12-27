import Foundation

/// Pas de KeyPath sur un tuple labellisé pour `ForEach(id:)` : un petit type
/// nominal `Identifiable` évite le problème et se relit mieux.
///
/// Porte `source`/`artistSourceId` (tirés de `Track.artistSourceId`, déjà
/// renvoyé par l'API) plutôt qu'un simple nom : sans ces identifiants, ces
/// bulles n'avaient nulle part où naviguer et leur tap ne faisait rien.
struct ArtistSummary: Identifiable, Hashable {
    var name: String
    var coverURL: String?
    var source: String
    var artistSourceId: String
    var id: String { "\(source):\(artistSourceId)" }
}

@MainActor
final class HomeViewModel: ObservableObject {
    @Published var recentTracks: [Track] = []
    @Published var libraryTracks: [Track] = []
    /// Les albums de tes dernières écoutes, du plus récent au plus ancien.
    @Published var recentAlbums: [Album] = []
    @Published var artists: [ArtistSummary] = []
    @Published var mixes: [Mix] = []
    @Published var playlists: [UserPlaylist] = []
    @Published var isLoading = false
    @Published var errorMessage: String?

    /// Un titre écouté de cet album : le point de départ des rangées « dans le même genre ».
    func seed(for album: Album) -> Track? {
        recentTracks.first { $0.albumSourceId == album.sourceId && $0.source == album.source }
    }

    /// Dernier accueil affiché, gardé sur l'iPhone : à l'ouverture, il
    /// s'affiche tout de suite, et se met à jour dès que le serveur répond.
    private struct Snapshot: Codable {
        var recent: [Track]
        var library: [Track]
        var mixes: [Mix]
        var playlists: [UserPlaylist]
        /// Absent des accueils gardés par une version d'avant.
        var albums: [Album]?
    }

    private static var snapshotURL: URL {
        FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0].appendingPathComponent("home.json")
    }

    /// L'accueil gardé, pour les widgets : l'app lancée en arrière-plan n'affiche aucune page.
    static var saved: (recent: [Track], mixes: [Mix]) {
        guard let data = try? Data(contentsOf: snapshotURL), let kept = try? JSONDecoder().decode(Snapshot.self, from: data) else { return ([], []) }
        return (kept.recent, kept.mixes)
    }

    /// Déconnexion : l'accueil gardé n'est pas montré au compte suivant.
    static func forget() {
        try? FileManager.default.removeItem(at: snapshotURL)
        MixStore.shared.mixes = []
        StationLauncher.shared.artists = []
        WidgetFeed.shared.changed()
    }

    init() {
        guard let data = try? Data(contentsOf: Self.snapshotURL),
              let snapshot = try? JSONDecoder().decode(Snapshot.self, from: data) else { return }
        recentTracks = snapshot.recent
        libraryTracks = snapshot.library
        mixes = snapshot.mixes
        playlists = snapshot.playlists
        recentAlbums = snapshot.albums ?? recentTracks.albums()
        MixStore.shared.mixes = snapshot.mixes
        refreshArtists()
    }

    private func saveSnapshot() {
        let snapshot = Snapshot(recent: recentTracks, library: libraryTracks, mixes: mixes, playlists: playlists, albums: recentAlbums)
        if let data = try? JSONEncoder().encode(snapshot) {
            try? data.write(to: Self.snapshotURL, options: .atomic)
            WidgetFeed.shared.changed()
        }
    }

    private func refreshArtists() {
        artists = Self.artists(of: recentTracks + libraryTracks)
        StationLauncher.shared.artists = artists
    }

    static func artists(of tracks: [Track]) -> [ArtistSummary] {
        // Sans `artistSourceId`, impossible d'ouvrir une vraie fiche
        // artiste (voir `ArtistDetailView`) : ces morceaux-là n'alimentent
        // pas "Tes artistes" plutôt que d'y figurer comme une bulle qui ne
        // mène nulle part.
        var seen = Set<String>()
        return tracks.compactMap { t -> ArtistSummary? in
            guard let artistSourceId = t.artistSourceId else { return nil }
            let key = "\(t.artistRouteSource):\(artistSourceId)"
            guard seen.insert(key).inserted else { return nil }
            return ArtistSummary(name: t.artist, coverURL: t.coverURL, source: t.artistRouteSource, artistSourceId: artistSourceId)
        }
    }

    func load() async {
        isLoading = true
        errorMessage = nil
        // Mixes et playlists à part : un calcul de mix lent (le
        // premier du jour) ne retarde pas le reste de l'accueil.
        Task {
            if let fresh = try? await APIClient.shared.mixes() {
                mixes = fresh
                MixStore.shared.mixes = fresh
                saveSnapshot()
            }
        }
        Task {
            if let fresh = try? await APIClient.shared.playlists() {
                playlists = Array(fresh.filter { !$0.isImporting }.prefix(12))
                saveSnapshot()
            }
        }
        do {
            async let playsTask = Self.recentlyPlayed()
            async let libraryPage = APIClient.shared.library(kind: "track", limit: 15)
            let played = await playsTask
            // Affichées tout de suite : une bibliothèque lente ou en panne ne cache pas les écoutes.
            if !played.tracks.isEmpty {
                recentTracks = played.tracks
                recentAlbums = played.albums
                refreshArtists()
            }
            let library = try await libraryPage

            if played.tracks.isEmpty {
                // Pas encore d'écoute enregistrée : l'historique des fiches
                // consultées, en ne gardant que les titres (il contient aussi
                // des albums et artistes, qu'on ne peut pas lire).
                let history = try await APIClient.shared.history(limit: 15)
                recentTracks = try await resolve(history.items.map { ($0.source, $0.sourceId) })
                recentAlbums = recentTracks.albums()
            }
            // Fiches fournies par la bibliothèque ; les anciennes, sans
            // fiche, sont redemandées (une seule fois : le serveur la garde).
            let missing = library.items.filter { $0.track == nil }
            let fetched = try await resolve(missing.map { ($0.source, $0.sourceId) })
            let byId = Dictionary(fetched.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
            libraryTracks = library.items.compactMap { $0.track ?? byId["\($0.source):\($0.sourceId)"] }
            refreshArtists()
            saveSnapshot()
        } catch {
            // Déjà quelque chose à l'écran (accueil gardé) : pas d'erreur
            // plein écran pour un serveur un peu lent.
            if recentTracks.isEmpty && libraryTracks.isEmpty { errorMessage = error.localizedDescription }
        }
        isLoading = false
    }

    /// Derniers titres réellement écoutés (les écoutes des stats), sans
    /// doublon : ils portent déjà tout ce qu'il faut pour les relancer, pas
    /// besoin de redemander chaque fiche.
    private static func recentlyPlayed() async -> (tracks: [Track], albums: [Album]) {
        guard let plays = try? await APIClient.shared.recentPlays(limit: 80) else { return ([], []) }
        var seen = Set<String>()
        var tracks: [Track] = []
        for play in plays {
            guard let source = play.source, let sourceId = play.sourceId,
                  seen.insert("\(source):\(sourceId)").inserted else { continue }
            tracks.append(Track(
                source: source, sourceId: sourceId, title: play.title, artist: play.artist,
                album: play.album, year: nil, durationSeconds: play.durationSeconds, coverURL: play.coverURL,
                artistSourceId: play.artistSourceId, albumSourceId: play.albumSourceId
            ))
        }
        return (Array(tracks.prefix(15)), tracks.albums())
    }

    /// L'historique et la bibliothèque ne portent que des résumés (titre,
    /// sous-titre, pochette) : on redemande la fiche complète pour retrouver
    /// artiste/durée exacts et pouvoir lancer la lecture.
    private func resolve(_ refs: [(source: String, id: String)]) async throws -> [Track] {
        // `history`/`library` sont déjà triés (le plus récent d'abord) :
        // on indexe les résultats pour restituer cet ordre, un group task ne
        // garantissant pas de renvoyer les tâches dans l'ordre de lancement.
        try await withThrowingTaskGroup(of: (Int, Track?).self) { group in
            for (index, ref) in refs.enumerated() {
                group.addTask { (index, try? await APIClient.shared.track(source: ref.source, id: ref.id)) }
            }
            var slots = [Track?](repeating: nil, count: refs.count)
            for try await (index, track) in group {
                slots[index] = track
            }
            return slots.compactMap { $0 }
        }
    }
}
