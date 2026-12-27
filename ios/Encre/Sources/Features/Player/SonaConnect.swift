import Combine
import SwiftUI
import UIKit

/// Sona Connect : un seul lecteur pour tous tes appareils, comme Spotify
/// Connect — reprendre sur l'iPhone ce qui jouait sur le PC (et l'inverse),
/// piloter l'un depuis l'autre, envoyer la musique d'un appareil à l'autre.
/// L'iPhone se signale au serveur toutes les quelques secondes
/// (`/connect/sync`) et exécute les commandes reçues.
@MainActor
final class ConnectManager: ObservableObject {
    static let shared = ConnectManager()

    @Published private(set) var devices: [ConnectDevice] = []
    @Published private(set) var session: ConnectSession?
    @Published private(set) var activeDeviceId: String?
    @Published private(set) var lastMessage: String?
    /// Titre en train de partir vers un autre appareil (animation d'envoi).
    @Published private(set) var flight: SendFlight?
    /// Appareil choisi dans « Appareils » pour le piloter (gardé d'un
    /// lancement à l'autre).
    @Published private(set) var controlId: String? = UserDefaults.standard.string(forKey: "encre.connectControl")
    /// Appareil quitté (« Se déconnecter », « Reprendre ici ») : il garde la dernière lecture du compte, mais on ne le pilote
    /// plus tant qu'il n'est pas choisi de nouveau. Sans ça, l'iPhone y restait accroché.
    @Published private(set) var releasedId: String? = UserDefaults.standard.string(forKey: "encre.connectReleased")
    /// Appareils enregistrés du compte (PC…), allumés ou non.
    @Published private(set) var saved: [SavedDevice] = []
    /// L'iPhone sert vraiment de télécommande (appareil choisi, ou une
    /// commande envoyée) : écran verrouillé et boutons de volume pilotent
    /// l'appareil (voir `RemoteNowPlaying`).
    @Published private(set) var engaged = false
    /// Un appareil voisin (casque Quest, TV…) demande l'accès au compte : proposé en alerte.
    @Published private(set) var loginRequest: DeviceLoginRequest?
    private var answeredLoginCodes = Set<String>()
    private var receivedAt = Date()
    private var loop: Task<Void, Never>?
    private var claimPending = false
    /// Lecture lancée par une commande reçue : pas de « prise de main ».
    private var remoteStartUntil = Date.distantPast
    /// Lecture/pause demandée à l'instant à l'autre appareil : gardée à
    /// l'écran jusqu'à sa confirmation (une réponse partie avant ne
    /// l'annule pas).
    private var expectedPaused: (target: String, value: Bool, until: Date)?
    private var cancellables = Set<AnyCancellable>()

    let deviceId: String = {
        if let saved = UserDefaults.standard.string(forKey: "encre.connectDevice") { return saved }
        let id = "iphone-" + UUID().uuidString.prefix(12).lowercased()
        UserDefaults.standard.set(id, forKey: "encre.connectDevice")
        return id
    }()

    private init() {}

    var otherDevices: [ConnectDevice] { devices.filter { !$0.isMe } }

    /// Réponse à la demande de connexion affichée (autoriser ou refuser).
    func answerLoginRequest(_ ask: DeviceLoginRequest, approve: Bool) async {
        answeredLoginCodes.insert(ask.userCode)
        if loginRequest?.userCode == ask.userCode { loginRequest = nil }
        do {
            try await APIClient.shared.answerDeviceLink(code: ask.userCode, approve: approve)
            lastMessage = approve ? "\(ask.name) est connecté à ton compte" : "Connexion refusée"
        } catch {
            lastMessage = error.localizedDescription
        }
    }

    /// L'alerte a été fermée sans réponse (elle ne revient pas pour ce code).
    func dismissLoginRequest() {
        if let ask = loginRequest { answeredLoginCodes.insert(ask.userCode) }
        loginRequest = nil
    }

    /// L'appareil qui joue ailleurs pendant que rien ne joue ici.
    var remoteDevice: ConnectDevice? {
        guard let activeDeviceId, activeDeviceId != deviceId, !PlayerManager.shared.isPlaying else { return nil }
        return devices.first { $0.id == activeDeviceId && $0.playing }
    }

