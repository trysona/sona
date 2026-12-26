import AVFoundation
import Combine
import Foundation
import MediaPlayer
import SwiftUI
import UIKit

enum StationError: LocalizedError {
    case empty

    var errorDescription: String? {
        "Cette radio n'a rien renvoyé pour l'instant — réessaie dans un instant."
    }
}

/// Le temps qui passe (barre, minutes, jauge d'écoute), à part du lecteur : il change deux fois par seconde. Publié
/// par `PlayerManager`, il redessinait à chaque fois tous les écrans qui observent le lecteur (accueil, listes,
/// barre d'onglets…). Seules les petites vues qui montrent le temps observent cette horloge.
@MainActor
final class PlaybackClock: ObservableObject {
    struct Time: Equatable {
        var position: Double = 0
        var duration: Double = 0
        var progress: Double = 0  // 0...1
    }

    @Published fileprivate(set) var time = Time()
    /// Part de l'écoute déjà faite avant qu'elle compte (0...1).
    @Published fileprivate(set) var scrobbleProgress: Double = 0
}

/// Lecture audio : encapsule `AVPlayer`, pointé sur `/stream/{source}/{id}`
/// de l'API Sona (téléchargement + vérification côté serveur, servi avec
/// support `Range` — voir `APIClient.streamRequest`). Garde aussi le
/// contexte de lecture (l'album, la liste d'artiste... d'où vient le
/// morceau) pour "suivant"/"précédent" — un concept purement côté app, la
/// notion de file d'attente n'existe pas côté serveur.
@MainActor
final class PlayerManager: ObservableObject {
    static let shared = PlayerManager()

    @Published private(set) var current: Track?
    @Published private(set) var isPlaying = false
    @Published private(set) var isLoading = false
    /// Position, durée et avancée : lisibles ici à tout moment, mais seule l'horloge les publie (voir `PlaybackClock`).
    let clock = PlaybackClock()
    private(set) var progress: Double { // 0...1
        get { clock.time.progress }
        set { if clock.time.progress != newValue { clock.time.progress = newValue } }
    }
    private(set) var positionSeconds: Double {
        get { clock.time.position }
        set { if clock.time.position != newValue { clock.time.position = newValue } }
    }
    /// Durée réelle du fichier en cours (0 tant qu'elle n'est pas connue) :
    /// plus juste que celle du catalogue, parfois arrondie ou absente.
    private(set) var durationSeconds: Double {
        get { clock.time.duration }
        set { if clock.time.duration != newValue { clock.time.duration = newValue } }
    }

    /// Durée de référence du morceau en cours. Celle du catalogue d'abord :
    /// pendant la lecture directe, le serveur relaie le flux YouTube tel
    /// quel (MP4 fragmenté), dont iOS estime mal la durée — souvent le
    /// double, d'où une barre à mi-course quand le titre se termine. Celle
    /// d'iOS ne sert que si le catalogue n'en donne pas.
    private func referenceDuration() -> Double? {
        if let catalog = current?.durationSeconds, catalog > 0 { return Double(catalog) }
        if let item = player?.currentItem?.duration.seconds, item.isFinite, item > 0 { return item }
        return nil
    }
    @Published var errorMessage: String?

    /// Morceaux à venir après `current`, dans l'ordre — pour l'écran "À
    /// suivre" du lecteur plein écran.
    var upNext: [Track] {
        guard let current, let index = context.firstIndex(where: { $0.id == current.id }) else { return [] }
        return Array(context[(index + 1)...])
    }

    // MARK: Écoute ensemble

    /// Invité d'une session : la lecture suit l'hôte — pas de titre suivant
    /// ni de lecture automatique de son côté, c'est l'hôte qui enchaîne.
    @Published var followsParty = false
    /// Quand on suit : pause chez soi seulement (la session ou la station continue).
    @Published var liveHeld = false
    /// Station publique en direct (et non une session entre potes ni une radio d'artiste : `isStation`) : il ne
    /// reste que la pause. Précédent, suivant, position, aléatoire, répéter et file sont refusés ; seuls les
    /// recalages du serveur (`seek(toSeconds:live:)`) déplacent encore la lecture. Voir `web/station.js` (`stationUi`).
    @Published var onStation = false {
        didSet { if onStation != oldValue { updateRemoteCommandsAvailability() } }
    }

    /// Hôte d'une session : le serveur a changé de titre (vote, commande, absence). La file est gardée.
    func followServer(_ track: Track, at position: Double) {
        pendingSeekSeconds = position > 1 ? position : nil
        var list = context
        if !list.contains(where: { $0.id == track.id }) {
            let at = list.firstIndex(where: { $0.id == current?.id }).map { $0 + 1 } ?? list.count
            list.insert(track, at: at)
        }
        start(track, context: list)
    }
    /// Position où se placer dès que le titre est prêt (rejoindre en cours).
    private var pendingSeekSeconds: Double?

    func playForParty(_ track: Track, at position: Double) {
        endStation()
        resetQueueState(name: "Écoute ensemble")
        pendingSeekSeconds = position > 1 ? position : nil
        start(track, context: [track])
    }

    /// Sona Connect : la file en cours (autour du titre joué) et sa position.
    var connectPlayback: ConnectPlayback? {
        guard let current else { return nil }
        let index = context.firstIndex(where: { $0.id == current.id }) ?? 0
        let queue = context.isEmpty ? [current] : context
        let start = max(0, index - 20)
        let window = Array(queue[start..<min(queue.count, start + 150)])
        return ConnectPlayback(
            queue: window, index: context.isEmpty ? 0 : index - start,
            position: positionSeconds, paused: !isPlaying, volume: SystemVolume.current, name: contextName,
            shuffle: shuffleEnabled,
            repeatMode: repeatMode == .one ? "one" : repeatMode == .all ? "all" : "off",
            buffering: isLoading
        )
    }

    /// Sona Connect : « À suivre » choisi sur la télécommande d'un autre
    /// appareil — l'index se rapporte à la fenêtre de `connectPlayback`.
    func playConnectIndex(_ index: Int) {
        guard let current, let at = context.firstIndex(where: { $0.id == current.id }) else { return }
        let target = max(0, at - 20) + index
        guard context.indices.contains(target) else { return }
        start(context[target], context: context)
    }

    /// Sona Connect : reprend ici une lecture venue d'un autre appareil.
    func playTransferred(queue: [Track], index: Int, position: Double, name: String?) {
        guard queue.indices.contains(index) else { return }
        endStation()
        resetQueueState(name: name)
        pendingSeekSeconds = position > 1 ? position : nil
        start(queue[index], context: queue)
    }

    func pause() {
        if mixTask != nil { promoteMix() }
        player?.pause()
    }

    func resume() {
        if startRestored() { return }
        guard player != nil else { return }
        try? AVAudioSession.sharedInstance().setActive(true)
        playAfterPause()
    }

    /// Pause assez longue pour que la connexion au flux soit morte (le serveur a pu
    /// renouveler l'adresse du titre entre-temps) : à la reprise, un nouvel item
    /// repart d'une connexion neuve, au même endroit, au lieu de tomber sur
    /// « titre introuvable ».
    private static let stalePause: TimeInterval = 150
    private var pausedSince: Date?

    private func playAfterPause() {
        if let since = pausedSince, Date().timeIntervalSince(since) > Self.stalePause { refreshStreamAfterPause() }
        player?.play()
    }

    private func refreshStreamAfterPause() {
        guard player != nil, let current, !isMixing, stemsItem == nil,
              DownloadManager.shared.localURL(for: current) == nil,
              let request = try? APIClient.shared.streamRequest(source: current.source, id: current.sourceId) else { return }
        pausedSince = nil
        let item = AVPlayerItem(asset: AVURLAsset(url: request.url, options: ["AVURLAssetHTTPHeaderFieldsKey": request.headers]))
        // Même position, sans micro-lecture : `hardSwap` relit la position du lecteur.
        hardSwap(to: item, track: current)
    }

    /// Relance le titre en cours depuis le début, en redemandant le flux au
    /// serveur (après « Mauvaise version ? »).
    func reloadCurrent() {
        guard let current else { return }
        start(current, context: context)
    }

    // MARK: AutoMix

    /// Durée de l'enchaînement sans analyse (secondes avant la fin du titre).
    private let mixLength: Double = 8
    private var mixIncoming: AVPlayer?
    private var mixIncomingTrack: Track?
    private var mixTask: Task<Void, Never>?
    private var mixRate: Float = 1
    private var isFadingIn = false
    private var bpmCache: [String: Double] = [:]
    /// Enchaînement calculé pour le titre suivant (grille de temps, durée, vitesse).
    private var mixPlan: MixPlan?
    /// Quelles analyses existaient quand le plan a été fait : une qui arrive après coup
    /// fait refaire le plan, tant qu'il reste du temps pour préparer le suivant.
    private var mixPlanSignature = ""
    /// Position où B est placé et mis en tampon (son entrée) ; `mixEntryReady` : c'est fait,
    /// B peut démarrer à l'instant voulu sans rien attendre du réseau.
    private var mixEntryStart: Double?
    private var mixEntryReady = false
    private var mixEntryTask: Task<Void, Never>?
    /// Couple (A > B) dont l'enchaînement a échoué : pas de nouvel essai, A joue jusqu'au bout.
    private var mixAbandoned: String?
    /// Réglages d'effets du titre en cours (qui sort) et du suivant (qui entre).
    private var mixControl: MixControl?
    private var mixIncomingControl: MixControl?
    /// Le suivant est lancé ce nombre de secondes avant le début du fondu : le temps de
    /// régler son départ à l'instant exact, mais sans rien de lourd à faire à ce moment-là.
    private static let mixLead: Double = 2
    /// Un enchaînement est en cours (affiché dans le lecteur).
    @Published private(set) var isMixing = false
    /// Tempo de B calé sur A pendant l'enchaînement (1 = inchangé).
    @Published private(set) var mixTempoRatio: Double = 1
    /// Façon d'enchaîner en cours (affichée dans le lecteur).
    @Published private(set) var mixStyle: MixStyle = .plain
    /// Échange des basses pendant les enchaînements calés : réglage de l'AutoMix.
    @Published var mixEffects: Bool = (UserDefaults.standard.object(forKey: "encre.mixEffects") as? Bool) ?? true {
        didSet { UserDefaults.standard.set(mixEffects, forKey: "encre.mixEffects") }
    }

    /// Tempo : celui mesuré dans l'audio d'abord, sinon celui de la fiche Deezer.
    private func bpm(of track: Track) -> Double? { analysis(of: track)?.bpm ?? track.bpm ?? bpmCache[track.id] }

    /// Analyses audio (serveur) : sonie, début, outro, fin, tempo, grille, tonalité.
    private var analysisCache: [String: TrackAnalysis] = [:]
    private var analysisRequested: [String: Date] = [:]
    /// Sonie visée (LUFS) : les titres plus forts sont baissés d'autant,
    /// tous sonnent pareil d'un titre à l'autre.
    private let targetLoudness = -10.0

    private func analysis(of track: Track?) -> TrackAnalysis? {
        track.flatMap { analysisCache[$0.id] }
    }

    /// Demandée au plus toutes les 30 s par titre (elle est calculée par le
    /// serveur une fois le fichier en cache).
    private func fetchAnalysis(_ track: Track) {
        // Une analyse d'avant le tempo, la tonalité ou la grille de fin est redemandée : le serveur la refait.
        if let known = analysisCache[track.id], known.bpm != nil, known.outBeatOffset != nil { return }
        if let last = analysisRequested[track.id], Date().timeIntervalSince(last) < 30 { return }
        analysisRequested[track.id] = Date()
        Task { [weak self] in
            guard let found = await APIClient.shared.analysis(source: track.source, id: track.sourceId) else { return }
            guard let self else { return }
            self.analysisCache[track.id] = found
            // Titre en cours : volume égalisé dès que l'analyse arrive.
            if self.levelsVolume, self.current?.id == track.id, self.mixTask == nil, !self.isFadingIn,
               let player = self.player, player.volume > 0.99 {
                player.volume = self.gain(for: track)
            }
        }
    }

    /// Volume qui ramène le titre à la sonie visée (jamais au-dessus de 1).
    private func gain(for track: Track?) -> Float {
        guard levelsVolume, let loudness = analysis(of: track)?.loudness else { return 1 }
        return Float(min(1, pow(10, (targetLoudness - loudness) / 20)))
    }

    /// Tempo inconnu : demandé une fois (fiche complète, en cache serveur).
    private func fetchBPM(_ track: Track) {
        guard bpm(of: track) == nil, track.source == "deezer" else { return }
        Task { [weak self] in
            if let full = try? await APIClient.shared.track(source: track.source, id: track.sourceId), let value = full.bpm {
                self?.bpmCache[track.id] = value
            }
        }
    }

    /// Enchaînement de A vers B : mesures, tempo, tonalités (voir `MixPlanner`).
    /// `forcePlain` : repli en simple fondu, quand le suivant n'était pas prêt à temps.
    private func makePlan(next: Track, position: Double, end: Double, baseStart: Double, forcePlain: Bool = false) -> MixPlan {
        // Rien ne lie les deux titres s'ils ne sont pas du même album : fondu plus long.
        let sameAlbum = current?.album != nil && current?.album == next.album
        return MixPlanner.plan(MixInputs(
            aEnd: end, aBase: baseStart, position: position,
            a: analysis(of: current), aBPM: current.flatMap { $0.bpm ?? bpmCache[$0.id] },
            b: analysis(of: next), bBPM: next.bpm ?? bpmCache[next.id],
            fixedLength: fadeSeconds > 0 ? fadeSeconds : nil,
            effects: mixEffects && !singAlong,
            albumBreak: !sameAlbum,
            forcePlain: forcePlain,
            lead: forcePlain ? 1.6 : 3
        ))
    }

