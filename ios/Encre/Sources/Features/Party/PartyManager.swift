import Combine
import Foundation

/// « Écoute ensemble » côté app. Toutes les deux secondes :
/// - l'hôte envoie ce qu'il joue (titre, position, pause) dès que ça change,
///   et reprend dans sa file les titres proposés par les autres ;
/// - un invité relit l'état et cale son lecteur dessus : même titre, même
///   position (à ~2 s près), même pause.
@MainActor
final class PartyManager: ObservableObject {
    static let shared = PartyManager()

    @Published private(set) var state: PartyState? {
        didSet { PartyActivity.sync(state, reaction: nil) }
    }
    @Published var errorMessage: String?
    /// Réactions arrivées depuis la dernière lecture de l'état (animées à l'écran).
    @Published private(set) var freshReactions: [PartyReaction] = []
    /// Invité : décalage avec la position de l'hôte, pour l'afficher.
    @Published private(set) var driftSeconds: Double = 0

    private var loop: Task<Void, Never>?
    private var lastReactionId = 0
    private var fetchedAt = Date()
    /// Titre pendant lequel une proposition a déjà été reprise.
    private var takenDuring: String?
    /// Dernier état envoyé par l'hôte.
    private var sent: (trackId: String?, paused: Bool, position: Double, at: Date, upcoming: String)?
    /// Dernier changement du serveur suivi par l'hôte (-1 : à relire).
    private var seq = -1
    private var lastCommandId = 0
    /// Moitié du dernier aller-retour : la position a vieilli d'autant en route.
    private var latency: Double = 0

    private let player = PlayerManager.shared

    var isInParty: Bool { state != nil }
    var isHost: Bool { state?.isHost == true }
    var isGuest: Bool { state != nil && state?.isHost == false }

    /// Après un redémarrage de l'app : retour dans la session en cours.
    func restore() async {
        guard state == nil, !StationManager.shared.isOn, let code = UserDefaults.standard.string(forKey: "sona.party") else { return }
        do {
            enter(try await APIClient.shared.joinParty(code: code))
        } catch APIError.server(let status, _) where status == 404 || status == 403 {
            UserDefaults.standard.removeObject(forKey: "sona.party")
        } catch {
            // Réseau coupé : on réessaiera à la prochaine ouverture.
        }
    }

    private init() {}

    // MARK: - Entrer / sortir

