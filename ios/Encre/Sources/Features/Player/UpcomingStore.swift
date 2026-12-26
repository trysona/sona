import AVFoundation

/// Le titre suivant, chargé en entier pendant l'écoute du précédent : il s'enchaîne sans réseau. Écran verrouillé ou app en
/// arrière-plan, iOS endort l'app dès que le son s'arrête, donc avant qu'un nouveau flux ait eu le temps d'arriver.
/// Les derniers titres restent un moment : « précédent » est immédiat aussi.
@MainActor
final class UpcomingStore {
    static let shared = UpcomingStore()

    private struct Entry {
        let key: String
        let trackId: String
        let url: URL
        let bytes: Int64
    }

    /// Du plus ancien au plus récent.
    private var entries: [Entry] = []
    private var loading: (key: String, task: Task<Void, Never>)?
    private var failures: [String: Date] = [:]
    private let directory = FileManager.default.temporaryDirectory.appendingPathComponent("a-suivre", isDirectory: true)

    private static let maxFiles = 6
    private static let maxBytes: Int64 = 400 * 1_048_576
    private static let retryAfter: TimeInterval = 45

    private init() {
        // Fichiers d'un lancement précédent : personne ne sait plus à quoi ils correspondent.
        try? FileManager.default.removeItem(at: directory)
        try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    }

    private static func key(_ track: Track) -> String {
        let version = ExclusiveVersionChoice.shared.version(source: track.source, id: track.sourceId) ?? ""
        return "\(track.id)|\(PlaybackQuality.current)|\(version)"
    }

    /// Le fichier du titre, s'il est entièrement là, dans la qualité voulue.
    func file(for track: Track) -> URL? {
        let key = Self.key(track)
        guard let entry = entries.first(where: { $0.key == key }), FileManager.default.fileExists(atPath: entry.url.path) else { return nil }
        return entry.url
    }

    /// Charge le titre ; un autre en cours de chargement lui laisse la place.
    func load(_ track: Track) {
        let key = Self.key(track)
        guard loading?.key != key, file(for: track) == nil, !DownloadManager.shared.isDownloaded(track) else { return }
        if let failed = failures[key], Date().timeIntervalSince(failed) < Self.retryAfter { return }
        loading?.task.cancel()
        let task = Task { [weak self] in
            let url = await Self.fetch(track, into: self?.directory)
            guard let self else { return }
            if self.loading?.key == key { self.loading = nil }
            guard let url else {
                if !Task.isCancelled { self.failures[key] = Date() }
                return
            }
            guard !Task.isCancelled else {
                try? FileManager.default.removeItem(at: url)
                return
            }
            self.failures[key] = nil
            let bytes = (try? FileManager.default.attributesOfItem(atPath: url.path)[.size] as? Int64) ?? 0
            self.entries.removeAll { $0.key == key }
            self.entries.append(Entry(key: key, trackId: track.id, url: url, bytes: bytes))
            self.prune()
        }
        loading = (key, task)
    }

    /// Mauvaise version, fichier illisible ou compte quitté.
    func forget(_ track: Track? = nil) {
        loading?.task.cancel()
        loading = nil
        let gone = entries.filter { track == nil || $0.trackId == track?.id }
        entries.removeAll { entry in gone.contains { $0.url == entry.url } }
        // Un fichier en cours de lecture reste lisible une fois effacé : iOS le garde ouvert.
        for entry in gone { try? FileManager.default.removeItem(at: entry.url) }
    }

    private func prune() {
        while entries.count > Self.maxFiles || (entries.count > 2 && entries.reduce(0, { $0 + $1.bytes }) > Self.maxBytes) {
            try? FileManager.default.removeItem(at: entries.removeFirst().url)
        }
    }

    /// `live: false` : le fichier vérifié et complet, que le serveur prépare pendant ce temps.
    private static func fetch(_ track: Track, into directory: URL?) async -> URL? {
        guard let directory else { return nil }
        do {
            // Le jeton du compte est court : sans app à l'écran, personne d'autre ne le renouvelle.
            let fresh = try await SupabaseAuth.shared.freshAccessToken()
            let (url, headers) = try APIClient.shared.streamRequest(source: track.source, id: track.sourceId, live: false)
            var request = URLRequest(url: url, timeoutInterval: 240)
            for (name, value) in headers { request.setValue(value, forHTTPHeaderField: name) }
            if let fresh { request.setValue("Bearer \(fresh)", forHTTPHeaderField: "Authorization") }
            // Mode données réduites : le flux habituel suffira.
            request.allowsConstrainedNetworkAccess = false
            let (temporary, response) = try await URLSession.shared.download(for: request)
            guard let http = response as? HTTPURLResponse, http.statusCode == 200 else {
                try? FileManager.default.removeItem(at: temporary)
                return nil
            }
            let ext = switch http.mimeType ?? "" {
            case "audio/mpeg", "audio/mp3": "mp3"
            case "audio/flac", "audio/x-flac": "flac"
            case "audio/wav", "audio/x-wav": "wav"
            default: "m4a"
            }
            let destination = directory.appendingPathComponent("\(UUID().uuidString).\(ext)")
            try FileManager.default.moveItem(at: temporary, to: destination)
            return destination
        } catch {
            return nil
        }
    }
}