    /// L'appareil choisi dans « Appareils », s'il est allumé.
    var chosenDevice: ConnectDevice? {
        guard let controlId else { return nil }
        return devices.first { $0.id == controlId && !$0.isMe }
    }

    /// L'appareil à piloter depuis le lecteur, tant que rien ne joue sur cet
    /// iPhone : celui choisi dans « Appareils », sinon celui de la dernière
    /// lecture du compte, s'il est connecté — qu'il joue ou soit en pause.
    var remoteTarget: ConnectDevice? {
        guard !PlayerManager.shared.isPlaying else { return nil }
        if let chosen = chosenDevice { return chosen }
        guard let session, session.deviceId != deviceId, session.deviceId != releasedId else { return nil }
        return devices.first { $0.id == session.deviceId && !$0.isMe }
    }

    /// Les commandes du système (écran verrouillé, écouteurs, Siri) vont à
    /// l'appareil piloté plutôt qu'au lecteur de l'iPhone.
    var handlesRemoteCommands: Bool { engaged && remoteTarget != nil }

    /// Toucher un titre lance la lecture sur l'appareil choisi dans
    /// « Appareils » (comme Spotify Connect) tant qu'on le pilote.
    var playsOnChosenDevice: ConnectDevice? {
        // Pas besoin d'avoir « engagé » la télécommande depuis le lancement : l'appareil choisi est gardé
        // d'une fois sur l'autre, et le mini-lecteur dit déjà « Lecture sur … » (sinon le titre partait sur l'iPhone).
        // Même appareil que celui affiché « Connecté à … » dans le lecteur (choisi, ou celui de la dernière lecture du compte) :
        // sinon le titre partait sur l'iPhone, et la lecture ici coupait la télécommande.
        remoteTarget
    }

    /// Siri et Raccourcis : l'appareil à piloter quand rien ne joue sur
    /// l'iPhone — celui choisi dans « Appareils », ou celui qui joue ailleurs.
    func intentTarget() async -> ConnectDevice? {
        guard !PlayerManager.shared.isPlaying else { return nil }
        await sync()  // au réveil de l'app, ce qu'on sait peut dater
        // Même en pause : sinon « reprendre » ne relançait jamais le PC (et l'iPhone se mettait à jouer).
        return remoteTarget
    }

    /// Envoie une commande de Siri / Raccourcis à `intentTarget()`. Vrai si
    /// elle est partie (sinon : à l'iPhone de s'en charger).
    func intentCommand(_ action: String) async -> Bool {
        guard let target = await intentTarget() else { return false }
        var action = action
        if action == "toggle" { action = now(on: target).paused ? "play" : "pause" }
        guard (try? await APIClient.shared.connectCommand(from: deviceId, to: target.id, action: action)) != nil else {
            return false
        }
        syncSoon()
        return true
    }

    /// Ce que joue un autre appareil : titre, pause, position (qui avance).
    struct RemoteNow {
        var track: Track?
        var paused: Bool
        var position: Double
    }

    func now(on device: ConnectDevice) -> RemoteNow {
        if let session, session.deviceId == device.id {
            return RemoteNow(track: session.track, paused: session.paused, position: remotePosition)
        }
        var position = (device.position ?? 0) + (device.playing && device.buffering != true ? Date().timeIntervalSince(receivedAt) : 0)
        if let duration = device.track?.durationSeconds, duration > 0 { position = min(position, Double(duration)) }
        return RemoteNow(track: device.track, paused: !device.playing, position: position)
    }

    /// Position de la lecture distante (elle avance entre deux relevés).
    var remotePosition: Double {
        guard let session else { return 0 }
        return session.position + (session.paused || session.buffering == true ? 0 : Date().timeIntervalSince(receivedAt))
    }

