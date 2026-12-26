import Foundation
import Network

/// Ce que montrent les widgets : le titre en cours, la suite, les dernières écoutes, les mixes du jour et les épinglés.
struct WidgetSnapshot: Codable, Equatable {
    /// Un titre, un mix ou un épinglé, à lancer d'un doigt.
    struct Item: Codable, Hashable, Identifiable {
        /// « recent:deezer:123 », « next:… », « mix:… » ou « pin:… » (voir `WidgetPlayIntent`).
        var id: String
        var title: String
        var subtitle: String
        /// Petite pochette, en JPEG.
        var cover: Data?
        /// Un artiste : photo ronde.
        var round: Bool?
        /// Sa page dans l'app ; vide, la pochette ne fait que lancer l'écoute.
        var link: String?
    }

    var title: String?
    var artist: String?
    var cover: Data?
    /// Couleur moyenne de la pochette (rouge, vert, bleu), pour le fond.
    var tint: [Double]?
    var playing = false
    var liked = false
    var position: Double = 0
    /// Début théorique du titre : la barre avance toute seule.
    var startedAt: Date?
    var duration: Double?
    var next: [Item] = []
    var recent: [Item] = []
    var mixes: [Item] = []
    var pins: [Item] = []

    /// Le même, une fois le titre fini sans nouvelle de l'app.
    var stopped: WidgetSnapshot {
        var copy = self
        copy.playing = false
        copy.startedAt = nil
        copy.position = 0
        return copy
    }

    /// Mêmes contenus ; le début du titre à deux secondes près.
    func looksLike(_ other: WidgetSnapshot) -> Bool {
        guard abs((startedAt ?? .distantPast).timeIntervalSince(other.startedAt ?? .distantPast)) < 2 else { return false }
        var mine = self
        mine.startedAt = other.startedAt
        if playing, other.playing { mine.position = other.position }
        return mine == other
    }
}

/// Le chemin de l'app vers ses widgets. Un « App Group » demanderait un compte développeur ; à la place, l'app écoute sur
/// l'iPhone lui-même (127.0.0.1, rien ne sort de l'appareil) et le widget lui demande quoi afficher. Rien de secret n'y
/// passe : des titres et des pochettes, jamais le compte.
enum WidgetWire {
    static let port: NWEndpoint.Port = 47_613
    static let host: NWEndpoint.Host = "127.0.0.1"

    private static var cacheURL: URL {
        FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0].appendingPathComponent("widgets.json")
    }

    /// Côté widget : ce que dit l'app ; à défaut (app fermée), ce qu'elle a dit la dernière fois.
    static func load() async -> WidgetSnapshot {
        if let data = await fetch(), let fresh = try? JSONDecoder().decode(WidgetSnapshot.self, from: data) {
            try? data.write(to: cacheURL, options: .atomic)
            return fresh
        }
        guard let last = cached else { return WidgetSnapshot() }
        return last.playing ? last.stopped : last
    }

    static var cached: WidgetSnapshot? {
        (try? Data(contentsOf: cacheURL)).flatMap { try? JSONDecoder().decode(WidgetSnapshot.self, from: $0) }
    }

    private static func fetch() async -> Data? {
        await withCheckedContinuation { continuation in
            Reader(continuation).start()
        }
    }

    /// Lit tout ce que l'app envoie jusqu'à ce qu'elle raccroche. Tout se passe sur sa file : une seule réponse.
    private final class Reader {
        private let queue = DispatchQueue(label: "sona.widgets.lecture")
        private let connection = NWConnection(host: WidgetWire.host, port: WidgetWire.port, using: .tcp)
        private var continuation: CheckedContinuation<Data?, Never>?
        private var data = Data()

        init(_ continuation: CheckedContinuation<Data?, Never>) { self.continuation = continuation }

        func start() {
            connection.stateUpdateHandler = { state in
                switch state {
                case .ready: self.read()
                case .failed, .waiting: self.finish(nil)
                default: break
                }
            }
            connection.start(queue: queue)
            // App endormie : personne ne répond, on n'attend pas.
            queue.asyncAfter(deadline: .now() + 3) { self.finish(nil) }
        }

        private func read() {
            connection.receive(minimumIncompleteLength: 1, maximumLength: 256 * 1024) { chunk, _, done, error in
                if let chunk { self.data.append(chunk) }
                if done { self.finish(self.data) } else if error != nil { self.finish(nil) } else { self.read() }
            }
        }

        private func finish(_ result: Data?) {
            guard let waiting = continuation else { return }
            continuation = nil
            connection.stateUpdateHandler = nil
            connection.cancel()
            waiting.resume(returning: result)
        }
    }
}
