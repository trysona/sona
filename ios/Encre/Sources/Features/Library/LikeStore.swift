import SwiftUI

/// Les titres aimés, connus de toute l'app : le cœur répond au doigt (le serveur suit), et il s'affiche partout pareil,
/// dans les listes, le lecteur et le mode voiture.
@MainActor
final class LikeStore: ObservableObject {
    static let shared = LikeStore()
    private init() {}

    @Published private(set) var ids: Set<String> = []
    private var loadedAt = Date.distantPast
    private var loading: Task<Void, Never>?
    /// Cœurs touchés pendant qu'une liste arrivait : elle ne doit pas les effacer.
    private var touched: [String: Bool] = [:]

    func contains(_ track: Track) -> Bool { ids.contains(track.id) }

    /// Relit les favoris du compte, au plus toutes les cinq minutes.
    func refresh(force: Bool = false) async {
        if let loading { await loading.value; return }
        guard force || Date().timeIntervalSince(loadedAt) > 300 else { return }
        let task = Task { [weak self] in
            guard let self else { return }
            var found: Set<String> = []
            var offset = 0
            self.touched = [:]
            while offset < 10_000 {
                guard let page = try? await APIClient.shared.library(kind: "track", offset: offset, limit: 500) else { return }
                found.formUnion(page.items.map { "\($0.source):\($0.sourceId)" })
                offset += page.items.count
                if page.items.isEmpty || offset >= page.total { break }
            }
            for (id, liked) in self.touched { if liked { found.insert(id) } else { found.remove(id) } }
            self.ids = found
            self.loadedAt = Date()
        }
        loading = task
        await task.value
        loading = nil
    }

    /// Bascule tout de suite, et revient en arrière si le serveur refuse. Renvoie le nouvel état, ou l'erreur.
    @discardableResult
    func toggle(_ track: Track) async throws -> Bool {
        let liked = !contains(track)
        set(track.id, liked)
        do {
            if liked {
                try await APIClient.shared.addToLibrary(kind: "track", source: track.source, sourceId: track.sourceId)
            } else {
                try await APIClient.shared.removeFromLibrary(kind: "track", source: track.source, sourceId: track.sourceId)
            }
        } catch {
            // Un autre appui a pu passer entre-temps : on ne défait que le nôtre.
            if contains(track) == liked { set(track.id, !liked) }
            throw error
        }
        return liked
    }

    private func set(_ id: String, _ liked: Bool) {
        touched[id] = liked
        if liked { ids.insert(id) } else { ids.remove(id) }
    }

    /// Déconnexion : rien du compte quitté ne reste.
    func forget() {
        loading?.cancel()
        loading = nil
        ids = []
        touched = [:]
        loadedAt = .distantPast
    }
}
