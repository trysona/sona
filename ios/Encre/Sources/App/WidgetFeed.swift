import Combine
import Network
import UIKit
import WidgetKit

/// Tient les widgets à jour : à chaque titre, pause, favori ou nouveau mix, l'app prépare ce qu'ils montrent et leur dit de le
/// relire (voir `WidgetWire`). Exécute aussi leurs boutons, app lancée en arrière-plan comprise.
@MainActor
final class WidgetFeed: ObservableObject {
    static let shared = WidgetFeed()

    /// Le dernier état préparé : la page « Widgets » des réglages l'affiche.
    @Published private(set) var snapshot = WidgetSnapshot()

    private let server = WidgetServer()
    private var cancellables = Set<AnyCancellable>()
    private var waiting = false
    private let covers = NSCache<NSString, NSData>()

    private init() { covers.countLimit = 60 }

    /// À appeler une fois au lancement.
    func bind(_ player: PlayerManager) {
        guard cancellables.isEmpty else { return }
        WidgetIntentBridge.command = { [weak self] command in await self?.run(command) }
        WidgetIntentBridge.play = { [weak self] item in await self?.play(item) }
        server.start()
        // Les `@Published` préviennent avant d'avoir changé ; `changed()` attend de toute façon que la valeur soit en place.
        let changes: [AnyPublisher<Void, Never>] = [
            player.$current.map { $0?.id }.removeDuplicates().map { _ in }.eraseToAnyPublisher(),
            player.$isPlaying.removeDuplicates().map { _ in }.eraseToAnyPublisher(),
            player.$shuffleEnabled.removeDuplicates().map { _ in }.eraseToAnyPublisher(),
            LikeStore.shared.$ids.map { _ in }.eraseToAnyPublisher(),
            PinStore.shared.$all.removeDuplicates().map { _ in }.eraseToAnyPublisher(),
        ]
        Publishers.MergeMany(changes)
            .sink { [weak self] in Task { @MainActor in self?.changed() } }
            .store(in: &cancellables)
        // Un saut dans le titre : la barre des widgets avance seule, il faut la recaler.
        player.clock.$time
            .sink { [weak self] time in
                Task { @MainActor in
                    guard let self, self.snapshot.playing, player.isPlaying, let start = self.snapshot.startedAt else { return }
                    if abs(Date().timeIntervalSince(start) - time.position) > 4 { self.changed() }
                }
            }
            .store(in: &cancellables)
        // iOS ferme les ports d'une app endormie : on rouvre au retour.
        NotificationCenter.default.publisher(for: UIApplication.didBecomeActiveNotification)
            .sink { [weak self] _ in Task { @MainActor in self?.server.start(); self?.changed() } }
            .store(in: &cancellables)
    }

    /// Quelque chose a bougé : les changements d'un même geste partent ensemble.
    func changed() {
        guard !waiting else { return }
        waiting = true
        Task {
            try? await Task.sleep(for: .milliseconds(500))
            waiting = false
            await publish()
        }
    }

    private func publish() async {
        guard let fresh = await build(), !fresh.looksLike(snapshot) else { return }
        let old = snapshot
        snapshot = fresh
        server.send((try? JSONEncoder().encode(fresh)) ?? Data())
        WidgetCenter.shared.reloadTimelines(ofKind: "sona.nowplaying")
        if old.recent != fresh.recent { WidgetCenter.shared.reloadTimelines(ofKind: "sona.recent") }
        if old.mixes != fresh.mixes { WidgetCenter.shared.reloadTimelines(ofKind: "sona.mixes") }
        if old.pins != fresh.pins { WidgetCenter.shared.reloadTimelines(ofKind: "sona.pins") }
    }

    // MARK: Contenu

    private var recent: [Track] {
        let player = PlayerManager.shared
        // Écoutés ici d'abord, puis sur les autres appareils du compte.
        var seen = Set([player.current?.id].compactMap { $0 })
        return (player.history.reversed() + HomeViewModel.saved.recent).filter { seen.insert($0.id).inserted }
    }