    func start() {
        guard loop == nil else { return }
        // Lecture lancée ici à la main : les autres appareils se mettent en pause.
        PlayerManager.shared.$isPlaying
            .removeDuplicates()
            .dropFirst()
            // `@Published` prévient avant d'écrire : on attend la nouvelle valeur.
            .receive(on: DispatchQueue.main)
            .sink { [weak self] playing in
                guard let self else { return }
                // Lecture lancée ici à la main : on ne pilote plus un autre appareil.
                if playing, Date() > self.remoteStartUntil {
                    if self.controlId != nil { self.setControl(nil) }
                    self.engaged = false
                }
                self.publishRemote(playing: playing)
                // Lecture/pause ici : les autres appareils le savent tout de suite.
                // Suivre une session ou une station n'est pas un transfert : mes autres appareils continuent.
                if playing, Date() > self.remoteStartUntil, !PlayerManager.shared.followsParty { self.claimPending = true }
                self.syncSoon()
            }
            .store(in: &cancellables)
        PlayerManager.shared.$current
            .map { $0?.id }
            .removeDuplicates()
            .dropFirst()
            .sink { [weak self] _ in self?.syncSoon() }
            .store(in: &cancellables)
        // Chargement fini (ou commencé) : la position des autres repart (ou s'arrête).
        PlayerManager.shared.$isLoading
            .removeDuplicates()
            .dropFirst()
            .sink { [weak self] _ in self?.syncSoon() }
            .store(in: &cancellables)
        // Aléatoire / répéter changés ici : la télécommande d'en face le voit.
        PlayerManager.shared.$shuffleEnabled
            .removeDuplicates()
            .dropFirst()
            .sink { [weak self] _ in self?.syncSoon() }
            .store(in: &cancellables)
        PlayerManager.shared.$repeatMode
            .removeDuplicates()
            .dropFirst()
            .sink { [weak self] _ in self?.syncSoon() }
            .store(in: &cancellables)
        // Connexion qui attend les nouvelles : le serveur répond dès qu'une
        // commande arrive ou que la lecture change sur un autre appareil.
        loop = Task { [weak self] in
            while !Task.isCancelled {
                guard let self else { return }
                let active = UIApplication.shared.applicationState == .active
                let listening = active || PlayerManager.shared.isPlaying || self.remoteTarget != nil
                if listening {
                    if !(await self.sync(wait: 25)) { try? await Task.sleep(for: .seconds(3)) }
                } else {
                    await self.sync()
                    try? await Task.sleep(for: .seconds(20))
                }
            }
        }
    }

