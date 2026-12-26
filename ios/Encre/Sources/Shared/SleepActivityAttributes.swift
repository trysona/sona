import ActivityKit
import Foundation

/// Live Activity du minuteur de sommeil : le temps qui reste, avec de quoi rallonger ou arrêter sans ouvrir l'app.
struct SleepActivityAttributes: ActivityAttributes {
    struct ContentState: Codable, Hashable {
        /// Heure d'arrêt ; absente quand la musique s'arrête à la fin du titre ou de l'album.
        var deadline: Date?
        var setAt: Date
        /// « À la fin du titre », « À la fin de l'album ».
        var label: String
        var title: String?
        var artist: String?
    }

    var id: String
}
