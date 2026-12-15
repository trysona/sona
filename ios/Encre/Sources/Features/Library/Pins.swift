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
    /// Gardés tels quels pour les épingles que l'iPhone ne sait pas ouvrir (releases exclusives, playlists de catalogue…) :
    /// elles restent dans la liste du compte et reviennent intactes sur le web.
    var href: String?
    var round: Bool?

    var id: String { "\(kind):\(source):\(itemId)" }

    /// L'iPhone n'affiche que ces trois formes.
    var isShown: Bool { ["playlist", "album", "artist"].contains(kind) }

    enum CodingKeys: String, CodingKey { case kind, source, id, itemId, title, subtitle, cover, href, round }

    /// Lit aussi l'ancien format gardé sur l'appareil (clé `itemId`).
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        kind = try c.decode(String.self, forKey: .kind)
        source = try c.decodeIfPresent(String.self, forKey: .source) ?? ""
        itemId = try c.decodeIfPresent(String.self, forKey: .id) ?? c.decode(String.self, forKey: .itemId)
        title = try c.decodeIfPresent(String.self, forKey: .title) ?? ""
        subtitle = try c.decodeIfPresent(String.self, forKey: .subtitle)
        cover = try c.decodeIfPresent(String.self, forKey: .cover)
        href = try c.decodeIfPresent(String.self, forKey: .href)
        round = try c.decodeIfPresent(Bool.self, forKey: .round)
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(kind, forKey: .kind)
        try c.encode(source, forKey: .source)
        try c.encode(itemId, forKey: .id)
        try c.encode(title, forKey: .title)
        try c.encodeIfPresent(subtitle, forKey: .subtitle)
        try c.encodeIfPresent(cover, forKey: .cover)
        try c.encode(round ?? (kind == "artist"), forKey: .round)
        // Le web ouvre l'épingle par son adresse : on la construit pour celles qui viennent d'ici.
        let web = kind == "playlist" ? "#/playlist/\(itemId)" : "#/\(kind)/\(source)/\(itemId)"
        try c.encode(href ?? web, forKey: .href)
    }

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

/// Les épingles de la bibliothèque : gardées ici, et partagées avec le compte (même liste sur le web, le PC et l'iPhone ;
/// la dernière modification gagne).
@MainActor
final class PinStore: ObservableObject {
    static let shared = PinStore()

    /// Toute la liste du compte, y compris ce que l'iPhone n'affiche pas : on la renvoie entière à chaque modification.
    @Published private(set) var all: [Pin]
    var pins: [Pin] { all.filter(\.isShown) }
    private static let key = "library.pins"
    private static let atKey = "library.pins.at"
    private static let dirtyKey = "library.pins.dirty"

    private init() {
        if let data = UserDefaults.standard.data(forKey: Self.key),
           let saved = try? JSONDecoder().decode([Pin].self, from: data) {
            all = saved
        } else {
            all = []
        }
    }

    func contains(_ pin: Pin) -> Bool { all.contains { $0.id == pin.id } }

    func toggle(_ pin: Pin) {
        if let index = all.firstIndex(where: { $0.id == pin.id }) {
            all.remove(at: index)
        } else {
            all.append(pin)
        }
        save()
        UserDefaults.standard.set(true, forKey: Self.dirtyKey)
        Task { await push() }
    }

    private func save() {
        if let data = try? JSONEncoder().encode(all) { UserDefaults.standard.set(data, forKey: Self.key) }
    }

    private func push() async {
        guard let done = try? await APIClient.shared.setPins(all) else { return }  // hors ligne : renvoyé à la prochaine synchro
        UserDefaults.standard.set(done.updatedAt, forKey: Self.atKey)
        UserDefaults.standard.set(false, forKey: Self.dirtyKey)
    }

    /// Déconnexion : les épingles du compte quitté ne restent pas.
    func forgetAccount() {
        all = []
        let defaults = UserDefaults.standard
        for key in [Self.key, Self.atKey, Self.dirtyKey] { defaults.removeObject(forKey: key) }
    }

    /// Au lancement et au retour dans l'app (`remote` : ce que le serveur a, lu par `AccountPrefs`) : reprend la liste du compte si elle est plus récente, sinon envoie la nôtre
    /// (modifiée hors ligne, ou jamais partagée).
    func sync(remote: APIClient.PinsPrefDTO?) async {
        let defaults = UserDefaults.standard
        let dirty = defaults.bool(forKey: Self.dirtyKey)
        if let remote, remote.updatedAt > Int64(defaults.integer(forKey: Self.atKey)), !dirty {
            all = remote.value
            save()
            defaults.set(remote.updatedAt, forKey: Self.atKey)
        } else if dirty || (remote == nil && !all.isEmpty) {
            await push()
        }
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