    func create() async {
        do {
            let fresh = try await APIClient.shared.createParty()
            enter(fresh)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func join(code: String) async {
        do {
            let fresh = try await APIClient.shared.joinParty(code: code.uppercased().trimmingCharacters(in: .whitespaces))
            enter(fresh)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func leave() async {
        guard let code = state?.code else { return }
        loop?.cancel()
        loop = nil
        state = nil
        sent = nil
        player.followsParty = false
        UserDefaults.standard.removeObject(forKey: "sona.party")
        try? await APIClient.shared.leaveParty(code: code)
    }

    private func enter(_ fresh: PartyState) {
        if StationManager.shared.isOn { Task { await StationManager.shared.leave(stop: false) } }
        UserDefaults.standard.set(fresh.code, forKey: "sona.party")
        // Session neuve : ce lecteur fait foi. Retour dans une session : c'est le serveur.
        seq = fresh.track == nil ? (fresh.seq ?? 0) : -1
        lastCommandId = fresh.commands?.map(\.id).max() ?? 0
        player.liveHeld = false
        errorMessage = nil
        lastReactionId = fresh.reactions.map(\.id).max() ?? 0
        sent = nil
        state = fresh
        fetchedAt = Date()
        player.followsParty = !fresh.isHost
        if !fresh.isHost { follow(fresh) }
        loop?.cancel()
        loop = Task { [weak self] in
            while !Task.isCancelled {
                await self?.tick()
                try? await Task.sleep(for: .seconds(2))
            }
        }
    }

    // MARK: - Boucle

    private func tick() async {
        guard let code = state?.code else { return }
        do {
            let asked = Date()
            var fresh = try await APIClient.shared.partyState(code: code)
            fetchedAt = Date()
            latency = min(fetchedAt.timeIntervalSince(asked) / 2, 1)
            player.followsParty = !fresh.isHost
            if fresh.isHost {
                if (fresh.seq ?? 0) > seq { applyServer(fresh) }
                runHostDuties(fresh)
                fresh = await publishIfNeeded(fresh)
                fresh = await takeProposals(fresh)
            } else {
                follow(fresh)
            }
            collectReactions(fresh)
            state = fresh
        } catch APIError.server(let status, _) where status == 404 || status == 403 {
            // Session terminée (l'hôte est parti) ou plus membre.
            errorMessage = "La session est terminée."
            UserDefaults.standard.removeObject(forKey: "sona.party")
            loop?.cancel()
            state = nil
            player.followsParty = false
        } catch {
            // Coupure passagère : on réessaie au prochain tour.
        }
    }

    /// Hôte : le serveur a changé la lecture (vote, commande d'un invité, ou retour dans la session).
    private func applyServer(_ fresh: PartyState) {
        seq = fresh.seq ?? 0
        guard let track = fresh.track else { return }
        let target = fresh.position + (fresh.paused ? 0 : latency)
        if player.current?.id != track.id {
            player.followServer(track, at: target)
        } else if abs(player.exactPositionSeconds - target) > 1.5 {
            player.seek(toSeconds: target, live: true)
        }
        if fresh.paused { player.pause() } else if player.current?.id == track.id && !player.isPlaying { player.resume() }
        sent = (track.id, fresh.paused, target, Date(), "")
    }

    /// Hôte : ce que le serveur ne peut pas faire seul (rien de prévu ensuite) reste à ce lecteur.
    private func runHostDuties(_ fresh: PartyState) {
        for command in (fresh.commands ?? []) where command.id > lastCommandId {
            lastCommandId = command.id
            if command.action == "next" { player.next() }
            if command.action == "previous" { player.previous() }
        }
        if let skip = fresh.skip, skip.votes >= skip.needed, fresh.track?.id == player.current?.id { player.next() }
    }

    /// Hôte : envoie l'état du lecteur s'il a changé (titre, pause, saut).
    private func publishIfNeeded(_ current: PartyState) async -> PartyState {
        let track = player.current
        // Titre en train de charger : pas une pause, sinon les invités s'arrêtaient à chaque changement.
        let paused = !player.isPlaying && !player.isLoading
        let position = player.exactPositionSeconds
        let upcoming = Array(player.upNext.prefix(30))
        let next = upcoming.map(\.id).joined(separator: ",")
        var changed = sent == nil || sent?.trackId != track?.id || sent?.paused != paused || sent?.upcoming != next
        if let sent, !changed, !paused {
            let expected = sent.position + Date().timeIntervalSince(sent.at)
            changed = abs(expected - position) > 1.5  // saut dans le titre
        }
        guard changed else { return current }
        sent = (track?.id, paused, position, Date(), next)
        let reply = try? await APIClient.shared.setPartyState(
            code: current.code, track: track, position: position, paused: paused, upcoming: upcoming, seq: max(seq, 0), device: ConnectManager.shared.deviceId)
        if let reply, (reply.seq ?? 0) > seq { applyServer(reply) }
        return reply ?? current
    }

    /// Hôte : les titres proposés passent dans sa file (après ceux déjà prévus).
    /// Soirée : la proposition la plus votée passe juste après le titre en
    /// cours, prise dans ses 25 dernières secondes (ou tout de suite si rien
    /// d'autre n'est prévu) — le temps que les votes s'accumulent. Une seule
    /// par titre.
    private func takeProposals(_ current: PartyState) async -> PartyState {
        guard let top = current.queue.first, let playing = player.current else { return current }
        let remaining = player.durationSeconds - player.positionSeconds
        let endingSoon = player.durationSeconds > 0 && remaining < 25
        guard player.upNext.isEmpty || (endingSoon && takenDuring != playing.id) else { return current }
        takenDuring = playing.id
        player.playNext([top.track])
        return (try? await APIClient.shared.consumePartyQueue(code: current.code, ids: [top.id])) ?? current
    }

    /// Invité : même titre, même position, même pause que l'hôte.
    private func follow(_ fresh: PartyState) {
        guard let track = fresh.track else { return }
        let target = fresh.position + (fresh.paused ? 0 : latency + Date().timeIntervalSince(fetchedAt))
        if player.current?.id != track.id {
            player.playForParty(track, at: target)
            if fresh.paused || player.liveHeld { player.pause() }
            return
        }
        if fresh.paused || player.liveHeld {
            if player.isPlaying { player.pause() }
            if fresh.paused && abs(player.exactPositionSeconds - target) > 1.5 { player.seek(toSeconds: target, live: true) }
            driftSeconds = 0
            return
        }
        if !player.isPlaying && !player.isLoading { player.resume() }
        guard !player.isLoading else { return }
        let drift = player.exactPositionSeconds - target
        driftSeconds = drift
        if abs(drift) > 1.5 { player.seek(toSeconds: target, live: true) }
    }

    private func collectReactions(_ fresh: PartyState) {
        let new = fresh.reactions.filter { $0.id > lastReactionId }
        guard !new.isEmpty else { return }
        lastReactionId = new.map(\.id).max() ?? lastReactionId
        freshReactions = new
        PartyActivity.sync(fresh, reaction: new.last?.emoji)
    }

    // MARK: - Actions

    func propose(_ track: Track) async {
        guard let code = state?.code else { return }
        do {
            state = try await APIClient.shared.proposeToParty(code: code, track: track)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func vote(_ itemId: Int) async {
        guard let code = state?.code else { return }
        do {
            state = try await APIClient.shared.voteInParty(code: code, itemId: itemId)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func voteSkip() async {
        guard let code = state?.code else { return }
        do {
            state = try await APIClient.shared.skipInParty(code: code)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func say(_ text: String) async {
        guard let code = state?.code else { return }
        do {
            state = try await APIClient.shared.chatInParty(code: code, text: text)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func react(_ emoji: String) async {
        guard let code = state?.code else { return }
        if let fresh = try? await APIClient.shared.reactInParty(code: code, emoji: emoji) {
            collectReactions(fresh)
            state = fresh
        }
    }
}