    /// À chaque tic de lecture quand l'AutoMix est actif. Le suivant (B) est chargé
    /// une quarantaine de secondes avant, placé sur son entrée et mis en tampon ; le plan
    /// d'enchaînement est calculé dès que les analyses sont là ; B part à l'instant exact
    /// où A atteint son premier temps de mesure, et A ne baisse que si B joue vraiment.
    /// Sans analyse, repli sur l'outro repérée par le serveur, sinon `mixLength` secondes
    /// avant la fin. Si l'enchaînement ne peut pas partir, A joue jusqu'au bout à plein
    /// volume : jamais de creux de silence.
    private func autoMixTick(position: Double, duration: Double) {
        let info = analysis(of: current)
        // Fin réelle (silence final ignoré) et moment où le titre retombe.
        let end = min(info?.end ?? duration, duration)
        // Pas plus de 16 s avant la fin : on coupe l'outro, pas le morceau.
        let baseStart = fadeSeconds > 0
            ? end - fadeSeconds
            : info.map { max($0.mixOut, $0.end - 16, $0.start) } ?? (duration - mixLength)
        let canMix = !followsParty && repeatMode != .one && !sleepStopsAfterCurrent
        if canMix, let next = upNext.first, position < end {
            let pair = "\(current?.id ?? "")>\(next.id)"
            if mixIncoming != nil, mixIncomingTrack?.id != next.id, mixTask == nil { cancelMix() }
            if position < baseStart - 50, mixIncoming != nil, mixTask == nil {
                cancelMix()  // retour en arrière dans A
            } else if position >= baseStart - 45 {
                fetchAnalysis(next)
                if let current { fetchAnalysis(current) }
            }
            if mixAbandoned != pair, position >= baseStart - 40, mixTask == nil { prepareMix(next: next) }
            if mixTask == nil, mixIncoming != nil {
                driveMix(next: next, position: position, end: end, baseStart: baseStart)
            }
        }
        guard mixTask == nil else { return }
        let remaining = end - position
        let base = gain(for: current)
        if remaining > 0 && remaining < 4 && upNext.isEmpty && repeatMode == .off {
            // Dernier titre de la liste : il s'éteint doucement au lieu de s'arrêter net.
            player?.volume = base * Float(max(0.05, remaining / 4))
        } else if remaining >= 4 && position > 2, let player, abs(player.volume - base) > 0.01, !isFadingIn {
            player.volume = base  // retour en arrière après la fin du titre
        }
    }

    /// Fait et applique le plan quand il est temps, puis lance l'enchaînement.
    private func driveMix(next: Track, position: Double, end: Double, baseStart: Double) {
        let analysisA = analysis(of: current), analysisB = analysis(of: next)
        let signature = "\(analysisA != nil)\(analysisB != nil)\(analysisA?.outDownbeat != nil)"
        if let plan = mixPlan {
            if signature != mixPlanSignature, position < plan.aStart - 6 {
                installPlan(makePlan(next: next, position: position, end: end, baseStart: baseStart), signature: signature)
            }
        } else if (analysisA != nil && analysisB != nil) || position >= baseStart - 12 {
            installPlan(makePlan(next: next, position: position, end: end, baseStart: baseStart), signature: signature)
        }
        guard let plan = mixPlan, isPlaying, end - position > 0.5, position >= plan.aStart - Self.mixLead else { return }
        // Trop tard pour tenir le plan : simple fondu un peu plus loin, sans refaire l'entrée de B si elle est la même.
        if position > plan.aStart - 0.4 {
            installPlan(makePlan(next: next, position: position, end: end, baseStart: baseStart, forcePlain: true), signature: signature)
            return
        }
        // B n'est pas encore en place : on attend (A joue à plein volume), le plan glisse si besoin.
        guard mixEntryReady, let entry = mixEntryStart, abs(entry - plan.bStart) < 0.001 else { return }
        beginMix(plan: plan, end: end)
    }

    private func installPlan(_ plan: MixPlan, signature: String) {
        mixPlan = plan
        mixPlanSignature = signature
        prepareEntry(bStart: plan.bStart, rate: plan.rate)
    }

    private func prepareMix(next: Track) {
        guard mixIncoming == nil else { return }
        let asset: AVURLAsset
        if let local = DownloadManager.shared.localURL(for: next) {
            asset = AVURLAsset(url: local)
        } else if let request = try? APIClient.shared.streamRequest(source: next.source, id: next.sourceId) {
            asset = AVURLAsset(url: request.url, options: ["AVURLAssetHTTPHeaderFieldsKey": request.headers])
        } else {
            return
        }
        let item = AVPlayerItem(asset: asset)
        // Changer la vitesse sans changer la hauteur (pas d'effet « chipmunk ») : le mode
        // « spectral » est celui qui garde la musique propre (le « temporel » est fait pour la voix).
        item.audioTimePitchAlgorithm = .spectral
        let incoming = AVPlayer(playerItem: item)
        incoming.volume = 0
        // Départ à un instant précis (`setRate(_:time:atHostTime:)`) : pas d'attente « intelligente ».
        incoming.automaticallyWaitsToMinimizeStalling = false
        mixIncoming = incoming
        mixIncomingTrack = next
        mixIncomingControl = prepareItem(item, mixControl: true)
        // B se place sur le début réel du son et se met en tampon dès maintenant ; le plan
        // le replacera sur son premier temps de mesure, tout près, quelques secondes plus tard.
        mixEntryStart = nil
        prepareEntry(bStart: analysis(of: next)?.start ?? 0, rate: 1)
    }

    /// Place B sur `bStart` (placement exact) et le met en tampon à la vitesse voulue. Fait tôt,
    /// bien avant le fondu : au moment du départ, ni déplacement ni attente du réseau, ce qui
    /// décalait B (et laissait un trou) quand il fallait s'en occuper dans les dernières secondes.
    private func prepareEntry(bStart: Double, rate: Float) {
        guard let incoming = mixIncoming, let item = incoming.currentItem else { return }
        if let known = mixEntryStart, abs(known - bStart) < 0.001 { return }
        mixEntryStart = bStart
        mixEntryReady = false
        mixEntryTask?.cancel()
        let target = CMTime(seconds: bStart, preferredTimescale: 600)
        mixEntryTask = Task { [weak self, weak incoming] in
            guard await Self.waitUntilReady(item, timeout: 40), let incoming else { return }
            for _ in 0..<3 {
                guard !Task.isCancelled else { return }
                _ = await incoming.seek(to: target, toleranceBefore: .zero, toleranceAfter: .zero)
                guard !Task.isCancelled else { return }
                if await incoming.preroll(atRate: rate) { break }
                try? await Task.sleep(for: .milliseconds(400))
            }
            guard !Task.isCancelled, let self, self.mixIncoming === incoming, self.mixEntryStart == bStart else { return }
            self.mixEntryReady = true
        }
    }

    /// A descend, B monte (puissance constante), B accéléré ou ralenti pour tomber sur le
    /// tempo de A et lancé sur son premier temps à l'instant où A atteint le sien. La
    /// progression du fondu suit le plus lent des deux titres : si B tarde ou rame, A reste
    /// à plein volume — jamais de creux. Si B ne démarre pas du tout, l'enchaînement est
    /// abandonné et A joue jusqu'au bout.
    private func beginMix(plan: MixPlan, end: Double) {
        guard let outgoing = player, let incoming = mixIncoming, let next = mixIncomingTrack, let current,
              incoming.currentItem?.status == .readyToPlay else { return }
        let gainA = gain(for: current)
        let gainB = gain(for: next)
        let controlA = mixControl
        let controlB = mixIncomingControl
        // Échange des basses seulement si les deux titres passent par le traitement audio.
        let fx = plan.bassSwap && controlA?.isAttached == true && controlB?.isAttached == true
        let pair = "\(current.id)>\(next.id)"
        mixRate = plan.rate
        mixTempoRatio = Double(plan.rate)
        mixStyle = plan.style
        isMixing = true
        let bStart = CMTime(seconds: plan.bStart, preferredTimescale: 600)
        mixTask = Task { [weak self] in
            // B part exactement quand A atteint son premier temps de mesure (B est déjà en place).
            let now = outgoing.currentTime().seconds
            let wait = (plan.aStart - now) / Double(max(0.1, outgoing.rate))
            var aStart = plan.aStart
            if wait > 0.05 {
                let host = CMClockGetTime(CMClockGetHostTimeClock()) + CMTime(seconds: wait, preferredTimescale: 1_000_000_000)
                incoming.setRate(plan.rate, time: bStart, atHostTime: host)
            } else {
                aStart = now
                incoming.playImmediately(atRate: plan.rate)
            }
            while !Task.isCancelled {
                let position = outgoing.currentTime().seconds
                let bPosition = incoming.currentTime().seconds
                // B joue-t-il vraiment ? (sa position a quitté son point d'entrée)
                let bRunning = bPosition > plan.bStart + 0.02
                if !bRunning && position > aStart + 1.5 {
                    // B n'a pas démarré : A reste seul, on n'insiste pas.
                    outgoing.volume = gainA
                    self?.mixAbandoned = pair
                    self?.cancelMix()
                    return
                }
                let tA = (position - aStart) / plan.length
                let tB = (bPosition - plan.bStart) / (plan.length * Double(plan.rate))
                let t = bRunning ? max(0, min(tA, tB)) : 0
                let frame = MixAutomation.frame(plan: plan, t: t, gainA: gainA, gainB: gainB, fx: fx)
                outgoing.volume = frame.volumeA
                incoming.volume = frame.volumeB
                if fx {
                    controlA?.apply(frame.fxA)
                    controlB?.apply(frame.fxB)
                }
                if t >= 1 || position >= end { break }
                try? await Task.sleep(for: .milliseconds(20))
            }
            guard !Task.isCancelled else { return }
            self?.promoteMix()
        }
    }

    /// Fin de l'enchaînement : B devient le titre en cours (file, écran
    /// verrouillé, écoutes, tout suit), puis revient doucement à sa vitesse.
    private func promoteMix() {
        guard let incoming = mixIncoming, let next = mixIncomingTrack else { return }
        if let previous = current, previous.id != next.id { remember(previous) }
        let promotedControl = mixIncomingControl
        mixTask?.cancel()
        mixTask = nil
        mixEntryTask?.cancel()
        mixEntryTask = nil
        mixEntryReady = false
        mixEntryStart = nil
        mixIncoming = nil
        mixIncomingTrack = nil
        mixIncomingControl = nil
        mixPlan = nil
        isMixing = false
        mixStyle = .plain
        // Le filtre n'a plus lieu d'être sur B : il est déjà ouvert.
        promotedControl?.reset()
        // Retour à l'attente normale des données (coupée pour le départ à l'heure précise).
        incoming.automaticallyWaitsToMinimizeStalling = true
        teardown()
        mixControl = promotedControl
        current = next
        if refill != nil && upNext.count < 3 {
            Task { await self.topUpStation() }
        } else if refill == nil && autoplayEnabled && upNext.count < 2 {
            requestAutoplay()
        }
        errorMessage = nil
        updateNowPlayingInfo(for: next)
        fetchArtwork(for: next)
        recoveryAttempts = 0
        beginPlayback(next, prepared: incoming)
        fetchBPM(next)
        let rate = mixRate
        mixRate = 1
        guard rate != 1 else { mixTempoRatio = 1; return }
        // B revient à sa vitesse en 10 s, par petits pas (0,1 % ou moins) et en douceur au début
        // et à la fin : un saut de vitesse s'entendrait.
        Task { [weak self, weak incoming] in
            let steps = 50
            for step in 1...steps {
                try? await Task.sleep(for: .milliseconds(200))
                guard let self, let incoming, self.player === incoming, incoming.timeControlStatus == .playing else {
                    self?.mixTempoRatio = 1
                    return
                }
                let progress = Float(step) / Float(steps)
                let eased = progress * progress * (3 - 2 * progress)
                incoming.rate = rate + (1 - rate) * eased
            }
            self?.mixTempoRatio = 1
        }
    }

    private func cancelMix() {
        mixTask?.cancel()
        mixTask = nil
        mixEntryTask?.cancel()
        mixEntryTask = nil
        mixEntryReady = false
        mixEntryStart = nil
        mixIncoming?.pause()
        mixIncoming = nil
        mixIncomingTrack = nil
        mixIncomingControl?.reset()
        mixIncomingControl = nil
        mixControl?.reset()
        mixPlan = nil
        mixStyle = .plain
        if isMixing { isMixing = false }
    }

    // MARK: Fin du titre