    func syncSoon() {
        Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(150))
            await self?.sync()
        }
    }

    /// Relevé (et, avec `wait`, attente d'une nouveauté côté serveur).
    /// Faux si le serveur n'a pas répondu.
    @discardableResult
    func sync(wait: Double = 0) async -> Bool {
        let player = PlayerManager.shared
        let claim = claimPending && player.isPlaying
        if claim { claimPending = false }
        guard let response = try? await APIClient.shared.connectSync(
            deviceId: deviceId, name: UIDevice.current.name, state: player.connectPlayback, claim: claim, wait: wait
        ) else {
            if claim { claimPending = true }  // la demande n'est pas partie : elle repartira
            return false
        }
        receivedAt = Date()
        var freshDevices = response.devices
        var fresh = response.session
        if let expected = expectedPaused {
            let index = freshDevices.firstIndex { $0.id == expected.target }
            let confirmed = index.map { freshDevices[$0].playing == !expected.value }
                ?? (fresh?.paused == expected.value)
            if Date() > expected.until || confirmed {
                expectedPaused = nil
            } else {
                if var current = fresh, current.deviceId == expected.target {
                    current.paused = expected.value
                    fresh = current
                }
                if let index { freshDevices[index].playing = !expected.value }
            }
        }
        // Annoncé seulement si ça a changé : un relevé identique redessinait tout ce qui observe Sona Connect.
        if devices != freshDevices { devices = freshDevices }
        if session != fresh { session = fresh }
        if fresh?.deviceId == deviceId { setReleased(nil) }  // la main est revenue ici : la suite est comme avant
        if activeDeviceId != response.activeDeviceId { activeDeviceId = response.activeDeviceId }
        if loginRequest == nil,
           let ask = response.loginRequests?.first(where: { !answeredLoginCodes.contains($0.userCode) }) {
            loginRequest = ask
        }
        for command in response.commands { run(command) }
        publishRemote()
        return true
    }

    private func run(_ command: ConnectCommand) {
        let player = PlayerManager.shared
        switch command.action {
        case "play":
            remoteStartUntil = Date().addingTimeInterval(3)
            claimPending = !player.followsParty
            player.liveHeld = false
            player.resume()
        case "pause":
            claimPending = false
            // Station ou session suivie : sans ça, le direct relançait la lecture aussitôt.
            if player.followsParty { player.liveHeld = true }
            if player.isPlaying {
                player.pause()
                if let from = command.from { show("Lecture passée sur \(from)") }
            }
        case "toggle":
            remoteStartUntil = Date().addingTimeInterval(3)
            claimPending = !player.isPlaying && !player.followsParty
            player.togglePlayPause()
        case "next":
            player.next()
        case "previous":
            player.previous()
        case "seek":
            if let position = command.position { player.seek(toSeconds: position) }
        case "volume":
            if let volume = command.volume { SystemVolume.set(volume) }
        case "shuffle":
            player.toggleShuffle()
        case "repeat":
            player.cycleRepeat()
        case "play_tracks":
            if let queue = command.queue, !queue.isEmpty {
                remoteStartUntil = Date().addingTimeInterval(3)
                leaveLive()
                player.playTransferred(queue: queue, index: min(command.index ?? 0, queue.count - 1), position: 0, name: command.name)
                land(queue[min(command.index ?? 0, queue.count - 1)], from: command.from)
            }
        case "play_index":
            if let index = command.index {
                remoteStartUntil = Date().addingTimeInterval(3)
                player.playConnectIndex(index)
            }
        case "transfer":
            guard let queue = command.queue, !queue.isEmpty else { return }
            remoteStartUntil = Date().addingTimeInterval(3)
            leaveLive()
            player.playTransferred(
                queue: queue, index: min(command.index ?? 0, queue.count - 1),
                position: command.position ?? 0, name: command.name
            )
            land(queue[min(command.index ?? 0, queue.count - 1)], from: command.from)
        default:
            break
        }
    }

    /// Lance l'animation d'envoi : la pochette part vers l'appareil.
    private func takeOff(_ track: Track?, to device: ConnectDevice) {
        flight = SendFlight(coverURL: track?.coverURL, deviceName: device.name, deviceKind: device.kind)
    }

    /// Un titre arrive ici depuis `name` : la pochette atterrit.
    private func land(_ track: Track?, from name: String?) {
        flight = SendFlight(coverURL: track?.coverURL, deviceName: name ?? "un autre appareil", deviceKind: "web", incoming: true)
    }

    func endFlight(_ id: UUID) {
        if flight?.id == id { flight = nil }
    }

    /// Un autre appareil envoie sa musique ici : on quitte d'abord le direct suivi, qui reprendrait la main.
    private func leaveLive() {
        let player = PlayerManager.shared
        guard player.followsParty else { return }
        if StationManager.shared.state?.track != nil {
            Task { await StationManager.shared.leave(stop: false) }
        } else {
            Task { await PartyManager.shared.leave() }  // jamais l'hôte : lui ne « suit » personne
        }
        player.followsParty = false
        player.onStation = false
        player.liveHeld = false
    }

    private func show(_ message: String) {
        lastMessage = message
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(3))
            if self?.lastMessage == message { self?.lastMessage = nil }
        }
    }

    // MARK: Actions

    /// Choisit l'appareil à piloter (nil : plus aucun).
    func setControl(_ id: String?) {
        controlId = id
        if id == nil { engaged = false } else { setReleased(nil) }
        UserDefaults.standard.set(id, forKey: "encre.connectControl")
        publishRemote()
    }

    private func setReleased(_ id: String?) {
        guard id != releasedId else { return }
        releasedId = id
        UserDefaults.standard.set(id, forKey: "encre.connectReleased")
    }

    /// L'iPhone redevient un lecteur, tout de suite et sans rien demander au serveur ; l'autre appareil continue.
    func release() {
        if let session, session.deviceId != deviceId { setReleased(session.deviceId) }
        expectedPaused = nil
        setControl(nil)
    }

    /// Dit aux listes quel titre joue sur l'appareil piloté (rien si l'iPhone joue lui-même).
    private func publishRemote(playing: Bool? = nil) {
        guard !(playing ?? PlayerManager.shared.isPlaying), let device = remoteTarget else {
            RemoteFlag.shared.update(false)
            return
        }
        let state = now(on: device)
        RemoteFlag.shared.update(true, trackId: state.track?.id, paused: state.paused)
    }

    /// Choisi dans « Appareils » : l'iPhone devient sa télécommande (sa
    /// propre musique s'arrête ; « Envoyer » la fait continuer dessus).
    func control(_ device: ConnectDevice) {
        if PlayerManager.shared.isPlaying {
            remoteStartUntil = Date().addingTimeInterval(1)
            PlayerManager.shared.pause()
        }
        setControl(device.id)
        engaged = true
        syncSoon()
    }

    /// Lance des titres sur un autre appareil (recherche, album…) et le pilote.
    func play(_ tracks: [Track], index: Int = 0, name: String? = nil, on device: ConnectDevice) async {
        // 150 titres au plus, autour du titre choisi (au-delà du 150e, un autre se lançait).
        let first = max(0, min(index - 20, tracks.count - 150))
        let queue = Array(tracks.dropFirst(first).prefix(150))
        guard !queue.isEmpty else { return }
        do {
            try await APIClient.shared.connectCommand(
                from: deviceId, to: device.id, action: "play_tracks", index: min(max(0, index - first), queue.count - 1),
                queue: queue, name: name
            )
        } catch {
            show("\(device.name) ne répond pas")
            return
        }
        // Ce qui joue ici s'arrête quand l'autre joue vraiment (le serveur envoie alors la pause).
        setControl(device.id)
        engaged = true
        takeOff(queue[min(max(0, index - first), queue.count - 1)], to: device)
        syncSoon()
        confirmHandoff(to: device)
    }

    /// L'autre appareil confirme en jouant ; sans réponse, la musique reste ici et on le dit.
    private func confirmHandoff(to device: ConnectDevice) {
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(20))
            await self?.sync()
            if let self, self.session?.deviceId != device.id { self.show("\(device.name) ne répond pas") }
        }
    }

    /// « Écouter sur cet iPhone » depuis la télécommande d'un appareil.
    func listenHere(from device: ConnectDevice) {
        let playing = self.now(on: device)
        release()  // sans attendre que le son ait chargé
        if session?.deviceId == device.id {
            resumeHere()
            return
        }
        guard let track = playing.track else { return }
        land(track, from: device.name)
        // Sa file entière, pas seulement le titre en cours. La pause lui arrive quand la musique joue ici.
        Task {
            if let queue = try? await APIClient.shared.connectQueue(deviceId: device.id), !queue.queue.isEmpty {
                PlayerManager.shared.playTransferred(queue: queue.queue, index: queue.index, position: playing.position, name: queue.name)
            } else {
                PlayerManager.shared.playTransferred(queue: [track], index: 0, position: playing.position, name: nil)
            }
        }
    }

    // MARK: Appareils enregistrés

    func refreshSaved() async {
        if let list = try? await APIClient.shared.connectSaved() { saved = list }
    }

    func save(_ device: ConnectDevice) async throws {
        let item = try await APIClient.shared.connectSave(deviceId: device.id)
        saved = saved.filter { $0.id != item.id } + [item]
    }

    func rename(_ id: String, to name: String) async throws {
        let item = try await APIClient.shared.connectRename(deviceId: id, name: name)
        saved = saved.map { $0.id == id ? item : $0 }
    }

    func forget(_ id: String) async {
        try? await APIClient.shared.connectForget(deviceId: id)
        saved.removeAll { $0.id == id }
        if controlId == id { setControl(nil) }
    }

    /// Reprend ici la dernière lecture du compte (sur un autre appareil).
    func resumeHere() {
        guard let session else { return }
        land(session.track, from: session.deviceName)
        PlayerManager.shared.playTransferred(
            queue: session.queue, index: session.index, position: remotePosition, name: session.name
        )
    }

    /// « Écouter sur… » : la musique continue sur cet appareil, à la même seconde.
    /// Faux si la demande n'est pas partie.
    @discardableResult
    func listen(on device: ConnectDevice) async -> Bool {
        if device.isMe {
            release()
            resumeHere()
            return true
        }
        await sync()  // position à jour avant l'envoi
        do {
            try await APIClient.shared.connectCommand(from: deviceId, to: device.id, action: "transfer")
        } catch {
            // Refusé : la musique continue ici, et on le dit.
            show(error.localizedDescription)
            return false
        }
        // La musique d'ici ne s'arrête que lorsque l'autre joue (le serveur envoie alors la pause).
        takeOff(session?.track ?? PlayerManager.shared.current, to: device)
        syncSoon()
        confirmHandoff(to: device)
        return true
    }

    /// Déconnexion : rien du compte précédent ne reste à l'écran.
    func reset() {
        setControl(nil)
        setReleased(nil)
        devices = []
        session = nil
        activeDeviceId = nil
        saved = []
        loginRequest = nil
        expectedPaused = nil
        claimPending = false
    }

    /// Télécommande de l'appareil qui joue ailleurs.
    func remote(_ action: String, position: Double? = nil, volume: Double? = nil, index: Int? = nil, on: Bool? = nil) {
        guard let target = remoteTarget else { return }
        engaged = true
        // Options : réponse immédiate à l'écran, l'appareil confirme ensuite.
        if let i = devices.firstIndex(where: { $0.id == target.id }) {
            switch action {
            case "shuffle": devices[i].shuffle = !(devices[i].shuffle ?? false)
            case "like": devices[i].liked = !(devices[i].liked ?? false)
            case "repeat": devices[i].repeatMode = (devices[i].repeatMode ?? "off") == "off" ? "one" : "off"
            default: break
            }
        }
        // Position et volume choisis : gardés à l'écran, le curseur ne revient pas en arrière.
        if action == "seek", let position {
            if var session, session.deviceId == target.id {
                session.position = position
                self.session = session
            }
            if let i = devices.firstIndex(where: { $0.id == target.id }) { devices[i].position = position }
            receivedAt = Date()
        }
        if action == "volume", let volume, let i = devices.firstIndex(where: { $0.id == target.id }) {
            devices[i].volume = volume
        }
        var action = action
        // « lecture » ou « pause » explicite (pas « bascule ») : plusieurs
        // appuis rapprochés ne s'annulent pas.
        if action == "toggle" { action = now(on: target).paused ? "play" : "pause" }
        // Réponse immédiate à l'écran, confirmée par l'autre appareil.
        if action == "play" || action == "pause" {
            let paused = action == "pause"
            let current = now(on: target)
            if var session, session.deviceId == target.id {
                session.position = current.position
                session.paused = paused
                self.session = session
            }
            if let index = devices.firstIndex(where: { $0.id == target.id }) {
                devices[index].position = current.position
                devices[index].playing = !paused
            }
            receivedAt = Date()
            expectedPaused = (target.id, paused, Date().addingTimeInterval(4))
        }
        let command = action
        Task {
            do {
                try await APIClient.shared.connectCommand(
                    from: deviceId, to: target.id, action: command, position: position, volume: volume, index: index, on: on
                )
            } catch {
                show("\(target.name) ne répond pas")
            }
            syncSoon()
        }
    }
}

