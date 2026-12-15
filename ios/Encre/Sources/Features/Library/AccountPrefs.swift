import Foundation

/// Ce qui est personnel suit le compte : recherches récentes, dernière annonce vue, décalage des paroles par titre
/// (les épingles ont leur `PinStore`). Même valeur sur l'iPhone, le PC et le web ; la dernière modification gagne,
/// sauf pour le numéro d'annonce, qui ne recule jamais. Une modification faite hors ligne est renvoyée plus tard.
@MainActor
enum AccountPrefs {
    /// Publiée quand une valeur du compte remplace celle de l'appareil (les écrans qui la montrent se rechargent).
    static let changed = Notification.Name("sona.accountPrefsChanged")

    private static let defaults = UserDefaults.standard
    private static var running: Task<Void, Never>?
    private static let offsetPrefix = "encre.lyricsOffset."
    private static let keys = ["pins", "searches", "news_seen", "lyr_offsets"]

    private static func atKey(_ key: String) -> String { "prefs.\(key).at" }
    private static func dirtyKey(_ key: String) -> String { "prefs.\(key).dirty" }

    /// Au lancement et au retour dans l'app. Plusieurs appels en même temps n'en font qu'un.
    static func sync() async {
        if let running { await running.value; return }
        let task = Task { await run() }
        running = task
        await task.value
        running = nil
    }

    private static func run() async {
        guard let answer = try? await APIClient.shared.prefs() else { return }  // hors ligne
        let remote = answer.prefs
        await PinStore.shared.sync(remote: remote.pins)
        await reconcile("searches", remote: remote.searches, local: searches, isEmpty: searches.isEmpty) {
            defaults.set($0, forKey: "sona.searches")
        }
        let seen = defaults.integer(forKey: "sona.newsSeen")
        let best = max(seen, remote.newsSeen?.value ?? 0)
        if best != seen { defaults.set(best, forKey: "sona.newsSeen") }
        if best != (remote.newsSeen?.value ?? 0) { await push("news_seen", best) }
        await reconcile("lyr_offsets", remote: remote.lyricsOffsets, local: lyricsOffsets, isEmpty: lyricsOffsets.isEmpty, apply: setLyricsOffsets)
        NotificationCenter.default.post(name: changed, object: nil)
    }

    private static func reconcile<V: Codable & Equatable>(
        _ key: String, remote: APIClient.Pref<V>?, local: V, isEmpty: Bool, apply: (V) -> Void
    ) async {
        let dirty = defaults.bool(forKey: dirtyKey(key))
        if let remote, remote.updatedAt > Int64(defaults.integer(forKey: atKey(key))), !dirty {
            if remote.value != local { apply(remote.value) }
            defaults.set(remote.updatedAt, forKey: atKey(key))
        } else if dirty || (remote == nil && !isEmpty) {
            await push(key, local)
        }
    }

    static func push<V: Codable>(_ key: String, _ value: V) async {
        defaults.set(true, forKey: dirtyKey(key))
        guard let done = try? await APIClient.shared.setPref(key, value) else { return }  // hors ligne : plus tard
        defaults.set(done.updatedAt, forKey: atKey(key))
        defaults.set(false, forKey: dirtyKey(key))
    }

    static func pushSearches() { Task { await push("searches", searches) } }
    static func pushNewsSeen() { Task { await push("news_seen", defaults.integer(forKey: "sona.newsSeen")) } }
    static func pushLyricsOffsets() { Task { await push("lyr_offsets", lyricsOffsets) } }

    /// Déconnexion : rien du compte quitté ne reste (sinon son horodatage empêcherait de reprendre les valeurs du suivant).
    static func forgetAccount() {
        for key in keys {
            defaults.removeObject(forKey: atKey(key))
            defaults.removeObject(forKey: dirtyKey(key))
        }
        defaults.removeObject(forKey: "sona.searches")
        setLyricsOffsets([:])
    }

    private static var searches: [String] { defaults.stringArray(forKey: "sona.searches") ?? [] }

    private static var lyricsOffsets: [String: Double] {
        var out: [String: Double] = [:]
        for (key, value) in defaults.dictionaryRepresentation() where key.hasPrefix(offsetPrefix) {
            if let offset = value as? Double, offset != 0 { out[String(key.dropFirst(offsetPrefix.count))] = offset }
        }
        return out
    }

    private static func setLyricsOffsets(_ map: [String: Double]) {
        for key in defaults.dictionaryRepresentation().keys where key.hasPrefix(offsetPrefix) { defaults.removeObject(forKey: key) }
        for (id, offset) in map where offset != 0 { defaults.set(offset, forKey: offsetPrefix + id) }
    }
}
