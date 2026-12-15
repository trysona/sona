import Foundation

/// Un titre qui a un clip.
struct ClipItem: Codable, Identifiable, Hashable {
    var track: Track
    var videoId: String

    var id: String { "\(track.id):\(videoId)" }

    enum CodingKeys: String, CodingKey {
        case track
        case videoId = "video_id"
    }
}

struct ClipSection: Codable, Identifiable, Hashable {
    var id: String
    var title: String
    var items: [ClipItem]
}

/// La page Clips. `pending` : des recherches sont encore en cours côté serveur (on redemande un peu plus tard).
struct ClipsHome: Codable {
    var sections: [ClipSection]
    var pending: Int
}

/// Les clips d'un album ou d'un artiste.
struct ClipGallery: Codable {
    var items: [ClipItem]
    var pending: Int
}

/// Le clip d'un titre : où aller chercher son image et son son.
struct ClipInfo: Decodable {
    var available: Bool
    var title: String?
    var channel: String?
    var durationSeconds: Int?
    var videoPath: String?
    var audioPath: String?
    /// « pending » : le son de Sona est en préparation (`audioPath` deviendra le son mélangé) ; « ready » : il est prêt.
    var mix: String?
    /// Où le morceau commence dans le clip (secondes), quand le son de Sona y est calé.
    var shift: Double?
    /// Le clip est monté autrement que le morceau : ses paroles sont celles de sa version (durée du clip).
    var ownVersion: Bool?

    enum CodingKeys: String, CodingKey {
        case available, title, channel, mix, shift
        case ownVersion = "own_version"
        case durationSeconds = "duration_seconds"
        case videoPath = "video_path"
        case audioPath = "audio_path"
    }
}