/// « Un autre appareil est à piloter » : un simple booléen, publié
/// seulement quand il change — la barre d'onglets l'observe sans se
/// redessiner à chaque relevé de Sona Connect.
@MainActor
final class RemoteFlag: ObservableObject {
    static let shared = RemoteFlag()
    @Published private(set) var isRemote = false
    /// Le titre de l'appareil piloté et son état : les listes marquent CE titre-là (pas celui resté chargé sur l'iPhone).
    @Published private(set) var trackId: String?
    @Published private(set) var paused = true

    func update(_ value: Bool, trackId: String? = nil, paused: Bool = true) {
        if value != isRemote { isRemote = value }
        let id = value ? trackId : nil
        if id != self.trackId { self.trackId = id }
        if paused != self.paused { self.paused = paused }
    }
}

// MARK: - Interface

/// Tes autres appareils Sona (PC, autre iPhone) : « Écouter dessus ».
/// Dans « Écouter sur » (menu de sortie du lecteur) et `ConnectSheet`.
struct ConnectDevicesSection: View {
    var includeSelf = false
    @ObservedObject private var connect = ConnectManager.shared
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let devices = connect.devices.filter { includeSelf || !$0.isMe }
        DisconnectSection { dismiss() }
        Section {
            ForEach(devices) { device in
                Button {
                    // Déjà connecté, et c'est lui qui joue : rien à lui renvoyer.
                    if connect.remoteTarget?.id == device.id, connect.session?.deviceId == device.id { return dismiss() }
                    Task {
                        await connect.listen(on: device)
                        dismiss()
                    }
                } label: {
                    row(device)
                }
                .disabled(device.isMe && connect.remoteTarget == nil)
            }
            if devices.isEmpty {
                Label("Aucun autre appareil connecté", systemImage: "laptopcomputer.slash")
                    .font(Typo.rowSubtitle).foregroundStyle(Tone.secondary)
            }
        } header: {
            Text("Sona Connect")
        } footer: {
            Text(connect.otherDevices.isEmpty
                 ? "Ouvre Sona sur ton ordinateur : il apparaîtra ici."
                 : "La musique continue sur l'appareil choisi, à la même seconde.")
        }
        .task { await connect.sync() }
    }

    private func row(_ device: ConnectDevice) -> some View {
        let isTarget = connect.remoteTarget?.id == device.id
        return HStack(spacing: 14) {
            Image(systemName: connectDeviceSymbol(device.kind))
                .font(.system(size: 19, weight: .semibold))
                .foregroundStyle(device.playing || isTarget ? .white : Tone.secondary)
                .frame(width: 42, height: 42)
                .background(RoundedRectangle(cornerRadius: 11, style: .continuous)
                    .fill(device.playing || isTarget ? Color.accentColor : Tone.surfaceStrong))
            VStack(alignment: .leading, spacing: 2) {
                Text(device.isMe ? "Cet iPhone" : device.name).font(Typo.rowTitle).foregroundStyle(Tone.primary)
                if device.playing, let track = device.track {
                    HStack(spacing: 6) {
                        EqualizerBars(isAnimating: true).frame(width: 12, height: 10)
                        Text(track.shownTitle).lineLimit(1)
                    }
                    .font(Typo.caption).foregroundStyle(Color.accentColor)
                } else {
                    Text(isTarget ? "En pause · piloté depuis cet iPhone" : "Connecté")
                        .font(Typo.caption).foregroundStyle(Tone.secondary)
                }
            }
            Spacer()
            if isTarget {
                Image(systemName: "checkmark").foregroundStyle(Color.accentColor)
            } else if !device.playing {
                Text(device.isMe ? "Écouter ici" : "Écouter dessus")
                    .font(Typo.caption).foregroundStyle(Color.accentColor)
            }
        }
    }
}

