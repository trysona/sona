import SwiftUI

/// Un élément épinglé en haut de la bibliothèque : playlist, album ou artiste. On garde de quoi l'afficher sans
/// rien redemander au serveur.
struct Pin: Codable, Identifiable, Hashable {
    var kind: String  // playlist | album | artist
    var source: String
    var itemId: String
    var title: String
    var subtitle: String?
    var cover: String?

    var id: String { "\(kind):\(source):\(itemId)" }

    var route: Route {
        switch kind {
        case "playlist": .userPlaylist(id: Int(itemId) ?? 0)
        case "artist": .artist(source: source, id: itemId)
        default: .album(source: source, id: itemId)
        }
    }

    init(playlist: UserPlaylist) {
        kind = "playlist"
        source = "user"
        itemId = String(playlist.id)
        title = playlist.name
        subtitle = playlist.trackCountLabel
        cover = playlist.coverURL ?? playlist.covers.first
    }

    init(item: LibraryItem) {
        kind = item.kind
        source = item.source
        itemId = item.sourceId
        title = item.title
        subtitle = item.subtitle
        cover = item.coverURL
    }
}

/// Les épingles de la bibliothèque, gardées sur l'appareil.
@MainActor
final class PinStore: ObservableObject {
    static let shared = PinStore()

    @Published private(set) var pins: [Pin]
    private static let key = "library.pins"

    private init() {
        if let data = UserDefaults.standard.data(forKey: Self.key),
           let saved = try? JSONDecoder().decode([Pin].self, from: data) {
            pins = saved
        } else {
            pins = []
        }
    }

    func contains(_ pin: Pin) -> Bool { pins.contains { $0.id == pin.id } }

    func toggle(_ pin: Pin) {
        if let index = pins.firstIndex(where: { $0.id == pin.id }) {
            pins.remove(at: index)
        } else {
            pins.append(pin)
        }
        if let data = try? JSONEncoder().encode(pins) { UserDefaults.standard.set(data, forKey: Self.key) }
    }
}

/// « Épingler » / « Désépingler », pour un menu contextuel.
struct PinButton: View {
    let pin: Pin
    @ObservedObject private var store = PinStore.shared

    var body: some View {
        let pinned = store.contains(pin)
        Button { store.toggle(pin) } label: {
            Label(pinned ? "Désépingler" : "Épingler", systemImage: pinned ? "pin.slash" : "pin")
        }
    }
}
