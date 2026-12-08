import CryptoKit
import MediaPlayer

/// Playlists de la bibliothèque Musique de l'iPhone : leur lecture, et la mise
/// à jour automatique de celles importées dans Sona (le serveur, lui, ne peut
/// pas les lire).
@MainActor
enum DeviceLibrary {
    struct Playlist: Identifiable {
        let id: UInt64
        let name: String
        let tracks: [DeviceTrack]
        let collection: MPMediaPlaylist

        /// Change dès qu'un titre est ajouté, retiré ou déplacé.
        var fingerprint: String {
            let list = tracks.map { $0.appleId ?? "\($0.title)|\($0.artist)" }.joined(separator: "\n")
            return SHA256.hash(data: Data(list.utf8)).map { String(format: "%02x", $0) }.joined()
        }
    }

    static func playlists() -> [Playlist] {
        let collections = (MPMediaQuery.playlists().collections as? [MPMediaPlaylist]) ?? []
        return collections.compactMap { collection in
            let tracks = collection.items.compactMap { item -> DeviceTrack? in
                guard let title = item.title, !title.isEmpty, let artist = item.artist, !artist.isEmpty else { return nil }
                let storeId = item.playbackStoreID
                return DeviceTrack(
                    title: title, artist: artist, album: item.albumTitle,
                    durationSeconds: item.playbackDuration > 0 ? Int(item.playbackDuration) : nil,
                    appleId: storeId.isEmpty || storeId == "0" ? nil : storeId
                )
            }
            guard !tracks.isEmpty else { return nil }
            return Playlist(id: collection.persistentID, name: collection.name ?? "Playlist", tracks: tracks, collection: collection)
        }
    }

    // Quelle playlist de l'iPhone alimente quelle playlist Sona, et ce qui a été envoyé.
    private static let linksKey = "device_playlist_links"
    private static var links: [String: Int] { UserDefaults.standard.dictionary(forKey: linksKey) as? [String: Int] ?? [:] }
    private static func printKey(_ sonaId: Int) -> String { "device_playlist_print_\(sonaId)" }

    static func remember(_ playlist: Playlist, as sonaId: Int) {
        var all = links
        all[String(playlist.id)] = sonaId
        UserDefaults.standard.set(all, forKey: linksKey)
        UserDefaults.standard.set(playlist.fingerprint, forKey: printKey(sonaId))
    }

    private static var lastRun = Date.distantPast

    /// Au retour dans l'app : les playlists importées de la bibliothèque
    /// reprennent ce qui a changé, au plus tous les quarts d'heure.
    static func syncImported() async {
        guard MPMediaLibrary.authorizationStatus() == .authorized, Date().timeIntervalSince(lastRun) > 900 else { return }
        lastRun = Date()
        guard let all = try? await APIClient.shared.playlists() else { return }
        let imported = all.filter { $0.mine && $0.origin == "apple" && $0.originURL == nil && !$0.isImporting }
        guard !imported.isEmpty else { return }
        let library = playlists()
        for target in imported {
            guard let source = source(of: target, in: library, among: imported), source.tracks.count <= 3000,
                  UserDefaults.standard.string(forKey: printKey(target.id)) != source.fingerprint else { continue }
            do {
                _ = try await APIClient.shared.importDevicePlaylist(
                    name: source.name, tracks: source.tracks, updating: target.id, applePlaylistId: source.collection.cloudGlobalID
                )
                remember(source, as: target.id)
            } catch {
                break // débit limité ou réseau : au prochain retour
            }
        }
    }

    private static func source(of target: UserPlaylist, in library: [Playlist], among imported: [UserPlaylist]) -> Playlist? {
        let known = links
        if let linked = library.first(where: { known[String($0.id)] == target.id }) { return linked }
        // Importée avant ce suivi : par son nom, s'il n'y en a qu'une et qu'elle n'alimente pas déjà une autre.
        let named = library.filter { $0.name.trimmingCharacters(in: .whitespacesAndNewlines) == target.name }
        guard named.count == 1 else { return nil }
        if let other = known[String(named[0].id)], imported.contains(where: { $0.id == other }) { return nil }
        return named[0]
    }
}