/// Piloter un autre appareil : « Reprendre ici » (la musique vient sur l'iPhone) ou « Se déconnecter » (il garde la sienne).
struct DisconnectSection: View {
    var done: () -> Void
    @ObservedObject private var connect = ConnectManager.shared

    var body: some View {
        if let device = connect.remoteTarget {
            Section {
                if connect.now(on: device).track != nil {
                    Button {
                        connect.listenHere(from: device)
                        done()
                    } label: {
                        Label("Reprendre ici, sur cet iPhone", systemImage: "iphone").font(Typo.rowTitle)
                    }
                }
                Button(role: .destructive) {
                    connect.release()
                    done()
                } label: {
                    Label("Se déconnecter de \(device.name)", systemImage: "xmark.circle.fill").font(Typo.rowTitle)
                }
            } footer: {
                Text("Reprendre ici : la musique continue sur l'iPhone, à la même seconde. Se déconnecter : elle reste sur \(device.name).")
            }
        }
    }
}

struct ConnectSheet: View {
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List { ConnectDevicesSection(includeSelf: true) }
                .navigationTitle("Écouter sur")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar { ToolbarItem(placement: .confirmationAction) { Button("OK") { dismiss() } } }
        }
    }
}

/// Mini-lecteur quand la musique est sur un autre appareil.
struct RemoteMiniPlayer: View {
    var onExpand: () -> Void
    @ObservedObject private var connect = ConnectManager.shared

