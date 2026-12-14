import Foundation

/// Station publique côté app : le serveur tient l'horloge, l'iPhone relit l'état toutes les deux secondes et cale son
/// lecteur dessus. Rien ne se passe « chez soi » à part couper le son : pour passer ou choisir, on vote.
@MainActor
final class StationManager: ObservableObject {
    static let shared = StationManager()

    @Published private(set) var state: StationState?
    @Published var errorMessage: String?
    @Published private(set) var freshReactions: [PartyReaction] = []

    private var loop: Task<Void, Never>?
    private var lastReactionId = 0
    private let player = PlayerManager.shared

    var isOn: Bool { state != nil }

    private init() {}

    func join(code: String) async {
        do {
            if PartyManager.shared.isInParty { await PartyManager.shared.leave() }
            let asked = Date()
            let fresh = try await APIClient.shared.stationState(code: code)
            errorMessage = nil
            lastReactionId = fresh.reactions.map(\.id).max() ?? 0
            player.liveHeld = false
            UserDefaults.standard.set(code, forKey: "sona.station")
            apply(fresh, asked: asked)
            loop?.cancel()
            loop = Task { [weak self] in
                while !Task.isCancelled {
                    try? await Task.sleep(for: .seconds(2))
                    await self?.tick()
                }
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    /// `stop` : couper aussi le son (faux quand la personne lance un titre à elle).
    func leave(stop: Bool = true) async {
        guard let code = state?.code else { return }
        let playing = state?.track != nil
        loop?.cancel()
        loop = nil
        state = nil
        // Passage station → session de groupe : la session a déjà pris `followsParty`, on ne le lui retire pas.
        if !PartyManager.shared.isInParty { player.followsParty = false }
        player.onStation = false
        player.liveHeld = false
        if stop && playing { player.pause() }
        UserDefaults.standard.removeObject(forKey: "sona.station")
        try? await APIClient.shared.leaveStation(code: code)
    }

    func restore() async {
        guard state == nil, let code = UserDefaults.standard.string(forKey: "sona.station") else { return }
        await join(code: code)
    }

    private func tick() async {
        guard let code = state?.code else { return }
        let asked = Date()
        // Coupure passagère : on réessaie au prochain tour.
        guard let fresh = try? await APIClient.shared.stationState(code: code), state != nil else { return }
        apply(fresh, asked: asked)
    }

    private func apply(_ fresh: StationState, asked: Date) {
        state = fresh
        // Sans titre en direct, le lecteur reste libre.
        player.followsParty = fresh.track != nil
        player.onStation = fresh.track != nil
        let new = fresh.reactions.filter { $0.id > lastReactionId }
        if !new.isEmpty {
            lastReactionId = new.map(\.id).max() ?? lastReactionId
            freshReactions = new
        }
        guard let track = fresh.track else { return }
        let target = fresh.position + min(Date().timeIntervalSince(asked) / 2, 1)
        if player.current?.id != track.id {
            player.playForParty(track, at: target)
            if player.liveHeld { player.pause() }
        } else if player.liveHeld {
            if player.isPlaying { player.pause() }
        } else if !player.isLoading {
            if !player.isPlaying { player.resume() }
            if abs(player.exactPositionSeconds - target) > 1.5 { player.seek(toSeconds: target, live: true) }
        }
    }

    func rate(key: String, score: Int) async {
        guard let code = state?.code else { return }
        do {
            let asked = Date()
            apply(try await APIClient.shared.stationRate(code: code, key: key, score: score), asked: asked)
            errorMessage = nil
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    /// `action` : vote, skip, react ou chat.
    func send(_ action: String, _ body: [String: String] = [:]) async {
        guard let code = state?.code else { return }
        do {
            let asked = Date()
            apply(try await APIClient.shared.stationAction(code: code, action, body: body), asked: asked)
            errorMessage = nil
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}
