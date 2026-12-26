import AppIntents

/// Boutons des widgets et des Live Activities : la commande est exécutée par l'app elle-même, lancée en arrière-plan si besoin
/// (`AudioPlaybackIntent`), sans l'ouvrir.
struct WidgetPlayerIntent: AudioPlaybackIntent {
    static let title: LocalizedStringResource = "Commande du lecteur Sona"
    static let isDiscoverable = false

    /// toggle, next, previous, like, sleep-more ou sleep-stop.
    @Parameter(title: "Commande")
    var command: String

    init() { command = "toggle" }
    init(_ command: String) { self.command = command }

    @MainActor
    func perform() async throws -> some IntentResult {
        await WidgetIntentBridge.command?(command)
        return .result()
    }
}

/// Une pochette touchée dans un widget : le titre ou le mix démarre.
struct WidgetPlayIntent: AudioPlaybackIntent {
    static let title: LocalizedStringResource = "Écouter depuis un widget Sona"
    static let isDiscoverable = false

    @Parameter(title: "Élément")
    var item: String

    init() { item = "" }
    init(_ item: String) { self.item = item }

    @MainActor
    func perform() async throws -> some IntentResult {
        await WidgetIntentBridge.play?(item)
        return .result()
    }
}

/// Rempli par l'app au lancement ; vide dans le widget (qui n'exécute pas les commandes lui-même).
@MainActor
enum WidgetIntentBridge {
    static var command: ((String) async -> Void)?
    static var play: ((String) async -> Void)?
}