    private func build() async -> WidgetSnapshot? {
        let player = PlayerManager.shared
        let recent = Array(self.recent.prefix(9)), mixes = Array(HomeViewModel.saved.mixes.prefix(4))
        let next = player.onStation ? [] : Array(player.upNext.prefix(3))
        async let recentItems = items(recent.map { ("recent:\($0.id)", $0.shownTitle, $0.artistLine(), $0.coverURL) })
        async let nextItems = items(next.map { ("next:\($0.id)", $0.shownTitle, $0.artistLine(), $0.coverURL) })
        async let mixItems = items(mixes.map { ("mix:\($0.id)", $0.title, $0.subtitle, $0.covers.first) })
        async let pinItems = pinned()
        let shown = player.current
        let cover = await self.cover(shown?.coverURL, side: 360)
        var result = WidgetSnapshot(cover: cover, tint: cover.flatMap(Self.tint), next: await nextItems, recent: await recentItems, mixes: await mixItems, pins: await pinItems)
        // Les pochettes ont pu prendre du temps : l'état du lecteur se lit en dernier. Titre changé entre-temps : un autre
        // passage est déjà prévu.
        guard player.current?.id == shown?.id else { return nil }
        guard let track = player.current else { return result }
        result.title = track.shownTitle
        result.artist = TrackArtistsCache.shared.line(for: track)
        result.liked = LikeStore.shared.contains(track)
        result.playing = player.isPlaying
        result.position = player.positionSeconds.rounded()
        result.startedAt = player.isPlaying ? Date().addingTimeInterval(-player.positionSeconds) : nil
        result.duration = player.durationSeconds > 0 ? player.durationSeconds.rounded() : track.durationSeconds.map(Double.init)
        return result
    }

    /// Les quatre premiers épinglés de la bibliothèque.
    private func pinned() async -> [WidgetSnapshot.Item] {
        var out: [WidgetSnapshot.Item] = []
        for pin in PinStore.shared.pins.prefix(4) {
            var link = URLComponents(string: "encre://pin")
            link?.queryItems = [URLQueryItem(name: "id", value: pin.id)]
            out.append(.init(id: "pin:\(pin.id)", title: pin.title, subtitle: pin.subtitle ?? "", cover: await cover(pin.cover, side: 260),
                             round: pin.kind == "artist", link: link?.string))
        }
        return out
    }

    private func items(_ list: [(id: String, title: String, subtitle: String, cover: String?)]) async -> [WidgetSnapshot.Item] {
        var out: [WidgetSnapshot.Item] = []
        for one in list {
            out.append(.init(id: one.id, title: one.title, subtitle: one.subtitle, cover: await self.cover(one.cover, side: 200)))
        }
        return out
    }

    /// Pochette réduite : un widget n'a que 30 Mo de mémoire.
    private func cover(_ address: String?, side: Int) async -> Data? {
        guard let address else { return nil }
        let key = "\(side)|\(address)" as NSString
        if let hit = covers.object(forKey: key) { return hit as Data }
        for candidate in [SharpArtwork.url(address, size: side), address] {
            guard let url = URL(string: candidate) else { continue }
            guard let (data, response) = try? await URLSession.shared.data(for: URLRequest(url: url, timeoutInterval: 6)),
                  (response as? HTTPURLResponse)?.statusCode ?? 200 == 200, let image = UIImage(data: data),
                  let small = await image.byPreparingThumbnail(ofSize: Self.fill(image.size, CGFloat(side))),
                  let jpeg = small.jpegData(compressionQuality: 0.8) else { continue }
            covers.setObject(jpeg as NSData, forKey: key)
            return jpeg
        }
        return nil
    }

    private static func fill(_ size: CGSize, _ side: CGFloat) -> CGSize {
        let scale = side / max(min(size.width, size.height), 1)
        return CGSize(width: size.width * scale, height: size.height * scale)
    }