    var body: some View {
        if let device = connect.remoteTarget {
            let now = connect.now(on: device)
            HStack(spacing: 12) {
                Artwork(url: now.track?.coverURL, cornerRadius: 7).frame(width: 34, height: 34)
                VStack(alignment: .leading, spacing: 1) {
                    Text(now.track?.shownTitle ?? "Rien en lecture").font(Typo.rowTitle).foregroundStyle(Tone.primary).lineLimit(1)
                    Label("Sur \(device.name)", systemImage: connectDeviceSymbol(device.kind))
                        .font(.system(size: 12, weight: .semibold)).foregroundStyle(Color.accentColor).lineLimit(1)
                }
                .modifier(TrackSwipe(next: { connect.remote("next") }, previous: { connect.remote("previous") }))
                Button {
                    connect.remote("toggle")
                } label: {
                    Image(systemName: now.paused ? "play.fill" : "pause.fill")
                        .contentTransition(.symbolEffect(.replace.downUp))
                        .font(.system(size: 19, weight: .semibold))
                        .foregroundStyle(Tone.primary)
                        .frame(width: 40, height: 40)
                }
                .buttonStyle(.pressable(scale: 0.85))
                .accessibilityLabel(now.paused ? "Lecture" : "Pause")
                Button {
                    connect.remote("next")
                } label: {
                    Image(systemName: "forward.fill")
                        .font(.system(size: 18, weight: .semibold))
                        .foregroundStyle(Tone.primary)
                        .frame(width: 36, height: 40)
                }
                .buttonStyle(.pressable(scale: 0.85))
                .accessibilityLabel("Suivant")
            }
            .padding(.horizontal, 8)
            .frame(maxHeight: .infinity)
            .contentShape(Rectangle())
            .onTapGesture(perform: onExpand)
        }
    }
}