    private func handleTrackEnd() {
        if mixTask != nil {
            // Fin de A pendant l'enchaînement : B prend la main.
            promoteMix()
            return
        }
        guard !endHandled, player != nil else { return }
        endHandled = true
        stallTask?.cancel()
        // AutoMix : le suivant est déjà chargé, en place et en tampon, mais l'enchaînement n'a
        // pas pu partir — il démarre à l'instant, sans rechargement ni silence. Pas en place :
        // on recharge normalement (démarrer au mauvais endroit serait pire).
        if crossfadeEnabled, let incoming = mixIncoming, let next = mixIncomingTrack, next.id == upNext.first?.id,
           !followsParty, repeatMode != .one, !sleepStopsAfterCurrent,
           mixEntryReady, incoming.currentItem?.status == .readyToPlay {
            mixRate = 1
            incoming.volume = gain(for: next)
            incoming.playImmediately(atRate: 1)
            promoteMix()
            return
        }
        advance(by: 1, automatic: true)
    }

    /// Lecteur qui attend des données dans les toutes dernières secondes du
    /// titre : le flux est sans doute fini sans l'avoir dit. S'il n'a pas
    /// repris 3 s plus tard, on passe au suivant.
    private func watchForStallAtEnd(_ track: Track) {
        guard let duration = referenceDuration(), positionSeconds >= duration - 4 else { return }
        stallTask?.cancel()
        stallTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(3))
            guard let self, !Task.isCancelled, self.current?.id == track.id,
                  self.player?.timeControlStatus != .playing else { return }
            self.handleTrackEnd()
        }
    }

    // MARK: Amis : en pause, plus « en train d'écouter »

    /// Pause qui dure (5 s : pas pour un simple saut dans le titre) : les
    /// amis ne voient plus le titre comme en cours d'écoute.
    private func presencePaused() {
        guard presenceShared else { return }
        presenceStopTask?.cancel()
        presenceStopTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(5))
            guard let self, !Task.isCancelled, !self.isPlaying else { return }
            self.presenceShared = false
            try? await APIClient.shared.stopNowPlaying()
        }
    }

    private func presenceResumed() {
        presenceStopTask?.cancel()
        guard !presenceShared, let current else { return }
        presenceShared = true
        let position = positionSeconds
        Task { try? await APIClient.shared.nowPlaying(current, position: position) }
    }

    // MARK: Lire ensuite / Lire après

    /// Juste après le titre en cours.
    func playNext(_ tracks: [Track]) {
        guard let index = currentIndex else {
            if let first = tracks.first { play(first, context: tracks) }
            return
        }
        let fresh = PlayerManager.withoutDuplicates(tracks, excluding: Set([current?.id].compactMap { $0 }))
        takeOut(fresh)
        let at = (context.firstIndex { $0.id == current?.id } ?? index) + 1
        context.insert(contentsOf: fresh, at: at)
        if let start = autoplayStart { autoplayStart = start + fresh.count }
        nextPrepared = false
        ListenAhead.shared.announce(Array(fresh.prefix(2)))
    }

    /// Retire ces titres de la liste avant de les replacer : un titre n'y figure jamais deux fois.
    private func takeOut(_ tracks: [Track]) {
        let ids = Set(tracks.map(\.id))
        if let start = autoplayStart {
            autoplayStart = start - context.prefix(start).filter { ids.contains($0.id) }.count
        }
        context.removeAll { ids.contains($0.id) }
    }

    /// À la fin de « Poursuivre la lecture » (avant les titres ajoutés par
    /// la lecture automatique).
    func playLater(_ tracks: [Track]) {
        guard currentIndex != nil else {
            if let first = tracks.first { play(first, context: tracks) }
            return
        }
        let queued = Set(upNext.map(\.id) + [current?.id].compactMap { $0 })
        let fresh = PlayerManager.withoutDuplicates(tracks, excluding: queued)
        takeOut(fresh)
        let at = min(autoplayStart ?? context.count, context.count)
        context.insert(contentsOf: fresh, at: at)
        if autoplayStart != nil { autoplayStart = at + fresh.count }
    }

    // MARK: Minuteur de sommeil

    /// Minuteur intelligent : à l'heure dite, le titre en cours se termine
    /// (en fondu) plutôt que d'être coupé net ; « fin de l'album » s'arrête
    /// au dernier titre de l'album en cours.
    enum SleepTimer: Equatable {
        case minutes(Int)
        case endOfTrack
        case endOfAlbum
    }

    /// Le minuteur arrêtera la musique à la fin du titre en cours.
    private var sleepStopsAfterCurrent: Bool {
        switch sleepTimer {
        case .endOfTrack: return true
        case .endOfAlbum: return !nextIsSameAlbum
        default: return false
        }
    }

    /// Le titre suivant est-il du même album que celui en cours ?
    private var nextIsSameAlbum: Bool {
        guard let current, let next = upNext.first else { return false }
        if let a = current.albumSourceId, let b = next.albumSourceId { return a == b }
        guard let a = current.album, let b = next.album else { return false }
        return a.caseInsensitiveCompare(b) == .orderedSame && current.artist == next.artist
    }

    /// Fondu de sortie sur les 20 dernières secondes du titre où le minuteur arrête la musique.
    private func sleepFadeTick(position: Double, duration: Double) {
        guard sleepStopsAfterCurrent, mixTask == nil, let player else { return }
        let remaining = duration - position
        guard remaining > 0, remaining < 20 else { return }
        player.volume = gain(for: current) * Float(max(0.03, remaining / 20))
    }

    @Published private(set) var sleepTimer: SleepTimer?
    /// Heure d'arrêt, pour le compte à rebours affiché.
    @Published private(set) var sleepDeadline: Date?

    func setSleepTimer(_ timer: SleepTimer?) {
        sleepTask?.cancel()
        sleepTask = nil
        sleepTimer = timer
        sleepDeadline = nil
        guard case .minutes(let minutes) = timer else { return }
        let deadline = Date().addingTimeInterval(TimeInterval(minutes * 60))
        sleepDeadline = deadline
        sleepTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(minutes * 60))
            guard let self, !Task.isCancelled else { return }
            // Heure atteinte en plein titre : on le laisse finir (en fondu)
            // s'il reste moins de 6 min, sinon fondu tout de suite.
            let remaining = self.durationSeconds - self.positionSeconds
            if self.isPlaying, self.durationSeconds > 0, remaining > 2, remaining < 360 {
                self.sleepTimer = .endOfTrack
                self.sleepDeadline = nil
            } else {
                await self.fadeOutAndPause()
            }
        }
    }

    /// Baisse le son en 5 s puis met en pause (l'arrêt net réveille).
    private func fadeOutAndPause() async {
        sleepTimer = nil
        sleepDeadline = nil
        guard let player else { return }
        let base = gain(for: current)
        for step in stride(from: 10, through: 0, by: -1) {
            // Minuteur annulé ou changé pendant le fondu : le son revient, la musique continue.
            if Task.isCancelled {
                player.volume = base
                return
            }
            player.volume = base * Float(step) / 10
            try? await Task.sleep(for: .milliseconds(500))
        }
        player.pause()
        player.volume = base
    }

    // MARK: File d'attente (façon Musique)

    enum RepeatMode { case off, all, one }

    @Published private(set) var shuffleEnabled = false
    @Published private(set) var repeatMode: RepeatMode = .off
    /// ∞ : quand la liste se termine, des titres similaires (le « mix » de
    /// l'artiste) s'enchaînent tout seuls.
    @Published private(set) var autoplayEnabled = UserDefaults.standard.object(forKey: "encre.autoplay") as? Bool ?? true
    /// AutoMix : les titres s'enchaînent en se superposant (fondu à puissance
    /// constante, tempo calé si possible), voir « AutoMix » plus bas.
    @Published private(set) var crossfadeEnabled = UserDefaults.standard.bool(forKey: "encre.crossfade")
    /// D'où vient la lecture (« De Nuance ») — l'album, l'artiste, la radio...
    @Published private(set) var contextName: String?
    /// Indice, dans `context`, du premier titre ajouté par la lecture
    /// automatique (après la liste d'origine).
    @Published private var autoplayStart: Int?
    private var unshuffledContext: [Track]?
    private var autoplayTask: Task<Void, Never>?

    private var currentIndex: Int? {
        guard let current else { return nil }
        return context.firstIndex(where: { $0.id == current.id })
    }

    /// « Poursuivre la lecture » : la suite de la liste d'origine.
    var queuedNext: [Track] {
        guard let index = currentIndex else { return [] }
        let end = max(index + 1, min(autoplayStart ?? context.count, context.count))
        return Array(context[(index + 1)..<end])
    }

    /// « Lecture automatique » : les titres similaires ajoutés ensuite.
    var autoplayNext: [Track] {
        guard let index = currentIndex, let start = autoplayStart else { return [] }
        let from = max(index + 1, start)
        return from < context.count ? Array(context[from...]) : []
    }

    func toggleShuffle() {
        guard !onStation, let index = currentIndex else { return }
        let end = autoplayStart ?? context.count
        if shuffleEnabled {
            if let original = unshuffledContext {
                let known = Set(original.map(\.id))
                let kept = Set(context.map(\.id))
                // Un titre retiré de la file pendant l'aléatoire ne revient pas.
                context = original.filter { kept.contains($0.id) } + context.filter { !known.contains($0.id) }
            }
            unshuffledContext = nil
            shuffleEnabled = false
        } else {
            unshuffledContext = context
            if index + 1 < end {
                context.replaceSubrange((index + 1)..<end, with: context[(index + 1)..<end].shuffled())
            }
            shuffleEnabled = true
        }
    }

    func cycleRepeat() {
        if onStation { return }
        switch repeatMode {
        case .off: repeatMode = .all
        case .all: repeatMode = .one
        case .one: repeatMode = .off
        }
    }

    func toggleAutoplay() {
        autoplayEnabled.toggle()
        UserDefaults.standard.set(autoplayEnabled, forKey: "encre.autoplay")
        if autoplayEnabled {
            if upNext.count < 2 { requestAutoplay() }
        } else {
            autoplayTask?.cancel()
            autoplayTask = nil
            if let start = autoplayStart {
                let keepEnd = max(start, (currentIndex ?? -1) + 1)
                if keepEnd < context.count { context.removeSubrange(keepEnd..<context.count) }
                autoplayStart = nil
            }
        }
    }

    func toggleCrossfade() {
        crossfadeEnabled.toggle()
        UserDefaults.standard.set(crossfadeEnabled, forKey: "encre.crossfade")
        if !crossfadeEnabled { player?.volume = gain(for: current) }
    }

    /// Volume égalisé : tous les titres au même niveau sonore (la sonie
    /// mesurée par le serveur), même sans AutoMix.
    @Published private(set) var normalizeEnabled = UserDefaults.standard.bool(forKey: "encre.normalize")

    func toggleNormalize() {
        normalizeEnabled.toggle()
        UserDefaults.standard.set(normalizeEnabled, forKey: "encre.normalize")
        if let current { fetchAnalysis(current) }
        if mixTask == nil, !isFadingIn { player?.volume = gain(for: current) }
    }

    /// AutoMix égalise toujours ; sinon, selon le réglage « Volume égalisé ».
    private var levelsVolume: Bool { crossfadeEnabled || normalizeEnabled }

    /// Durée du fondu de l'AutoMix, en secondes (0 : automatique, d'après
    /// l'outro et le tempo du titre).
    @Published var fadeSeconds: Double = UserDefaults.standard.double(forKey: "encre.fadeSeconds") {
        didSet { UserDefaults.standard.set(fadeSeconds, forKey: "encre.fadeSeconds") }
    }

    /// Réordonne « Poursuivre la lecture » (glisser-déposer dans la file).
    func moveQueued(from source: IndexSet, to destination: Int) {
        guard let index = currentIndex else { return }
        let end = min(autoplayStart ?? context.count, context.count)
        guard index + 1 < end else { return }
        var queued = Array(context[(index + 1)..<end])
        queued.move(fromOffsets: source, toOffset: destination)
        context.replaceSubrange((index + 1)..<end, with: queued)
    }

    func removeFromQueue(_ track: Track) {
        guard let current = currentIndex,
              let index = context.indices.first(where: { $0 > current && context[$0].id == track.id }) else { return }
        context.remove(at: index)
        if let start = autoplayStart, index < start { autoplayStart = start - 1 }
    }

    /// Ajoute le « mix » de l'artiste en cours à la fin de la file.
    private func requestAutoplay() {
        guard autoplayTask == nil, refill == nil, repeatMode != .all, autoplayEnabled, !followsParty,
              let seed = current, let artistId = seed.artistSourceId else { return }
        let generation = contextGeneration
        autoplayTask = Task { [weak self] in
            let tracks = (try? await APIClient.shared.artistRadio(source: seed.source, id: artistId)) ?? []
            guard let self else { return }
            defer { if self.contextGeneration == generation { self.autoplayTask = nil } }
            guard !Task.isCancelled, self.contextGeneration == generation, self.autoplayEnabled else { return }
            let fresh = PlayerManager.withoutDuplicates(tracks, excluding: Set(self.context.map(\.id)))
            guard !fresh.isEmpty else { return }
            if self.autoplayStart == nil { self.autoplayStart = self.context.count }
            self.context.append(contentsOf: fresh)
        }
    }

    /// `@Published` : une station qui se recharge allonge la liste en cours
    /// de lecture, et "À suivre" doit le refléter sans attendre le morceau
    /// suivant.
    @Published private var context: [Track] = []
    /// Station en cours (radio thématique ou d'artiste) : rappelée pour
    /// allonger `context` quand il ne reste presque plus rien à suivre — la
    /// radio ne s'arrête jamais. `nil` pour un album, une liste... finis.
    private var refill: (() async throws -> [Track])?
    /// Une radio est en cours : la file se renouvelle toute seule.
    var isStation: Bool { refill != nil }
    private var refillTask: Task<Void, Never>?
    /// Incrémenté à chaque nouveau contexte : un rechargement de station
    /// terminé après que l'utilisateur a lancé autre chose ne doit pas
    /// ajouter ses morceaux à la nouvelle liste.
    private var contextGeneration = 0
    private var player: AVPlayer?
    private var timeObserver: Any?
    private var endObserver: NSObjectProtocol?
    private var failedEndObserver: NSObjectProtocol?
    private var stallTask: Task<Void, Never>?
    /// Fin du titre déjà traitée (passage au suivant lancé) : plusieurs
    /// signaux peuvent l'annoncer, un seul doit compter.
    private var endHandled = false
    private var statusObserver: NSKeyValueObservation?
    private var timeControlObserver: NSKeyValueObservation?
    private var interruptionObserver: NSObjectProtocol?
    private var routeChangeObserver: NSObjectProtocol?
    private var coverTask: Task<Void, Never>?
    private var loadTimeoutTask: Task<Void, Never>?
    private var prepareTask: Task<Void, Never>?
    private var recoveryAttempts = 0
    private var prefetchTask: Task<Void, Never>?
    private var nextPrepared = false
    /// Titre suivant déjà chargé dans son propre lecteur, à l'arrêt : l'enchaînement est immédiat.
    private struct Preloaded {
        let trackId: String
        let quality: String
        let version: String?
        let player: AVPlayer
        let item: AVPlayerItem
    }
    private var preloaded: Preloaded?
    private var kickTask: Task<Void, Never>?
    /// Temps réellement écouté du morceau en cours (les sauts ne comptent
    /// pas) : décide s'il devient une écoute des stats (voir `Scrobbler`).
    private var listenedSeconds: Double = 0
    private var lastTick: Double?
    private var listenStartedAt: Date?
    /// L'écoute en cours a déjà été enregistrée (dès la moitié du titre).
    private var scrobbled = false
    private var nowPlayingArtwork: MPMediaItemArtwork?
    private var animatedArtwork: (key: String, entries: [String: Any])?
    private var animatedTask: Task<Void, Never>?
    /// Avancée vers le seuil où l'écoute compte (moitié du titre ou 4 min),
    /// de 0 à 1, et écoute déjà comptée : affichées en direct dans Stats.
    private(set) var scrobbleProgress: Double {
        get { clock.scrobbleProgress }
        set { if clock.scrobbleProgress != newValue { clock.scrobbleProgress = newValue } }
    }
    @Published private(set) var didScrobble = false
    /// « En train d'écouter » annoncé aux amis pour le titre en cours.
    private var presenceShared = false
    private var presenceStopTask: Task<Void, Never>?
    private var sleepTask: Task<Void, Never>?

    private init() {
        configureAudioSession()
        configureRemoteCommands()
    }

    // MARK: - Session audio & Centre de contrôle

    /// Catégorie `.playback` : seule catégorie qui (1) ignore le bouton
    /// silence — sans ça, un morceau lancé silencieux passe facilement pour
    /// "qui ne se lance pas" — et (2) autorise la lecture en fond une fois
    /// `UIBackgroundModes: [audio]` déclaré dans `project.yml`.
    private func configureAudioSession() {
        let session = AVAudioSession.sharedInstance()
        try? session.setCategory(.playback, mode: .default)

        interruptionObserver = NotificationCenter.default.addObserver(
            forName: AVAudioSession.interruptionNotification, object: session, queue: .main
        ) { [weak self] notification in
            Task { @MainActor in self?.handleInterruption(notification) }
        }
        // Écouteurs débranchés / sortie audio changée pendant la lecture :
        // convention système (Musique, Podcasts...) — on met en pause plutôt
        // que de continuer à jouer bruyamment sur le haut-parleur.
        routeChangeObserver = NotificationCenter.default.addObserver(
            forName: AVAudioSession.routeChangeNotification, object: session, queue: .main
        ) { [weak self] notification in
            Task { @MainActor in self?.handleRouteChange(notification) }
        }
    }

    private func handleInterruption(_ notification: Notification) {
        guard let info = notification.userInfo,
              let typeValue = info[AVAudioSessionInterruptionTypeKey] as? UInt,
              let type = AVAudioSession.InterruptionType(rawValue: typeValue) else { return }
        switch type {
        case .began:
            resumeAfterInterruption = isPlaying
            pause()  // coupe aussi le titre qui entre pendant un AutoMix
            isPlaying = false
        case .ended:
            guard let optionsValue = info[AVAudioSessionInterruptionOptionKey] as? UInt else { return }
            // En pause avant l'appel : on le reste, même si iOS propose de reprendre.
            if resumeAfterInterruption, AVAudioSession.InterruptionOptions(rawValue: optionsValue).contains(.shouldResume) {
                playAfterPause()
                isPlaying = true
            }
        @unknown default:
            break
        }
    }

    private func handleRouteChange(_ notification: Notification) {
        guard let info = notification.userInfo,
              let reasonValue = info[AVAudioSessionRouteChangeReasonKey] as? UInt,
              let reason = AVAudioSession.RouteChangeReason(rawValue: reasonValue) else { return }
        switch reason {
        case .oldDeviceUnavailable:
            if isPlaying { pausedByRouteAt = Date() }
            pause()  // sinon, pendant un AutoMix, le titre qui entre partait sur le haut-parleur
            isPlaying = false
        case .newDeviceAvailable:
            // Écouteurs remis : reprise si c'est eux qui avaient coupé la lecture.
            let headphones: Set<AVAudioSession.Port> = [.headphones, .bluetoothA2DP, .bluetoothLE, .bluetoothHFP]
            let onHeadphones = AVAudioSession.sharedInstance().currentRoute.outputs.contains { headphones.contains($0.portType) }
            if onHeadphones, let pausedAt = pausedByRouteAt, Date().timeIntervalSince(pausedAt) < 15 * 60,
               UserDefaults.standard.object(forKey: "encre.autoResume") as? Bool ?? true {
                pausedByRouteAt = nil
                resume()
            }
        default:
            break
        }
    }

    /// Play/pause/suivant/précédent depuis l'écran verrouillé, le Centre de
    /// contrôle ou les boutons d'un casque/des AirPods.
    private func configureRemoteCommands() {
        let commands = MPRemoteCommandCenter.shared()
        // L'iPhone pilote un autre appareil (PC) : l'écran verrouillé et les
        // écouteurs le pilotent lui (voir `RemoteNowPlaying`).
        let connect = ConnectManager.shared
        commands.playCommand.addTarget { [weak self] _ in
            if connect.handlesRemoteCommands { connect.remote("play"); return .success }
            guard let self else { return .noSuchContent }
            if self.startRestored() { return .success }
            guard self.player != nil else { return .noSuchContent }
            self.liveHeld = false
            self.playAfterPause()
            self.isPlaying = true
            return .success
        }
        commands.pauseCommand.addTarget { [weak self] _ in
            if connect.handlesRemoteCommands { connect.remote("pause"); return .success }
            guard let self, self.player != nil else { return .noSuchContent }
            if self.mixTask != nil { self.promoteMix() }
            if self.followsParty { self.liveHeld = true }
            self.player?.pause()
            self.isPlaying = false
            return .success
        }
        commands.nextTrackCommand.addTarget { [weak self] _ in
            if connect.handlesRemoteCommands { connect.remote("next"); return .success }
            if self?.onStation == true { return .commandFailed }
            self?.next()
            return .success
        }
        commands.previousTrackCommand.addTarget { [weak self] _ in
            if connect.handlesRemoteCommands { connect.remote("previous"); return .success }
            if self?.onStation == true { return .commandFailed }
            self?.previous()
            return .success
        }
        commands.changePlaybackPositionCommand.addTarget { [weak self] event in
            if connect.handlesRemoteCommands, let event = event as? MPChangePlaybackPositionCommandEvent {
                connect.remote("seek", position: event.positionTime)
                return .success
            }
            guard let self, let event = event as? MPChangePlaybackPositionCommandEvent,
                  let duration = self.referenceDuration()
            else { return .commandFailed }
            if self.onStation { return .commandFailed }
            self.seek(toFraction: event.positionTime / duration)
            return .success
        }
        updateRemoteCommandsAvailability()
    }

    /// En station, l'écran verrouillé et les écouteurs ne proposent plus que la pause : sans ça, les boutons
    /// suivant / précédent et la barre de position y restent affichés pour rien.
    private func updateRemoteCommandsAvailability() {
        let commands = MPRemoteCommandCenter.shared()
        let free = !onStation
        commands.nextTrackCommand.isEnabled = free
        commands.previousTrackCommand.isEnabled = free
        commands.changePlaybackPositionCommand.isEnabled = free
    }

    // MARK: - Lecture

    /// Lance un morceau. `context` est la liste d'où il vient (les morceaux
    /// d'un album, d'un artiste, l'historique...) et doit inclure `track`
    /// lui-même — vide pour un morceau isolé (résultat de recherche, lien
    /// collé) : "suivant"/"précédent" n'ont alors rien à proposer.
    func play(_ track: Track, context playbackContext: [Track] = [], name: String? = nil, at tappedIndex: Int? = nil) {
        // On pilote le PC : le titre se lance dessus (comme Spotify Connect).
        if let device = ConnectManager.shared.playsOnChosenDevice {
            let list = playbackContext.isEmpty ? [track] : playbackContext
            let index = tappedIndex.flatMap { list.indices.contains($0) && list[$0].id == track.id ? $0 : nil }
                ?? list.firstIndex(where: { $0.id == track.id }) ?? 0
            Task { await ConnectManager.shared.play(list, index: index, name: name, on: device) }
            return
        }
        guard track.id != current?.id || player == nil else {
            togglePlayPause()
            return
        }
        // Station publique : choisir un titre à soi, c'est la quitter.
        // Dans une salle sans titre (soirée pas commencée ou terminée), on reste.
        if StationManager.shared.state?.track != nil { Task { await StationManager.shared.leave(stop: false) } }
        endStation()
        resetQueueState(name: name)
        start(track, context: playbackContext)
    }

    /// « Aléatoire » d'un album, d'une playlist… : lecture dans le désordre,
    /// et le bouton aléatoire du lecteur est bien affiché activé (le couper
    /// reprend l'ordre d'origine après le titre en cours, comme Musique).
    func playShuffled(_ tracks: [Track], name: String? = nil) {
        let unique = PlayerManager.withoutDuplicates(tracks, excluding: [])
        let shuffled = unique.shuffled()
        guard let first = shuffled.first else { return }
        if let device = ConnectManager.shared.playsOnChosenDevice {
            Task { await ConnectManager.shared.play(shuffled, name: name, on: device) }
            return
        }
        endStation()
        resetQueueState(name: name)
        start(first, context: shuffled)
        unshuffledContext = unique
        shuffleEnabled = true
    }

    // MARK: Historique (façon Musique)

    /// Titres écoutés avant le titre en cours, du plus ancien au plus
    /// récent : affichés au-dessus de la file, on remonte pour les voir.
    /// Gardés d'un lancement à l'autre.
    @Published private(set) var history: [Track] = PlayerManager.loadHistory()
    private static let historyKey = "encre.history"
    private static let historyLimit = 60

    private static func loadHistory() -> [Track] {
        guard let data = UserDefaults.standard.data(forKey: historyKey),
              let tracks = try? JSONDecoder().decode([Track].self, from: data) else { return [] }
        return tracks
    }

    private func remember(_ track: Track) {
        history.removeAll { $0.id == track.id }
        history.append(track)
        if history.count > Self.historyLimit { history.removeFirst(history.count - Self.historyLimit) }
        if let data = try? JSONEncoder().encode(history) {
            UserDefaults.standard.set(data, forKey: Self.historyKey)
        }
    }

    func clearHistory() {
        history = []
        UserDefaults.standard.removeObject(forKey: Self.historyKey)
    }

    /// Réécoute un titre de l'historique : il passe juste après le titre en
    /// cours et démarre, la suite de la file ne bouge pas.
    func playFromHistory(_ track: Track) {
        guard currentIndex != nil else {
            play(track, context: [track])
            return
        }
        playNext([track])
        next()
    }

    private func resetQueueState(name: String?) {
        contextName = name
        shuffleEnabled = false
        unshuffledContext = nil
        autoplayStart = nil
    }

    /// Lance une station : `fetch` donne les premiers morceaux, puis est
    /// rappelée chaque fois que la file s'épuise (nouveau tirage côté
    /// serveur). Lève une erreur si le tout premier tirage échoue ou est
    /// vide, pour que l'écran appelant puisse l'afficher — rien ne joue
    /// encore à ce stade, le mini-lecteur ne le montrerait pas.
    func playStation(name: String? = nil, fetch: @escaping () async throws -> [Track]) async throws {
        let fetched = try await fetch()
        let tracks = PlayerManager.withoutDuplicates(fetched, excluding: [])
        guard let first = tracks.first else { throw StationError.empty }
        endStation()
        resetQueueState(name: name)
        refill = fetch
        start(first, context: tracks)
    }

    private func endStation() {
        refill = nil
        refillTask?.cancel()
        refillTask = nil
        autoplayTask?.cancel()
        autoplayTask = nil
        contextGeneration += 1
    }

    /// Démarre la lecture sans toucher à la station en cours : utilisé tel
    /// quel pour avancer/reculer dans le contexte, où `play` couperait la
    /// radio.
    private func start(_ track: Track, context playbackContext: [Track]) {
        // Titre quitté après avoir vraiment joué : dans l'historique.
        if let previous = current, previous.id != track.id, listenStartedAt != nil { remember(previous) }
        teardown()
        if track.id != current?.id { restoredPosition = nil }
        current = track
        // Le même titre deux fois (playlist) ferait revenir « suivant » en arrière.
        context = playbackContext.isEmpty ? [track] : PlayerManager.withoutDuplicates(playbackContext, excluding: [])
        if refill != nil && upNext.count < 3 {
            Task { await self.topUpStation() }
        } else if refill == nil && autoplayEnabled && upNext.count < 2 {
            requestAutoplay()
        }
        errorMessage = nil
        if let remotePlayback {
            // Lecture sur la TV / PS5 : rien ne joue sur l'iPhone.
            isLoading = false
            remotePlayback(track, upNext)
            return
        }
        isLoading = true

        // Activée à chaque lecture plutôt qu'une fois pour toutes : la
        // session peut avoir été désactivée par une interruption (appel,
        // Siri...) entre deux morceaux.
        try? AVAudioSession.sharedInstance().setActive(true)
        updateNowPlayingInfo(for: track)
        fetchArtwork(for: track)

        // Lecture directe : le serveur relaie le flux (déjà en cache, ou
        // YouTube en direct le temps de préparer le fichier) — démarrage en
        // quelques secondes. En cas d'échec, `recover` prend le relais.
        recoveryAttempts = 0
        if singAlong, let stems = KaraokeStore.shared.localStems(for: track) {
            // Pistes séparées déjà sur l'iPhone : le titre démarre
            // directement en karaoké (à défaut, le son normal).
            prepareTask = Task { [weak self] in
                let item = try? await KaraokeMix.item(stems)
                guard let self, !Task.isCancelled, self.current?.id == track.id else { return }
                self.stemsQuality = stems.quality
                self.beginPlayback(track, stems: item)
            }
        } else {
            beginPlayback(track)
        }
        if crossfadeEnabled { fetchBPM(track) }
    }

    /// La lecture directe a échoué ou traîne : on demande au serveur de
    /// préparer le fichier complet (sa réponse dit pourquoi si c'est
    /// impossible), puis on relance une seule fois depuis son cache.
    private func recover(_ track: Track, reason: String?) {
        guard current?.id == track.id else { return }
        guard recoveryAttempts < 2 else {
            isLoading = false
            isPlaying = false
            errorMessage = reason ?? "La lecture a échoué."
            return
        }
        recoveryAttempts += 1
        // Flux coupé en cours de titre (longue pause, réseau) : on repart de là où on en était.
        let resumeAt = positionSeconds > 3 ? positionSeconds : nil
        teardown()
        pendingSeekSeconds = resumeAt
        isLoading = true
        errorMessage = nil
        prepareTask = Task { [weak self] in
            do {
                try await APIClient.shared.prepareStream(source: track.source, id: track.sourceId)
            } catch {
                guard let self, !Task.isCancelled, self.current?.id == track.id else { return }
                self.isLoading = false
                self.isPlaying = false
                self.errorMessage = error.localizedDescription
                return
            }
            guard let self, !Task.isCancelled, self.current?.id == track.id else { return }
            self.beginPlayback(track, preferLocal: false)
        }
    }

    /// Lecture proprement dite, une fois le fichier prêt côté serveur :
    /// servi depuis son cache disque, il démarre quasi instantanément.
    /// Un titre téléchargé part du fichier sur l'iPhone (instantané, sans
    /// réseau) ; `preferLocal: false` après un échec de ce fichier.
    private func beginPlayback(
        _ track: Track, preferLocal: Bool = true, prepared: AVPlayer? = nil, stems: AVPlayerItem? = nil
    ) {
        do {
            let player: AVPlayer
            let item: AVPlayerItem
            if let prepared, let preparedItem = prepared.currentItem {
                // AutoMix : le titre joue déjà (entré en fondu), on le reprend tel quel.
                player = prepared
                item = preparedItem
                player.volume = gain(for: track)
            } else if let stems {
                // Karaoké : les pistes séparées, déjà sur l'iPhone.
                item = stems
                stemsItem = stems
                player = AVPlayer(playerItem: item)
                player.volume = crossfadeEnabled ? 0 : gain(for: track)
            } else {
                if preferLocal, let local = DownloadManager.shared.localURL(for: track) {
                    item = AVPlayerItem(asset: AVURLAsset(url: local))
                    player = AVPlayer(playerItem: item)
                } else if preferLocal, let ready = takePreloaded(track) {
                    item = ready.item
                    // Le tampon n'était que d'une dizaine de secondes : à lui de prendre ses aises maintenant.
                    item.preferredForwardBufferDuration = 0
                    player = ready.player
                } else {
                    item = AVPlayerItem(asset: try streamAsset(track))
                    player = AVPlayer(playerItem: item)
                }
                // Volume fixe au maximum : le vrai contrôle de volume, ce sont les
                // boutons physiques et le curseur du Centre de contrôle (voir
                // `SystemVolumeView` dans `NowPlayingSheet`), pas un curseur
                // interne à l'app désynchronisé du reste de l'iPhone.
                player.volume = crossfadeEnabled ? 0 : gain(for: track)
            }
            if levelsVolume { fetchAnalysis(track) }
            // Titre qui sort d'un AutoMix : déjà préparé (audio, effets) avant de jouer.
            if prepared == nil { mixControl = prepareItem(item, mixControl: true) }
            self.player = player
            if singAlong { startSinging(track) }
            if prepared == nil, DownloadManager.shared.isDownloaded(track) {
                // Titre téléchargé : ses pistes séparées, si le serveur les a,
                // pour chanter aussi sans réseau.
                Task { await KaraokeStore.shared.prefetch(track) }
            }
            if crossfadeEnabled && prepared == nil {
                // Fondu entrant sur 1,5 s, jusqu'au volume égalisé du titre.
                isFadingIn = true
                Task { [weak self, weak player] in
                    for step in 1...10 {
                        try? await Task.sleep(for: .milliseconds(150))
                        player?.volume = (self?.gain(for: track) ?? 1) * Float(step) / 10
                    }
                    self?.isFadingIn = false
                }
            }

            observe(player, item: item, track: track)

            endHandled = false
            scrobbleProgress = 0
            didScrobble = false
            if prepared == nil {
                player.play()
                startSooner(player, item: item)
            } else {
                isPlaying = true
                isLoading = false
            }
            listenStartedAt = Date()
            scrobbled = false
            nextPrepared = false
            announceUpcoming(after: track)
            updateNowPlayingInfo(for: track)
            presenceShared = true
            presenceStopTask?.cancel()
            Task { try? await APIClient.shared.nowPlaying(track) }

            // Sans ça, un flux qui ne se décide jamais (serveur qui télécharge
            // et vérifie l'audio en tâche de fond, requête qui ne timeout pas
            // toute seule...) laissait le sablier tourner indéfiniment sans le
            // moindre message — impossible à distinguer d'un blocage réel.
            loadTimeoutTask?.cancel()
            guard prepared == nil else { return }
            loadTimeoutTask = Task { [weak self] in
                try? await Task.sleep(for: .seconds(25))
                guard let self, !Task.isCancelled, self.current?.id == track.id, self.isLoading else { return }
                self.recover(track, reason: "Le morceau met trop de temps à démarrer. Réessaie dans un instant.")
            }
        } catch {
            isLoading = false
            errorMessage = error.localizedDescription
        }
    }

    private func streamAsset(_ track: Track) throws -> AVURLAsset {
        let (url, headers) = try APIClient.shared.streamRequest(source: track.source, id: track.sourceId)
        return AVURLAsset(url: url, options: ["AVURLAssetHTTPHeaderFieldsKey": headers])
    }

    // MARK: Démarrer plus vite

    /// iOS attend d'avoir assez d'avance pour ne jamais s'arrêter en route : souvent plusieurs secondes de silence. Dès qu'il
    /// a deux secondes de musique, on lance le son ; la suite arrive bien plus vite qu'on ne l'écoute.
    private func startSooner(_ player: AVPlayer, item: AVPlayerItem) {
        kickTask?.cancel()
        kickTask = Task { [weak self, weak player, weak item] in
            for _ in 0..<200 {
                try? await Task.sleep(for: .milliseconds(60))
                guard !Task.isCancelled, let self, let player, let item, self.player === player else { return }
                // En pause entre-temps, ou déjà parti.
                guard player.timeControlStatus == .waitingToPlayAtSpecifiedRate else { return }
                guard item.status == .readyToPlay, self.pendingSeekSeconds == nil else { continue }
                let now = item.currentTime()
                let ahead = item.loadedTimeRanges.map(\.timeRangeValue).first { $0.containsTime(now) || $0.start == now }
                    .map { CMTimeSubtract($0.end, now).seconds } ?? 0
                if item.isPlaybackLikelyToKeepUp || ahead >= 2 {
                    player.playImmediately(atRate: 1)
                    return
                }
            }
        }
    }

    /// Les trois titres suivants, annoncés au serveur quand celui-ci a pris de l'avance : il garde la priorité.
    private func announceUpcoming(after track: Track) {
        guard remotePlayback == nil else { return }
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(3))
            guard let self, self.current?.id == track.id else { return }
            ListenAhead.shared.announce(Array(self.upNext.prefix(3)))
        }
    }

    /// Charge le début du titre suivant dans un lecteur à l'arrêt, peu avant la fin de celui-ci. L'AutoMix et le karaoké
    /// préparent le leur à leur façon.
    private func preloadNext() {
        guard !crossfadeEnabled, !singAlong, !onStation, repeatMode != .one, !sleepStopsAfterCurrent,
              let next = upNext.first, preloaded?.trackId != next.id, !DownloadManager.shared.isDownloaded(next),
              let asset = try? streamAsset(next) else { return }
        let item = AVPlayerItem(asset: asset)
        item.preferredForwardBufferDuration = 12
        let player = AVPlayer(playerItem: item)
        preloaded = Preloaded(
            trackId: next.id, quality: PlaybackQuality.current,
            version: ExclusiveVersionChoice.shared.version(source: next.source, id: next.sourceId), player: player, item: item
        )
    }

    /// Le lecteur préparé s'il est bien pour ce titre, dans la qualité voulue et en bon état.
    private func takePreloaded(_ track: Track) -> Preloaded? {
        guard let ready = preloaded else { return nil }
        preloaded = nil
        guard ready.trackId == track.id, ready.quality == PlaybackQuality.current, ready.item.status != .failed,
              ready.version == ExclusiveVersionChoice.shared.version(source: track.source, id: track.sourceId),
              !singAlong else { return nil }
        return ready
    }

    /// Suivi d'un lecteur : état, fin du titre, progression, écoutes.
    /// Détaché puis rattaché tel quel quand le son du titre change en cours
    /// de route (karaoké, voir `crossSwap`).
    private func observe(_ player: AVPlayer, item: AVPlayerItem, track: Track) {
        // `AVPlayerItem.status` : seul moyen fiable de détecter un flux qui
        // échoue (404, timeout, format non supporté...). Sans ça, un échec
        // laissait auparavant `isPlaying = true` sans le moindre son ni
        // message d'erreur — la cause la plus probable de "ça ne se lance
        // pas".
        statusObserver = item.observe(\.status, options: [.new]) { [weak self] item, _ in
            Task { @MainActor in
                guard let self, self.player?.currentItem === item else { return }
                switch item.status {
                case .failed:
                    self.recover(track, reason: item.error?.localizedDescription)
                case .readyToPlay:
                    self.isLoading = false
                    self.loadTimeoutTask?.cancel()
                    if let seconds = self.pendingSeekSeconds {
                        self.pendingSeekSeconds = nil
                        self.seek(toSeconds: seconds, live: true)
                    }
                default:
                    break
                }
            }
        }

        // `AVPlayer.timeControlStatus` reflète l'état réel du lecteur
        // (en train de jouer, en pause, ou en train d'attendre des
        // données) plutôt qu'un booléen local qu'on bascule à la main et
        // qui peut diverger de la réalité.
        timeControlObserver = player.observe(\.timeControlStatus, options: [.new]) { [weak self] player, _ in
            Task { @MainActor in
                guard let self, self.player === player else { return }
                switch player.timeControlStatus {
                case .playing:
                    self.isPlaying = true
                    self.isLoading = false
                    self.pausedSince = nil
                    self.presenceResumed()
                case .paused:
                    self.isPlaying = false
                    self.pausedSince = self.pausedSince ?? Date()
                    self.presencePaused()
                case .waitingToPlayAtSpecifiedRate:
                    self.isLoading = true
                    self.watchForStallAtEnd(track)
                @unknown default:
                    break
                }
                // Écran verrouillé : la barre s'arrête ou repart avec le son.
                self.updateNowPlayingElapsedTime()
            }
        }

        endObserver = NotificationCenter.default.addObserver(
            forName: .AVPlayerItemDidPlayToEndTime, object: item, queue: .main
        ) { [weak self] _ in
            Task { @MainActor in self?.handleTrackEnd() }
        }
        // Flux direct coupé avant la fin annoncée (relais YouTube) : iOS
        // envoie ce signal-là au lieu de « fin du titre ». Tout près de
        // la fin, on passe au suivant ; plus tôt, on relance le titre.
        failedEndObserver = NotificationCenter.default.addObserver(
            forName: .AVPlayerItemFailedToPlayToEndTime, object: item, queue: .main
        ) { [weak self] notification in
            let reason = (notification.userInfo?[AVPlayerItemFailedToPlayToEndTimeErrorKey] as? Error)?.localizedDescription
            Task { @MainActor in
                guard let self, self.player?.currentItem === item else { return }
                if let duration = self.referenceDuration(), self.positionSeconds >= duration - 8 {
                    self.handleTrackEnd()
                } else {
                    self.recover(track, reason: reason)
                }
            }
        }

        timeObserver = player.addPeriodicTimeObserver(
            forInterval: CMTime(seconds: 0.5, preferredTimescale: 600), queue: .main
        ) { [weak self] time in
            // Le bloc de `addPeriodicTimeObserver` n'est pas isolé à
            // l'acteur, même exécuté sur la file main : `Task { @MainActor }`
            // fait le saut explicite requis pour toucher les propriétés
            // `@Published` de ce `@MainActor final class`.
            Task { @MainActor in
                guard let self, let duration = self.referenceDuration() else { return }
                if self.crossfadeEnabled {
                    self.autoMixTick(position: time.seconds, duration: duration)
                }
                if self.sleepTimer != nil {
                    self.sleepFadeTick(position: time.seconds, duration: duration)
                }
                if let last = self.lastTick, self.isPlaying {
                    let delta = time.seconds - last
                    if delta > 0 && delta <= 1.5 { self.listenedSeconds += delta }
                }
                self.lastTick = time.seconds
                // D'un coup : une seule annonce par battement.
                self.clock.time = PlaybackClock.Time(
                    position: time.seconds, duration: duration, progress: min(1, time.seconds / duration)
                )
                // Écoute comptée dès la moitié du titre (ou 4 min), comme
                // Last.fm : elle apparaît sur le profil pendant qu'on
                // écoute encore, pas seulement au titre suivant.
                let threshold = min(duration / 2, 240)
                if threshold > 0 {
                    let value = min(1, self.listenedSeconds / threshold)
                    if abs(value - self.scrobbleProgress) >= 0.01 || value == 1 { self.scrobbleProgress = value }
                }
                if !self.scrobbled, let track = self.current, let startedAt = self.listenStartedAt,
                   Scrobbler.qualifies(listened: self.listenedSeconds, duration: duration) {
                    self.scrobbled = true
                    self.didScrobble = true
                    Scrobbler.shared.record(track, startedAt: startedAt, listened: duration, duration: duration)
                }
                // Durée du catalogue dépassée : le flux joue du vide ou
                // n'annoncera jamais sa fin — on enchaîne.
                if time.seconds >= duration + 1.5 {
                    self.handleTrackEnd()
                }
                if !self.nextPrepared && self.progress >= 0.6 {
                    self.nextPrepared = true
                    self.prepareNext()
                }
                if duration - time.seconds < 40, time.seconds > 5 { self.preloadNext() }
                // iOS fait avancer la barre tout seul : on ne la recale que de temps en temps, pas à chaque battement.
                if abs(Date().timeIntervalSince(self.lastElapsedSync)) > 5 { self.updateNowPlayingElapsedTime() }
                self.saveSession()
            }
        }
    }

    private func stopObserving() {
        if let timeObserver { player?.removeTimeObserver(timeObserver) }
        if let endObserver { NotificationCenter.default.removeObserver(endObserver) }
        if let failedEndObserver { NotificationCenter.default.removeObserver(failedEndObserver) }
        timeObserver = nil
        endObserver = nil
        failedEndObserver = nil
        stallTask?.cancel()
        stallTask = nil
        statusObserver?.invalidate()
        timeControlObserver?.invalidate()
        statusObserver = nil
        timeControlObserver = nil
    }

    /// Fait préparer le morceau suivant par le serveur pendant l'écoute du
    /// courant : « suivant » (ou la fin du morceau) enchaîne sans attente.
    /// Lancé une fois le morceau en cours bien entamé (60 %) : son propre
    /// fichier est alors prêt côté serveur, qui n'a plus qu'un téléchargement
    /// à mener — le suivant — au lieu de deux en même temps (de quoi saturer
    /// une petite machine). « Suivant » reste instantané.
    private func prepareNext() {
        prefetchTask?.cancel()
        if crossfadeEnabled, let next = upNext.first { fetchBPM(next) }
        if singAlong, let next = upNext.first {
            // Karaoké : les pistes du suivant, s'il est déjà séparé.
            prepareUpcomingStems()
            Task { await KaraokeStore.shared.prefetch(next) }
        }
        guard let next = upNext.first, !DownloadManager.shared.isDownloaded(next) else { return }
        prefetchTask = Task { [weak self] in
            try? await APIClient.shared.prepareStream(source: next.source, id: next.sourceId)
            // Fichier prêt côté serveur : son analyse (tempo, grille) l'est aussi, ou le sera vite.
            if let self, !Task.isCancelled, self.crossfadeEnabled { self.fetchAnalysis(next) }
        }
    }

    func togglePlayPause() {
        if let remoteToggle {
            remoteToggle()
            return
        }
        if startRestored() { return }
        if mixTask != nil { promoteMix() }
        guard let player else { return }
        if followsParty { liveHeld = player.timeControlStatus == .playing }
        if player.timeControlStatus == .playing {
            player.pause()
        } else {
            try? AVAudioSession.sharedInstance().setActive(true)
            // Morceau terminé sans suivant : relancer depuis le début plutôt
            // que de rester bloqué sur la dernière image.
            if progress >= 0.995 && !onStation {
                // Réécoute depuis le début : une nouvelle écoute à compter.
                seek(toFraction: 0)
                listenStartedAt = Date()
                listenedSeconds = 0
                scrobbled = false
                didScrobble = false
                scrobbleProgress = 0
                if let current { Task { try? await APIClient.shared.nowPlaying(current) } }
            } else {
                playAfterPause()
                return
            }
            player.play()
        }
    }

    /// Repart au début du morceau en cours, ou passe au précédent s'il vient
    /// de démarrer — même règle que le prototype (Encre.dc.html : `prev`).
    func previous() {
        if refuseWhileFollowing() { return }
        if positionSeconds > 3 { seek(toFraction: 0) } else { previousTrack() }
    }

    /// Le titre d'avant, même bien entamé (glissement du mini-lecteur) ; le début de celui-ci s'il n'y en a pas.
    func previousTrack() {
        if refuseWhileFollowing() { return }
        guard let current, let index = context.firstIndex(where: { $0.id == current.id }), index > 0 else {
            seek(toFraction: 0)
            return
        }
        start(context[index - 1], context: context)
    }

    func next() {
        if refuseWhileFollowing() { return }
        advance(by: 1)
    }

    private func refuseWhileFollowing() -> Bool {
        if followsParty { errorMessage = "En direct : on ne passe pas tout seul. Vote pour passer !" }
        return followsParty
    }

    /// Saute directement à un morceau de "À suivre" : ne change pas le
    /// contexte, juste la position de lecture dedans.
    func playFromUpNext(_ track: Track) {
        if onStation { return }
        start(track, context: context)
    }

    /// `automatic` : fin naturelle du titre (répéter le titre s'applique),
    /// par opposition au bouton « suivant ».
    private func advance(by offset: Int, automatic: Bool = false) {
        guard let current, let index = context.firstIndex(where: { $0.id == current.id }) else {
            isPlaying = false
            return
        }
        if automatic && followsParty {
            // Invité : on attend le titre suivant de l'hôte.
            player?.pause()
            isPlaying = false
            return
        }
        if automatic && sleepStopsAfterCurrent {
            // Minuteur « fin du titre » / « fin de l'album » : on s'arrête là.
            sleepTimer = nil
            player?.pause()
            player?.volume = gain(for: current)
            isPlaying = false
            return
        }
        if automatic && repeatMode == .one {
            start(current, context: context)
            return
        }
        var target = index + offset
        if repeatMode == .all && target >= (autoplayStart ?? context.count) {
            target = 0
        }
        if context.indices.contains(target) {
            start(context[target], context: context)
        } else if refill != nil {
            // Normalement déjà rechargée par `start` (moins de 3 morceaux à
            // suivre) ; ce chemin couvre un rechargement lent ou échoué.
            Task {
                await self.topUpStation()
                guard self.current?.id == current.id, self.context.indices.contains(target) else {
                    self.isPlaying = false
                    return
                }
                self.start(self.context[target], context: self.context)
            }
        } else {
            // Fin de la liste : l'écoute du dernier morceau compte dès maintenant.
            finishListening()
            isPlaying = false
        }
    }

    /// Allonge la station en cours d'un nouveau tirage, sans doublons (un
    /// tirage Deezer repioche volontiers des titres déjà passés). Un seul
    /// rechargement à la fois : un second appel attend simplement le premier.
    private func topUpStation() async {
        if let refillTask {
            await refillTask.value
            return
        }
        guard let refill else { return }
        let generation = contextGeneration
        let task = Task { [weak self] in
            guard let more = try? await refill() else { return }
            guard let self, !Task.isCancelled, self.contextGeneration == generation else { return }
            self.context.append(contentsOf: PlayerManager.withoutDuplicates(more, excluding: Set(self.context.map(\.id))))
        }
        refillTask = task
        await task.value
        if contextGeneration == generation { refillTask = nil }
    }

    /// Un même morceau deux fois dans le contexte casserait "suivant" (qui
    /// repère la position par `firstIndex`) : une station n'y met donc
    /// chaque titre qu'une fois.
    private static func withoutDuplicates(_ tracks: [Track], excluding known: Set<String>) -> [Track] {
        var seen = known
        return tracks.filter { seen.insert($0.id).inserted }
    }

    // MARK: TV / PS5

    /// Lecture déportée (voir `CastManager`) : chaque titre lancé part sur
    /// l'écran au lieu de jouer ici, et lecture/pause le pilote.
    var remotePlayback: ((Track, [Track]) -> Void)?
    var remoteToggle: (() -> Void)?
    var remoteSeek: ((Double) -> Void)?

    /// État relevé sur l'écran (voir `CastManager`) : la barre, le temps et
    /// le bouton lecture/pause suivent la TV / PS5.
    func applyCast(position: Double, duration: Double, playing: Bool) {
        if isPlaying != playing { isPlaying = playing }
        let total = duration > 0 ? duration : (referenceDuration() ?? 0)
        positionSeconds = position
        if total > 0 {
            durationSeconds = total
            progress = min(1, position / total)
        }
        updateNowPlayingElapsedTime()
    }

    /// L'écran est passé de lui-même au titre suivant de sa file : le
    /// lecteur le suit, sans le renvoyer à l'écran.
    func followCast(source: String, sourceId: String) {
        let id = "\(source):\(sourceId)"
        guard id != current?.id, let track = context.first(where: { $0.id == id }) else { return }
        if let previous = current, listenStartedAt != nil { remember(previous) }
        finishListening()
        current = track
        positionSeconds = 0
        progress = 0
        durationSeconds = Double(track.durationSeconds ?? 0)
        updateNowPlayingInfo(for: track)
        fetchArtwork(for: track)
    }

    // MARK: Karaoké, égaliseur, audio spatial

    /// Mode « chante ». Au mieux, les pistes voix / instru séparées par IA
    /// sur le serveur (voir `KaraokeStore`) : le curseur « Voix » règle alors
    /// le volume de la voix, en direct, de 0 (instru seule) à 100 % (titre
    /// normal). En attendant qu'elles soient prêtes — ou si la séparation
    /// échoue —, l'ancien mode : la vraie instrumentale du titre quand elle
    /// existe (YouTube, même durée : les paroles restent calées), sinon la
    /// voix baissée par traitement du son (voir `AudioEffects`). La bascule
    /// vers les pistes séparées se fait toute seule, à la même position.
    @Published private(set) var singAlong = false
    @Published private(set) var singSource: SingSource = .off
    enum SingSource { case off, searching, instrumental, reduced, separated }

    /// Curseur « Voix » : 0 = karaoké complet, 1 = titre normal. Sa dernière
    /// valeur (sous 100 %) est retenue d'une fois sur l'autre.
    @Published private(set) var vocalLevel: Double =
        min(0.95, max(0, UserDefaults.standard.object(forKey: "encre.vocalLevel") as? Double ?? 0))

    /// Où en est la séparation par IA du titre en cours (affiché dans le curseur).
    enum SeparationState: Equatable {
        case idle
        case waiting(ahead: Int)
        case running(Double)
        case downloading
        case ready
        /// Pistes rapides en lecture, passe fine en cours sur le serveur.
        case improving(Double)
        case failed(String)
    }
    @Published private(set) var separation: SeparationState = .idle
    private var separationTask: Task<Void, Never>?
    /// Item des pistes séparées en lecture (composition à deux pistes), et
    /// leur qualité (« fast » puis « hq »).
    private weak var stemsItem: AVPlayerItem?
    @Published private(set) var stemsQuality: String?
    /// File des séparations du serveur (menu karaoké).
    @Published private(set) var karaokeQueue: KaraokeQueue?

    /// Qualité des pistes séparées qui jouent en ce moment, ou nil.
    private var playingStemsQuality: String? {
        guard let item = player?.currentItem, item === stemsItem else { return nil }
        return stemsQuality
    }

    /// Audio spatial (AirPods) : la stéréo spatialisée par iOS, avec suivi
    /// des mouvements de la tête si activé dans le Centre de contrôle.
    @Published var spatialAudio = UserDefaults.standard.object(forKey: "encre.spatial") as? Bool ?? true {
        didSet {
            UserDefaults.standard.set(spatialAudio, forKey: "encre.spatial")
            if let item = player?.currentItem { applySpatial(item) }
        }
    }

    func setSingAlong(_ on: Bool) {
        guard on != singAlong else { return }
        singAlong = on
        if on {
            if let current { startSinging(current) }
            return
        }
        separationTask?.cancel()
        separationTask = nil
        separation = .idle
        // Les titres « à venir » demandés au serveur ne servent plus.
        Task { await APIClient.shared.karaokePrepare([]) }
        let wasSwapped = singSource == .instrumental || singSource == .separated
        singSource = .off
        guard wasSwapped, let current, let asset = originalAsset(for: current) else {
            AudioEffects.singAmount = 0
            return
        }
        // Retour au son original, calé à la même position.
        let item = AVPlayerItem(asset: asset)
        Task { [weak self] in
            guard let self else { return }
            let switched = await self.crossSwap(to: item, track: current) {
                AudioEffects.singAmount = 0
                AudioEffects.stemsActive = false
            }
            guard !switched, !self.singAlong, self.current?.id == current.id else { return }
            AudioEffects.singAmount = 0
            AudioEffects.stemsActive = false
            self.hardSwap(to: item, track: current)
        }
    }

    /// Curseur « Voix ». Le descendre sous 100 % lance le mode chant ; le
    /// remonter à 100 % l'arrête (titre normal).
    func setVocalLevel(_ level: Double) {
        let value = min(1, max(0, level))
        if value >= 0.99 {
            if singAlong { setSingAlong(false) }
            return
        }
        vocalLevel = value
        UserDefaults.standard.set(value, forKey: "encre.vocalLevel")
        AudioEffects.vocalGain = Self.vocalGain(value)
        if singSource == .searching || singSource == .reduced {
            AudioEffects.singAmount = Float(1 - value)
        }
        if !singAlong { setSingAlong(true) }
    }

    /// Volume de la piste voix : courbe au carré, plus proche de l'oreille
    /// (50 % sur le curseur ≈ voix 12 dB plus bas : bien « en fond »).
    private static func vocalGain(_ level: Double) -> Float { Float(level * level) }

    private func startSinging(_ track: Track) {
        separationTask?.cancel()
        AudioEffects.vocalGain = Self.vocalGain(vocalLevel)
        if let quality = playingStemsQuality {
            // Le titre démarre déjà sur ses pistes (téléchargées avant) ;
            // rapides : on guette la passe fine.
            useStems()
            if quality != "hq" {
                separationTask = Task { [weak self] in await self?.followSeparation(track) }
            }
            return
        }
        if let stems = KaraokeStore.shared.localStems(for: track) {
            // Déjà sur l'iPhone : bascule immédiate, voix baissée le temps
            // de la préparer.
            singSource = .searching
            AudioEffects.singAmount = Float(1 - vocalLevel)
            if let item = player?.currentItem { prepareItem(item) }
            separation = .downloading
            separationTask = Task { [weak self] in
                guard let self else { return }
                let switched = await self.switchToStems(track, stems: stems)
                if !switched || stems.quality != "hq" { await self.followSeparation(track) }
            }
        } else {
            lookForInstrumental(track)
            separation = .waiting(ahead: 0)
            separationTask = Task { [weak self] in await self?.followSeparation(track) }
        }
        prepareUpcomingStems()
    }

    /// Les pistes séparées jouent : plus de traitement « voix baissée ».
    private func useStems() {
        AudioEffects.singAmount = 0
        AudioEffects.stemsActive = true
        AudioEffects.vocalGain = Self.vocalGain(vocalLevel)
        singSource = .separated
        separation = .ready
        prepareUpcomingStems()
    }

    /// Demande la séparation du titre et suit son avancement : bascule sur
    /// les pistes rapides dès qu'elles sont prêtes, puis sur les pistes
    /// fines quand la seconde passe est finie — chaque fois sans coupure.
    private func followSeparation(_ track: Track) async {
        var requested = false
        var withoutRefine = 0
        while !Task.isCancelled, singAlong, current?.id == track.id {
            let state: KaraokeStatus?
            if requested {
                state = try? await APIClient.shared.karaokeStatus(track)
            } else {
                state = try? await APIClient.shared.karaokeRequest(track)
                requested = state != nil
            }
            guard !Task.isCancelled, singAlong, current?.id == track.id else { return }
            let playing = playingStemsQuality
            switch state?.status {
            case "ready":
                let quality = state?.quality ?? "hq"
                if playing == "hq" { return }
                if playing == quality {
                    // Pistes rapides en lecture : la passe fine avance.
                    if let refining = state?.refining {
                        withoutRefine = 0
                        separation = refining.status == "running" ? .improving(refining.progress ?? 0) : .ready
                    } else {
                        // Passe fine abandonnée (échec) : on garde les rapides.
                        withoutRefine += 1
                        separation = .ready
                        if withoutRefine >= 3 { return }
                    }
                    break
                }
                if playing == nil { separation = .downloading }
                guard let stems = try? await KaraokeStore.shared.fetch(track, quality: quality) else {
                    if playingStemsQuality == nil { separation = .failed("Pistes séparées impossibles à télécharger.") }
                    return
                }
                let switched = await switchToStems(track, stems: stems)
                if quality == "hq" || !switched { return }
            case "failed":
                if playing == nil { separation = .failed(state?.error ?? "Séparation impossible pour ce titre.") }
                return
            case "running":
                separation = .running(state?.progress ?? 0)
            case "queued":
                separation = .waiting(ahead: state?.ahead ?? 0)
            case "absent":
                requested = false  // serveur redémarré entre-temps : on redemande
            default:
                break  // serveur injoignable : on réessaie
            }
            // Déjà sur les pistes rapides : rien ne presse.
            try? await Task.sleep(for: .seconds(playingStemsQuality == nil ? 4 : 8))
        }
    }

    /// Bascule sur des pistes séparées (depuis l'original, l'ancien mode ou
    /// des pistes rapides). Renvoie true si c'est fait.
    @discardableResult
    private func switchToStems(_ track: Track, stems: KaraokeStore.Stems) async -> Bool {
        guard let item = try? await KaraokeMix.item(stems) else {
            KaraokeStore.shared.remove(track, quality: stems.quality)
            if singAlong, current?.id == track.id, playingStemsQuality == nil {
                separation = .failed("Pistes séparées illisibles.")
                if singSource == .searching { singSource = .reduced }
            }
            return false
        }
        // Quelques essais : un enchaînement AutoMix ou la bascule vers
        // l'instru YouTube peut être en cours au même moment.
        for _ in 0..<5 {
            while isMixing {
                try? await Task.sleep(for: .milliseconds(300))
                if Task.isCancelled { return false }
            }
            guard !Task.isCancelled, singAlong, current?.id == track.id else { return false }
            let switched = await crossSwap(to: item, track: track) {
                AudioEffects.singAmount = 0
                AudioEffects.stemsActive = true
            }
            if switched {
                stemsItem = item
                stemsQuality = stems.quality
                useStems()
                return true
            }
            if item.status == .failed { break }
            try? await Task.sleep(for: .seconds(1))
        }
        if item.status == .failed { KaraokeStore.shared.remove(track, quality: stems.quality) }
        guard singAlong, current?.id == track.id, playingStemsQuality == nil else { return false }
        AudioEffects.stemsActive = false
        separation = .failed("Lecture des pistes séparées impossible.")
        if singSource == .searching { singSource = .reduced }
        return false
    }

    /// Menu karaoké ouvert : état de la file du serveur.
    func refreshKaraokeQueue() async {
        if let queue = try? await APIClient.shared.karaokeQueue() { karaokeQueue = queue }
    }

    /// « Vider la file » : les séparations demandées par ce compte partent
    /// (toutes pour un administrateur). Le titre chanté en ce moment est
    /// redemandé aussitôt par le suivi de sa séparation.
    @discardableResult
    func clearKaraokeQueue() async -> Int? {
        guard let queue = try? await APIClient.shared.clearKaraokeQueue() else { return nil }
        karaokeQueue = queue
        return queue.removed
    }

    /// Titres suivants de la file : séparés d'avance par le serveur.
    private func prepareUpcomingStems() {
        let upcoming = upNext.prefix(3).filter { KaraokeStore.shared.localStems(for: $0) == nil }
        guard !upcoming.isEmpty else { return }
        Task { await APIClient.shared.karaokePrepare(Array(upcoming)) }
    }

    /// En attendant (ou à défaut de) les pistes séparées : l'instrumentale
    /// YouTube, sinon la voix baissée par traitement du son.
    private func lookForInstrumental(_ track: Track) {
        singSource = .searching
        AudioEffects.singAmount = Float(1 - vocalLevel)
        if let item = player?.currentItem { prepareItem(item) }
        Task { [weak self] in
            let found = await APIClient.shared.instrumental(for: track)
            guard let self, self.singAlong, self.current?.id == track.id, self.singSource == .searching else { return }
            guard let found, let request = try? APIClient.shared.streamRequest(source: found.source, id: found.id) else {
                self.singSource = .reduced
                return
            }
            let item = AVPlayerItem(asset: AVURLAsset(url: request.url, options: ["AVURLAssetHTTPHeaderFieldsKey": request.headers]))
            let switched = await self.crossSwap(to: item, track: track) { AudioEffects.singAmount = 0 }
            guard self.singAlong, self.current?.id == track.id, self.singSource == .searching else { return }
            self.singSource = switched ? .instrumental : .reduced
        }
    }

    private func originalAsset(for track: Track) -> AVURLAsset? {
        if let local = DownloadManager.shared.localURL(for: track) { return AVURLAsset(url: local) }
        guard let request = try? APIClient.shared.streamRequest(source: track.source, id: track.sourceId) else { return nil }
        return AVURLAsset(url: request.url, options: ["AVURLAssetHTTPHeaderFieldsKey": request.headers])
    }

    /// Change le son du titre en cours sans changer de titre (original ↔
    /// instrumentale ↔ pistes séparées), sans coupure : le nouveau son est
    /// préparé dans un second lecteur, démarré calé sur l'horloge à la même
    /// position que l'ancien, puis un fondu de 0,2 s passe de l'un à
    /// l'autre (le même morceau aux mêmes instants : le fondu ne s'entend
    /// pas). `atSwitch` : réglages à appliquer au début du fondu. Renvoie
    /// false si la bascule n'a pas pu se faire (l'ancien son continue).
    @discardableResult
    private func crossSwap(to item: AVPlayerItem, track: Track, atSwitch: @escaping () -> Void = {}) async -> Bool {
        guard let old = player, current?.id == track.id, !isMixing else { return false }
        prepareItem(item)
        let incoming = AVPlayer(playerItem: item)
        // Départ à une heure précise (`setRate(_:time:atHostTime:)`) : exige
        // que le lecteur n'attende pas de lui-même d'avoir assez de données.
        incoming.automaticallyWaitsToMinimizeStalling = false
        incoming.volume = 0
        guard await Self.waitUntilReady(item), player === old, current?.id == track.id, !isMixing else { return false }
        let volume = old.volume
        let resume = old.timeControlStatus == .waitingToPlayAtSpecifiedRate
        if old.timeControlStatus == .playing {
            var target = CMTime.zero
            var delay = 0.0
            for lead in [0.3, 0.6, 1.2] {
                target = old.currentTime() + CMTime(seconds: lead, preferredTimescale: 600)
                _ = await incoming.seek(to: target, toleranceBefore: .zero, toleranceAfter: .zero)
                _ = await incoming.preroll(atRate: 1)
                guard player === old, current?.id == track.id, old.timeControlStatus == .playing else { return false }
                delay = (target - old.currentTime()).seconds / Double(max(old.rate, 0.1))
                if delay > 0.03 { break }
            }
            guard delay > 0.03 else { return false }
            let hostTime = CMClockGetTime(CMClockGetHostTimeClock()) + CMTime(seconds: delay, preferredTimescale: 1_000_000_000)
            incoming.setRate(1, time: target, atHostTime: hostTime)
            try? await Task.sleep(for: .seconds(delay))
            atSwitch()
            // Fondu linéaire : deux fois le même morceau, calé — la somme
            // garde le même volume à chaque instant.
            for step in 1...10 {
                try? await Task.sleep(for: .milliseconds(20))
                let t = Float(step) / 10
                old.volume = volume * (1 - t)
                incoming.volume = volume * t
            }
        } else {
            _ = await incoming.seek(to: old.currentTime(), toleranceBefore: .zero, toleranceAfter: .zero)
            guard player === old, current?.id == track.id else { return false }
            atSwitch()
            incoming.volume = volume
        }
        old.pause()
        incoming.automaticallyWaitsToMinimizeStalling = true
        stopObserving()
        player = incoming
        observe(incoming, item: item, track: track)
        if resume { incoming.play() }
        isPlaying = incoming.rate > 0
        return true
    }

    private static func waitUntilReady(_ item: AVPlayerItem, timeout: Double = 10) async -> Bool {
        let start = Date()
        while item.status != .readyToPlay {
            if item.status == .failed || Date().timeIntervalSince(start) > timeout { return false }
            try? await Task.sleep(for: .milliseconds(50))
        }
        return true
    }

    /// Bascule de secours, avec une micro-coupure : remplace le son du
    /// lecteur en cours et revient à la même position.
    private func hardSwap(to item: AVPlayerItem, track: Track) {
        guard let player, current?.id == track.id else { return }
        let position = player.currentTime()
        let wasPlaying = player.timeControlStatus != .paused
        prepareItem(item)
        stopObserving()
        player.replaceCurrentItem(with: item)
        player.seek(to: position, toleranceBefore: .zero, toleranceAfter: .zero)
        observe(player, item: item, track: track)
        if wasPlaying { player.play() }
    }

    /// Réglages audio d'un nouvel item : traitement (chante, égaliseur) et
    /// audio spatial.
    ///
    /// `mixControl` : l'item sera enchaîné par l'AutoMix, il reçoit alors un
    /// traitement capable d'appliquer ses effets (renvoyé ; nil sinon).
    @discardableResult
    private func prepareItem(_ item: AVPlayerItem, mixControl wantsControl: Bool = false) -> MixControl? {
        applySpatial(item)
        let control = (wantsControl && crossfadeEnabled && mixEffects && !singAlong) ? MixControl() : nil
        if (singAlong || AudioEffects.isEQActive || AudioEffects.reactiveBackground
            || control != nil),
           item.audioMix == nil {
            Task { [weak item] in
                guard let item, let mix = await AudioEffects.audioMix(for: item, control: control) else { return }
                item.audioMix = mix
            }
        }
        return control
    }

    private func applySpatial(_ item: AVPlayerItem) {
        item.allowedAudioSpatializationFormats = spatialAudio ? .monoStereoAndMultichannel : .multichannel
    }

    /// Égaliseur modifié : le traitement se branche si besoin sur le titre en cours.
    func audioEffectsChanged() {
        if let item = player?.currentItem { prepareItem(item) }
    }

    // MARK: Reprise de la lecture

    private struct SavedSession: Codable {
        var track: Track
        var context: [Track]
        var position: Double
        var name: String?
    }

    private static let sessionKey = "encre.lastSession"
    private var lastSessionSave = Date.distantPast
    /// Position où reprendre le titre restauré, au premier appui sur lecture.
    private var restoredPosition: Double?

    /// Déconnexion : la musique s'arrête, et la file n'est pas reproposée au compte suivant.
    func forgetAccount() {
        teardown()
        endStation()
        resetQueueState(name: nil)
        current = nil
        context = []
        restoredPosition = nil
        isPlaying = false
        isLoading = false
        UserDefaults.standard.removeObject(forKey: Self.sessionKey)
        clearHistory()
        restoreNowPlayingInfo()
    }

    /// Mémorise le titre, la position et la file (toutes les 10 s au plus).
    func saveSession(force: Bool = false) {
        guard let current, force || Date().timeIntervalSince(lastSessionSave) > 10 else { return }
        lastSessionSave = Date()
        let index = context.firstIndex(where: { $0.id == current.id }) ?? 0
        let window = Array(context[max(0, index - 20)..<min(context.count, index + 150)])
        let saved = SavedSession(track: current, context: window, position: positionSeconds, name: contextName)
        if let data = try? JSONEncoder().encode(saved) {
            UserDefaults.standard.set(data, forKey: Self.sessionKey)
        }
    }

    /// Au lancement : le dernier titre, en pause, prêt à reprendre là où on
    /// l'avait laissé (mini-lecteur visible tout de suite).
    func restoreSession() {
        guard current == nil,
              let data = UserDefaults.standard.data(forKey: Self.sessionKey),
              let saved = try? JSONDecoder().decode(SavedSession.self, from: data) else { return }
        current = saved.track
        context = saved.context.isEmpty ? [saved.track] : saved.context
        contextName = saved.name
        restoredPosition = saved.position
        positionSeconds = saved.position
        if let duration = saved.track.durationSeconds, duration > 0 {
            durationSeconds = Double(duration)
            progress = min(1, saved.position / Double(duration))
        }
        updateNowPlayingInfo(for: saved.track)
        fetchArtwork(for: saved.track)
    }

    /// Lecture demandée sur le titre restauré : il démarre à sa position.
    private func startRestored() -> Bool {
        guard player == nil, let current, let position = restoredPosition else { return false }
        restoredPosition = nil
        pendingSeekSeconds = position > 3 ? position : nil
        start(current, context: context)
        return true
    }

    // MARK: AirPods

    /// Écouteurs retirés pendant la lecture : quand ils reviennent (dans les
    /// 15 minutes), la lecture reprend toute seule.
    private var pausedByRouteAt: Date?
    /// La musique jouait au début de l'interruption (appel, Siri…).
    private var resumeAfterInterruption = false

    /// Position exacte, lue à la demande (paroles mot à mot, à chaque image) :
    /// `positionSeconds` n'est publiée que deux fois par seconde.
    var exactPositionSeconds: Double {
        guard let seconds = player?.currentTime().seconds, seconds.isFinite else { return positionSeconds }
        return seconds
    }

    /// Saut à une position absolue — une ligne de paroles synchronisées
    /// tapée, par exemple. En station, seul le serveur déplace la lecture :
    /// `live` (recalage sur son horloge, reprise à l'arrivée) passe, le reste est ignoré.
    func seek(toSeconds seconds: Double, live: Bool = false) {
        if onStation && !live { return }
        if let remoteSeek {
            remoteSeek(max(0, seconds))
            positionSeconds = max(0, seconds)
            if durationSeconds > 0 { progress = min(1, positionSeconds / durationSeconds) }
            return
        }
        guard let player else { return }
        endHandled = false  // retour en arrière : la fin pourra de nouveau enchaîner
        player.seek(to: CMTime(seconds: max(0, seconds), preferredTimescale: 600))
        positionSeconds = max(0, seconds)
        if durationSeconds > 0 { progress = min(1, positionSeconds / durationSeconds) }
        updateNowPlayingElapsedTime()
    }

    /// Relance le titre en cours à la même seconde (changement de version d'un exclu, par exemple).
    func restartCurrent() {
        guard let track = current else { return }
        let position = exactPositionSeconds
        pendingSeekSeconds = position > 3 ? position : nil
        start(track, context: context)
    }

    func seek(toFraction fraction: Double) {
        if onStation { return }
        if remoteSeek != nil {
            let duration = durationSeconds > 0 ? durationSeconds : (referenceDuration() ?? 0)
            if duration > 0 { seek(toSeconds: min(1, max(0, fraction)) * duration) }
            return
        }
        guard let player, let duration = referenceDuration() else { return }
        let clamped = min(1, max(0, fraction))
        endHandled = false  // retour en arrière : la fin pourra de nouveau enchaîner
        player.seek(to: CMTime(seconds: clamped * duration, preferredTimescale: 600))
        // Mis à jour tout de suite : sans ça, la barre revient une demi-seconde
        // à l'ancienne position (prochain tick) avant de sauter à la nouvelle.
        progress = clamped
        positionSeconds = clamped * duration
        updateNowPlayingElapsedTime()
    }

    /// Clôt l'écoute du morceau en cours : l'enregistre dans les stats si
    /// elle a assez duré, puis remet le compteur à zéro.
    private func finishListening() {
        if !scrobbled, let track = current, let startedAt = listenStartedAt {
            let duration = durationSeconds > 0 ? durationSeconds : Double(track.durationSeconds ?? 0)
            Scrobbler.shared.record(track, startedAt: startedAt, listened: listenedSeconds, duration: duration)
        }
        listenedSeconds = 0
        lastTick = nil
        listenStartedAt = nil
        scrobbled = false
    }

    private func teardown() {
        cancelMix()
        mixAbandoned = nil
        mixControl = nil
        finishListening()
        stopObserving()
        coverTask?.cancel()
        loadTimeoutTask?.cancel()
        prepareTask?.cancel()
        prepareTask = nil
        kickTask?.cancel()
        kickTask = nil
        // Karaoké : la séparation suivie et les pistes étaient celles de ce titre.
        separationTask?.cancel()
        separationTask = nil
        stemsItem = nil
        stemsQuality = nil
        AudioEffects.stemsActive = false
        if singAlong { separation = .idle }
        player?.pause()
        player = nil
        progress = 0
        positionSeconds = 0
        durationSeconds = 0
    }

    // MARK: - Écran verrouillé / Centre de contrôle

    /// L'écran verrouillé retrouve le titre de l'iPhone (après avoir montré
    /// celui d'un appareil piloté).
    func restoreNowPlayingInfo() {
        guard let current else {
            MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
            return
        }
        updateNowPlayingInfo(for: current)
        updateNowPlayingElapsedTime()
    }

    private func updateNowPlayingInfo(for track: Track) {
        guard !RemoteNowPlaying.shared.isActive else { return }
        var info: [String: Any] = [
            MPMediaItemPropertyTitle: track.title,
            // « Ziak (feat. Gazo) » : les invités aussi, dès qu'on les connaît.
            MPMediaItemPropertyArtist: TrackArtistsCache.shared.line(for: track),
            MPNowPlayingInfoPropertyElapsedPlaybackTime: positionSeconds,
            MPNowPlayingInfoPropertyPlaybackRate: isPlaying ? 1.0 : 0.0,
        ]
        if let album = track.album { info[MPMediaItemPropertyAlbumTitle] = album }
        if let duration = track.durationSeconds { info[MPMediaItemPropertyPlaybackDuration] = Double(duration) }
        if let nowPlayingArtwork { info[MPMediaItemPropertyArtwork] = nowPlayingArtwork }
        if let animatedArtwork, animatedArtwork.key == animatedKey(track) {
            info.merge(animatedArtwork.entries) { _, animated in animated }
        }
        MPNowPlayingInfoCenter.default().nowPlayingInfo = info
    }

    /// Clé de l'album d'un titre pour la pochette animée (jamais pour un exclu).
    private func animatedKey(_ track: Track) -> String? {
        track.source == "exclusive" ? nil : track.albumSourceId.map { "\(track.source):\($0)" }
    }

    /// Pochette animée d'Apple Music sur l'écran verrouillé (iOS 26) : gardée
    /// pour tout l'album, retirée quand on change d'album. Cosmétique : sans
    /// vidéo ou sans réseau, la pochette fixe reste.
    private func fetchAnimatedArtwork(for track: Track) {
        guard let key = animatedKey(track) else {
            animatedArtwork = nil
            return
        }
        if animatedArtwork?.key == key { return }
        animatedArtwork = nil
        animatedTask?.cancel()
        animatedTask = Task { [weak self] in
            let entries = await LockScreenArtwork.entries(for: track)
            guard !entries.isEmpty, !Task.isCancelled else { return }
            await MainActor.run {
                guard let self, let current = self.current, self.animatedKey(current) == key else { return }
                self.animatedArtwork = (key, entries)
                self.updateNowPlayingInfo(for: current)
                self.updateNowPlayingElapsedTime()
            }
        }
    }

    private var lastElapsedSync = Date.distantPast

    private func updateNowPlayingElapsedTime() {
        guard !RemoteNowPlaying.shared.isActive else { return }
        lastElapsedSync = Date()
        guard var info = MPNowPlayingInfoCenter.default().nowPlayingInfo else { return }
        info[MPNowPlayingInfoPropertyElapsedPlaybackTime] = positionSeconds
        info[MPNowPlayingInfoPropertyPlaybackRate] = isPlaying ? 1.0 : 0.0
        MPNowPlayingInfoCenter.default().nowPlayingInfo = info
    }

    /// Les invités du titre (« feat. ») : la recherche ne donne que l'artiste principal. Demandés ici et non par une vue,
    /// pour que l'écran verrouillé les montre même quand l'app n'est pas ouverte.
    private func fetchFeaturedArtists(for track: Track) {
        guard TrackArtistsCache.shared.needsLoading(track) else { return }
        Task { [weak self] in
            await TrackArtistsCache.shared.load(track)
            guard let self, self.current?.id == track.id, !TrackArtistsCache.shared.featured(for: track).isEmpty else { return }
            self.updateNowPlayingInfo(for: track)
        }
    }

    /// Récupère la pochette pour l'écran verrouillé : purement cosmétique, un
    /// échec (pas de réseau, pas de pochette) laisse juste l'info sans
    /// artwork plutôt que de bloquer l'affichage des contrôles.
    private func fetchArtwork(for track: Track) {
        fetchFeaturedArtists(for: track)
        fetchAnimatedArtwork(for: track)
        nowPlayingArtwork = nil
        guard let urlString = track.coverURL else { return }
        coverTask = Task { [weak self] in
            // Grande taille (1000 px) : l'écran verrouillé l'affiche pleine largeur.
            guard let image = await SharpArtwork.image(urlString), !Task.isCancelled else { return }
            let artwork = MPMediaItemArtwork(boundsSize: image.size) { _ in image }
            await MainActor.run {
                guard let self, self.current?.id == track.id else { return }
                self.nowPlayingArtwork = artwork
                self.updateNowPlayingInfo(for: track)
            }
        }
    }
}