    /// La pochette réduite à un point : sa couleur moyenne.
    private static func tint(_ jpeg: Data) -> [Double]? {
        guard let image = UIImage(data: jpeg)?.cgImage else { return nil }
        var pixel = [UInt8](repeating: 0, count: 4)
        guard let context = CGContext(data: &pixel, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4,
                                      space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
        context.interpolationQuality = .medium
        context.draw(image, in: CGRect(x: 0, y: 0, width: 1, height: 1))
        return pixel.prefix(3).map { Double($0) / 255 }
    }

    // MARK: Boutons

    private func run(_ command: String) async {
        let player = PlayerManager.shared
        player.restoreSession()
        switch command {
        case "toggle":
            if player.current == nil { await playFirstMix() } else { player.togglePlayPause() }
        case "next": player.next()
        case "previous": player.previous()
        case "like":
            if let track = player.current {
                await LikeStore.shared.refresh()
                _ = try? await LikeStore.shared.toggle(track)
            }
        case "sleep-more":
            let left = max(0, player.sleepDeadline?.timeIntervalSinceNow ?? 0)
            player.setSleepTimer(.minutes(Int((left / 60).rounded(.up)) + 15))
        case "sleep-stop": player.setSleepTimer(nil)
        default: break
        }
        await settle()
    }

    private func play(_ item: String) async {
        let player = PlayerManager.shared
        player.restoreSession()
        guard let colon = item.firstIndex(of: ":") else { return }
        let id = String(item[item.index(after: colon)...])
        switch item[..<colon] {
        case "mix":
            if let mix = HomeViewModel.saved.mixes.first(where: { $0.id == id }), let first = mix.tracks.first {
                player.play(first, context: mix.tracks, name: mix.title)
            }
        case "pin":
            if let pin = PinStore.shared.pins.first(where: { $0.id == id }), let tracks = try? await pin.tracks(), let first = tracks.first {
                player.play(first, context: tracks, name: pin.title)
            }
        case "next":
            if let track = player.upNext.first(where: { $0.id == id }) { player.playFromUpNext(track) }
        default:
            let list = recent
            if let track = list.first(where: { $0.id == id }) { player.play(track, context: list, name: "Écoutés récemment") }
        }
        await settle()
    }

    private func playFirstMix() async {
        var mixes = HomeViewModel.saved.mixes
        if mixes.isEmpty { mixes = (try? await APIClient.shared.mixes()) ?? [] }
        guard let mix = mixes.first(where: { !$0.tracks.isEmpty }), let first = mix.tracks.first else { return }
        PlayerManager.shared.play(first, context: mix.tracks, name: mix.title)
    }

    /// iOS redessine le widget dès que le bouton a rendu la main : l'état doit être prêt avant.
    private func settle() async {
        try? await Task.sleep(for: .milliseconds(350))
        await publish()
    }
}

/// Répond aux widgets, sur l'iPhone seulement (127.0.0.1) : une connexion, l'état en JSON, et on raccroche.
private final class WidgetServer: @unchecked Sendable {
    private let queue = DispatchQueue(label: "sona.widgets.envoi")
    private var listener: NWListener?
    private var payload = Data()

    func send(_ data: Data) {
        queue.async {
            self.payload = data
            if self.listener == nil { self.open() }
        }
    }

    func start() { queue.async { self.open() } }

    private func open() {
        listener?.stateUpdateHandler = nil
        listener?.cancel()
        let parameters = NWParameters.tcp
        parameters.allowLocalEndpointReuse = true
        parameters.requiredLocalEndpoint = .hostPort(host: WidgetWire.host, port: WidgetWire.port)
        listener = try? NWListener(using: parameters)
        listener?.stateUpdateHandler = { [weak self] state in
            if case .failed = state { self?.listener = nil }
        }
        listener?.newConnectionHandler = { [weak self] connection in
            guard let self else { return }
            connection.start(queue: self.queue)
            // Rien de prêt (app tout juste lancée) : le widget garde ce qu'il avait.
            connection.send(content: self.payload, contentContext: .finalMessage, isComplete: true, completion: .contentProcessed { _ in
                self.queue.asyncAfter(deadline: .now() + 2) { connection.cancel() }
            })
        }
        listener?.start(queue: queue)
    }
}
