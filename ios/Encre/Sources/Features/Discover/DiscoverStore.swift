import Foundation

/// Les sélections affichées dans Accueil, Nouveautés et les genres. Gardées sur l'iPhone une heure : les rangées
/// s'affichent tout de suite à l'ouverture, puis se mettent à jour.
@MainActor
final class DiscoverStore: ObservableObject {
    static let shared = DiscoverStore()

    private struct Kept: Codable {
        var date: Date
        var album: Album
    }

    @Published private var kept: [String: Kept] = [:]
    private var loading: [String: Task<Void, Never>] = [:]
    private var saving: Task<Void, Never>?
    private static let freshness: TimeInterval = 3600

    private static var fileURL: URL {
        FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0].appendingPathComponent("discover.json")
    }

    private init() {
        if let data = try? Data(contentsOf: Self.fileURL), let saved = try? JSONDecoder().decode([String: Kept].self, from: data) { kept = saved }
    }

    func selection(_ id: String) -> Album? { kept[id]?.album }

    /// Charge la sélection si elle manque ou date de plus d'une heure (une seule demande à la fois par sélection).
    func load(_ id: String, force: Bool = false) async {
        if !force, let known = kept[id], Date().timeIntervalSince(known.date) < Self.freshness { return }
        if let running = loading[id] { return await running.value }
        let task = Task {
            if let album = try? await APIClient.shared.playlist(source: "deezer", id: id), !album.tracks.isEmpty {
                kept[id] = Kept(date: Date(), album: album)
                save()
            }
        }
        loading[id] = task
        await task.value
        loading[id] = nil
    }

    private func save() {
        saving?.cancel()
        saving = Task {
            try? await Task.sleep(for: .seconds(2))
            guard !Task.isCancelled else { return }
            let snapshot = kept
            let url = Self.fileURL
            await Task.detached(priority: .utility) {
                if let data = try? JSONEncoder().encode(snapshot) { try? data.write(to: url, options: .atomic) }
            }.value
        }
    }
}

extension [Track] {
    /// Les albums de ces titres, sans doublon, dans l'ordre. `artist` : pas plus d'un album par artiste.
    func albums(limit: Int = 16, onePerArtist: Bool = false, without: Set<String> = []) -> [Album] {
        var seen = without
        var artists = Set<String>()
        var out: [Album] = []
        for track in self {
            guard track.source != "exclusive", let id = track.albumSourceId, seen.insert("\(track.source):\(id)").inserted else { continue }
            if onePerArtist, !artists.insert(track.artist.folded).inserted { continue }
            out.append(Album(source: track.source, sourceId: id, title: track.album ?? track.title, artist: track.artist,
                             artistSourceId: track.artistSourceId, year: nil, coverURL: track.coverURL, tracks: []))
            if out.count == limit { break }
        }
        return out
    }
}

/// Lance les stations : une seule à la fois, avec son rond de chargement et son message en cas d'échec.
@MainActor
final class StationLauncher: ObservableObject {
    static let shared = StationLauncher()
    @Published private(set) var loadingId: String?
    /// Tes artistes du moment (tenus par l'accueil) : la matière de « Ta station » et de « Découverte ».
    @Published var artists: [ArtistSummary]

    private init() { artists = HomeViewModel.artists(of: HomeViewModel.saved.recent) }

    enum Failure: LocalizedError {
        case noTaste
        var errorDescription: String? { "Écoute d'abord quelques titres : cette station part de tes goûts." }
    }

    func start(_ station: Station) {
        guard loadingId == nil else { return }
        loadingId = station.id
        Task {
            do {
                try await PlayerManager.shared.playStation(name: station.title) { try await StationLauncher.shared.draw(station.source) }
            } catch {
                ActionToast.shared.show(error.localizedDescription, icon: "exclamationmark.triangle")
            }
            loadingId = nil
        }
    }

    /// Un nouveau tirage, demandé aussi chaque fois que la file s'épuise.
    private func draw(_ source: StationSource) async throws -> [Track] {
        switch source {
        case .radio(let id): return try await APIClient.shared.radioTracks(id: id)
        case .artist(let source, let id): return try await APIClient.shared.artistRadio(source: source, id: id)
        case .selection(let id):
            await DiscoverStore.shared.load(id)
            if let tracks = DiscoverStore.shared.selection(id)?.tracks { return tracks.filter(\.isReleased).shuffled() }
            return try await APIClient.shared.playlist(source: "deezer", id: id).tracks.filter(\.isReleased).shuffled()
        case .mine, .discovery:
            guard let seed = artists.filter({ $0.source == "deezer" }).prefix(8).randomElement() else { throw Failure.noTaste }
            return source == .mine
                ? try await APIClient.shared.artistRadio(source: seed.source, id: seed.artistSourceId)
                : try await APIClient.shared.discoverRadio(source: seed.source, artistId: seed.artistSourceId, artist: seed.name)
        }
    }
}

extension Release {
    var asAlbum: Album {
        Album(source: source, sourceId: sourceId, title: title, artist: artist, artistSourceId: artistSourceId, year: nil,
              coverURL: coverURL, trackCount: trackCount, tracks: [])
    }
}

extension Station {
    init(artist: ArtistSummary) {
        self.init(id: "artist-\(artist.id)", title: artist.name, coverURL: artist.coverURL, source: .artist(source: artist.source, id: artist.artistSourceId))
    }
}
