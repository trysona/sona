import SwiftUI

/// Annonce au serveur les titres que la personne va sans doute lancer (suite de la file, haut de la page ouverte, titre
/// sous le doigt) : il cherche leur adresse d'avance, sans rien télécharger, et le son démarre aussitôt.
@MainActor
final class ListenAhead {
    static let shared = ListenAhead()
    private init() {}

    private var asked: [String: Date] = [:]
    private var waiting: [Track] = []
    private var sending: Task<Void, Never>?
    /// Une adresse trouvée reste bonne des heures ; on la redemande bien avant.
    private static let again: TimeInterval = 20 * 60

    func announce(_ tracks: [Track], after delay: Duration = .milliseconds(300)) {
        let now = Date()
        let quality = PlaybackQuality.current
        let fresh = tracks.filter { track in
            guard track.isReleased, !["local", "upload"].contains(track.source), !DownloadManager.shared.isDownloaded(track) else { return false }
            guard let last = asked["\(track.id)|\(quality)"] else { return true }
            return now.timeIntervalSince(last) > Self.again
        }
        guard !fresh.isEmpty else { return }
        if asked.count > 400 { asked.removeAll() }
        for track in fresh { asked["\(track.id)|\(quality)"] = now }
        // Le dernier annoncé est le plus pressé : il passe devant.
        waiting = Array((fresh + waiting).prefix(5))
        sending?.cancel()
        sending = Task { [weak self] in
            try? await Task.sleep(for: delay)
            guard !Task.isCancelled, let self else { return }
            let batch = self.waiting
            self.waiting = []
            try? await APIClient.shared.listenAhead(batch, quality: quality)
        }
    }
}

extension View {
    /// Page ouverte : ses deux premiers titres sont les plus probables.
    func listensAhead(_ tracks: [Track]) -> some View {
        task(id: tracks.first?.id) {
            guard !tracks.isEmpty else { return }
            // Le temps que la page se pose (et que la personne ne reparte pas aussitôt).
            try? await Task.sleep(for: .milliseconds(700))
            guard !Task.isCancelled else { return }
            ListenAhead.shared.announce(Array(tracks.prefix(2)), after: .zero)
        }
    }
}
