#if DEBUG
import Foundation

/// Aperçus pour les captures de la CI (`-sonaTab …`, voir ios-captures.yml), absents des compilations de distribution :
/// `-sonaTrack 1` lance le premier titre du faux serveur, `-sonaScreen player|clip|exclusives|artist|widgets` ouvre un écran.
/// `-sonaLogin welcome|email|password|code` montre la connexion à cette étape (`-sonaEmail`, `-sonaCode` la remplissent).
enum CapturePreview {
    static func value(_ name: String) -> String? {
        let args = ProcessInfo.processInfo.arguments
        guard let at = args.firstIndex(of: name), args.indices.contains(at + 1) else { return nil }
        return args[at + 1]
    }

    static var screen: String? { value("-sonaScreen") }

    /// Les titres du faux serveur, celui demandé en premier.
    static func tracks() async -> [Track] {
        guard let id = value("-sonaTrack"), let all = try? await APIClient.shared.search(query: "demo").tracks,
              let at = all.firstIndex(where: { $0.sourceId == id }) else { return [] }
        return Array(all[at...])
    }
}
#endif