/// Accueil : reprendre ici ce qui jouait sur un autre appareil.
struct ConnectResumeBanner: View {
    @ObservedObject private var connect = ConnectManager.shared
    @ObservedObject private var player = PlayerManager.shared
    @State private var showing = false

    var body: some View {
        if let session = connect.session, session.deviceId != connect.deviceId, !player.isPlaying,
           session.ageSeconds < 6 * 3600 {
            HStack(spacing: 14) {
                Artwork(url: session.track.coverURL, cornerRadius: 10).frame(width: 58, height: 58)
                VStack(alignment: .leading, spacing: 2) {
                    Text(session.paused ? "REPRENDRE DEPUIS \(session.deviceName.uppercased())" : "EN LECTURE SUR \(session.deviceName.uppercased())")
                        .font(.system(size: 11, weight: .bold)).tracking(0.8).foregroundStyle(Color.accentColor).lineLimit(1)
                    Text(session.track.shownTitle).font(Typo.headline).foregroundStyle(Tone.primary).lineLimit(1)
                    Text(session.track.artistLine()).font(Typo.rowSubtitle).foregroundStyle(Tone.secondary).lineLimit(1)
                }
                Spacer(minLength: 0)
                Button {
                    connect.resumeHere()
                } label: {
                    Label("Ici", systemImage: "play.fill")
                        .font(Typo.rowTitle).foregroundStyle(.black)
                        .padding(.horizontal, 14).frame(height: 36)
                        .background(Capsule().fill(.white))
                }
                .buttonStyle(.pressable(scale: 0.95))
            }
            .padding(12)
            .background(
                RoundedRectangle(cornerRadius: 18, style: .continuous)
                    .fill(Tone.surface)
            )
            .contentShape(Rectangle())
            .onTapGesture { showing = true }
            .sheet(isPresented: $showing) { ConnectSheet().presentationDetents([.medium, .large]) }
            .padding(.horizontal, 20)
            .transition(.move(edge: .top).combined(with: .opacity))
        }
    }
}

/// Message bref (« Lecture passée sur Chrome · Mac »).
struct ConnectToast: View {
    @ObservedObject private var connect = ConnectManager.shared

    var body: some View {
        ZStack {
            if let message = connect.lastMessage {
                toast(message)
            }
        }
        .animation(Motion.smooth, value: connect.lastMessage)
    }

    private func toast(_ message: String) -> some View {
        Label(message, systemImage: "hifispeaker.and.appletv.fill")
            .font(Typo.rowTitle)
            .foregroundStyle(.black)
            .padding(.horizontal, 16).padding(.vertical, 10)
            .background(Capsule().fill(.white))
            .shadow(color: .black.opacity(0.3), radius: 12, y: 4)
            .transition(.move(edge: .top).combined(with: .opacity))
    }
}
