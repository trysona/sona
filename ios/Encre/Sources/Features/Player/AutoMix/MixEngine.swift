import AVFoundation
import Combine

/// Le nouvel AutoMix : décide, prépare et joue le passage d'un titre au suivant.
///
/// Le premier titre (A) garde son lecteur. À `aLead`, son traitement audio joue à la place notre rendu de sa fin, calculé
/// d'avance, où le début du second (B) est déjà mêlé : les deux sont calés à l'échantillon. Pendant ce temps, le lecteur de B
/// démarre en silence et s'accorde ; il prend la suite à l'instant `hand` et porte à son tour ce qui reste de A. Si le fichier
/// de A s'arrête trop tôt pour cela, B démarre directement à son entrée. Aucune minuterie ne touche au son : tout est calculé
/// d'après la position de chaque échantillon.
@MainActor
final class MixEngine: ObservableObject {
    static let shared = MixEngine()

    // MARK: Réglages

    /// Nouveau moteur, ou l'ancien AutoMix.
    @Published var enabled = UserDefaults.standard.object(forKey: "encre.mix.v2") as? Bool ?? true {
        didSet { UserDefaults.standard.set(enabled, forKey: "encre.mix.v2") }
    }
    @Published var mixAlbums = UserDefaults.standard.bool(forKey: "encre.mix.albums") {
        didSet { UserDefaults.standard.set(mixAlbums, forKey: "encre.mix.albums") }
    }

    /// Transition qu'on entend en ce moment (affichée dans le lecteur).
    @Published private(set) var playing: MixPlanInfo?

    // MARK: Ce que le lecteur donne à chaque battement

    struct Side {
        let track: Track
        /// Identité du fichier (titre et version) : une analyse par identité.
        let key: String
        let file: URL?
    }
    struct Scene {
        let a: Side
        let b: Side
        let player: AVPlayer
        let deck: CoreDeck
        /// Correction de sonie déjà appliquée au premier titre (dB).
        let gainA: Double
        let sameAlbum: Bool
    }
    /// Ce que le moteur demande au lecteur.
    struct Host {
        /// Prépare un item (audio spatial, traitement) avec son branchement.
        var prepare: (AVPlayerItem, CoreDeck) async -> Bool
        /// Correction de sonie d'un titre (dB), d'après sa sonie mesurée ici.
        var gain: (Track, Double) -> Double
        /// B prend la suite : il joue déjà. A doit continuer de jouer (le moteur l'arrête lui-même).
        var take: (AVPlayer, Track, CoreDeck, Double) -> Void
        /// La fin de A s'entend encore (vrai), ou plus rien n'en reste (faux).
        var mixing: (Bool) -> Void
        /// Recharge le fichier d'un titre abîmé. Faux s'il n'y a rien à recharger.
        var reload: (Track) -> Bool = { _ in false }
    }
    var host: Host?

    private init() { Pace.watch() }

    // MARK: État

    private struct Job {
        let id = UUID()
        let key: String
        let scene: Scene
    }
    /// B et ce qu'il faut pour le lancer.
    private struct Ready {
        let player: AVPlayer
        let item: AVPlayerItem
        let deck: CoreDeck
        let gain: Double
        let startB: Double
        let entryA: Double
        let durationA: Double
        /// Instant du mix où B démarre (0, sauf quand il démarre en silence sous sa tête), et où il prend la suite.
        let from: Double
        let hand: Double?
        var session: CoreSession?
        var restB = 0.0
        /// Fichier de A presque fini à l'entrée de B : pas le temps de mesurer.
        var tight: Bool { hand == nil && MixTiming.tight(entryA: entryA, durationA: durationA) }
    }
    private var job: Job?
    /// Pourquoi l'enchaînement en préparation se fait sans mix.
    private var reason: String?
    /// Où en est la préparation (pour le journal).
    private var step = ""
    private var task: Task<Void, Never>?
    private var ready: Ready?
    private var plan: MixPlanInfo?
    /// Heure (horloge du système) du départ programmé de B.
    private var cued: CMTime?
    /// Position de A changée à la main : le départ programmé n'est plus bon.
    private var moved = false
    /// Enchaînement auquel on a renoncé : on ne réessaie pas en boucle.
    private var abandoned: String?
    private var retries = (key: "", count: 0)
    /// Mix impossible : on enchaîne au moins les deux titres sans blanc (l'enchaînement, et pourquoi).
    private var plain: (key: String, reason: String)?
    /// Enchaînement dont le titre suivant a déjà été rechargé.
    private var reloaded = ""
    /// Titres dont le fichier n'est pas encore sur l'iPhone (pour le journal).
    private var missing: (from: Track, to: Track, reason: String)?
    /// Veille sur le titre qui vient de prendre la suite : personne d'autre ne sait encore qu'il doit jouer.
    private var watch: Task<Void, Never>?
    /// A, qui joue encore quelques dixièmes de seconde après que B est devenu le titre en cours.
    private var outgoing: (player: AVPlayer, session: CoreSession?, shift: Double, rest: Double, entryA: Double, seam: Double)?
    private var lagA = 0.0
    /// Mix en cours après le passage de relais : ce que B porte encore.
    private var tail: (deck: CoreDeck, start: Double, end: Double)?
    private var lastTechnique = ""
    /// Durée du dernier mix : un court et un long alternent.
    private var lastLength = 0.0
    private var studying: Task<Void, Never>?

    /// B est parti (ou va partir d'ici une fraction de seconde) : la file ne peut plus changer ce titre-là.
    private var launched: Bool { cued.map { CMTimeCompare(Self.now, $0) >= 0 } ?? false }
    private static var now: CMTime { CMClockGetTime(CMClockGetHostTimeClock()) }

    // MARK: Appelé par le lecteur

    /// À chaque battement (0,5 s). `scene` vaut `nil` quand un mix n'a pas lieu d'être (répétition, minuteur, karaoké, AirPlay…).
    func tick(_ scene: Scene?, position: Double) {
        if let tail, position > tail.start + tail.end + 0.3 { endTail() }
        guard let scene else {
            cancel()
            return
        }
        let key = "\(scene.a.key)>\(scene.b.key)|\(mixAlbums)"
        if let job, job.key == key, job.scene.player === scene.player, job.scene.deck === scene.deck { return }
        if job != nil, launched { return }
        if abandoned == key { return }
        guard scene.a.file != nil, scene.b.file != nil else {
            cancel()
            missing = (scene.a.track, scene.b.track, scene.a.file == nil ? "titre en cours pas encore téléchargé en entier" : "titre suivant pas encore téléchargé")
            return
        }
        cancel()
        missing = nil
        if plain?.key != key { plain = nil }
        let made = Job(key: key, scene: scene)
        job = made
        task = Task { [weak self] in await self?.run(made) }
    }

    /// Analyse d'avance les titres qui arrivent, un à la fois, quand leur fichier est là.
    func study(_ sides: [Side]) {
        guard studying == nil else { return }
        let sides = sides.filter { $0.file != nil }
        guard !sides.isEmpty else { return }
        studying = Task { [weak self] in
            for side in sides {
                guard let file = side.file, !Task.isCancelled else { break }
                _ = await MixStudio.shared.study(side.track, key: side.key, file: file)
            }
            self?.studying = nil
        }
    }

    /// Seconde du titre qu'on entend vraiment quand son lecteur est à `position`.
    func heard(_ position: Double) -> Double {
        guard let plan, let ready, ready.session != nil else { return position }
        return plan.heard(at: position - lagA)
    }

    /// Le lecteur va être mis en pause. Si B joue déjà, il prend la main tout de suite.
    func willPause() {
        watch?.cancel()
        if let out = outgoing {
            // Pause pendant la couture : A s'arrête, B porte la suite dès la reprise.
            if let session = out.session, out.player.currentTime().seconds - out.entryA < out.seam {
                session.handOver(at: max(0, session.lastIn + out.shift), shift: out.shift, rest: out.rest)
            }
            out.player.pause()
            outgoing = nil
        }
        guard let ready, cued != nil else { return }
        // Tant que B est muet sous sa tête, A garde la main : tout reprendra d'ici.
        if launched, ready.hand == nil, ready.player.currentTime().seconds > ready.startB { finish(now: true) } else { uncue() }
    }

    /// Saut dans le titre en cours.
    func sought() {
        watch?.cancel()
        moved = true
        outgoing?.player.pause()
        outgoing = nil
        if launched { cancel() } else { uncue() }
        // Dans un mix déjà passé à B : la fin de A n'a plus de place ici.
        endTail()
    }

    /// Fin du fichier de A. Vrai si B joue ou va jouer dans l'instant : rien d'autre à faire.
    func trackEnded() -> Bool {
        guard let ready, cued != nil else {
            if let job { MixJournal.shared.add(from: job.scene.a.track, to: job.scene.b.track, plan: plan, outcome: "Pas de mix : pas prêt à temps (\(step))") }
            else if let missing { MixJournal.shared.add(from: missing.from, to: missing.to, plan: nil, outcome: "Pas de mix : \(missing.reason)") }
            missing = nil
            return false
        }
        if ready.player.timeControlStatus == .playing, ready.player.currentTime().seconds > ready.startB + 0.01 {
            finish(now: true)
            return true
        }
        // Départ programmé pour maintenant : le relais se fera tout seul, sinon le lecteur enchaîne à sa façon.
        guard let cued, CMTimeGetSeconds(CMTimeSubtract(cued, Self.now)) < 0.5 else { return false }
        Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(700))
            guard let self, let ready = self.ready, self.cued != nil else { return }
            if ready.player.timeControlStatus != .playing { ready.player.play() }
            self.finish(now: true)
        }
        return true
    }

    /// Le titre en cours s'arrête ou change pour une autre raison.
    func reset() {
        watch?.cancel()
        cancel()
        outgoing?.player.pause()
        outgoing = nil
        endTail()
    }

    /// Un second titre est prêt : c'est ce moteur qui décide de la fin de celui-ci.
    var isReady: Bool { ready != nil }

    // MARK: Déroulé

    private enum Stop: Error {
        case because(String)
        /// La position a changé : on refait un plan depuis là.
        case again
        case cancelled
    }

    private func alive(_ job: Job) throws {
        if Task.isCancelled || self.job?.id != job.id { throw Stop.cancelled }
    }

    private func pause(_ seconds: Double, _ job: Job) async throws {
        try? await Task.sleep(for: .seconds(seconds))
        try alive(job)
    }

    private func run(_ job: Job) async {
        do {
            try await mix(job)
        } catch Stop.because(let reason) {
            guard self.job?.id == job.id else { return }
            // Un raté passager (fichier occupé, son pas encore là) mérite un second essai s'il reste du temps.
            retries = retries.key == job.key ? (job.key, retries.count + 1) : (job.key, 1)
            let player = job.scene.player, left = (player.currentItem?.duration.seconds ?? 0) - player.currentTime().seconds
            // Fichier abîmé : on le recharge une fois, s'il reste largement le temps.
            let spoiled = if let file = job.scene.b.file { await MixStudio.shared.isSpoiled(file) } else { false }
            guard self.job?.id == job.id else { return }
            if spoiled, left > 90, reloaded != job.key, host?.reload(job.scene.b.track) == true {
                reloaded = job.key
                retries = (job.key, 0)
                cancel()
                return
            }
            if retries.count < 3, left > 40 {
                cancel()
                return
            }
            // Plus de mix possible : le titre suivant partira quand même à la dernière note, sans blanc.
            if plain?.key != job.key, left > 4 {
                plain = (job.key, "Pas de mix : \(reason)")
                cancel()
                return
            }
            MixJournal.shared.add(from: job.scene.a.track, to: job.scene.b.track, plan: plan, outcome: "Pas de mix : \(reason)")
            abandoned = job.key
            cancel()
        } catch Stop.again {
            guard self.job?.id == job.id else { return }
            retries = retries.key == job.key ? (job.key, retries.count + 1) : (job.key, 1)
            if retries.count > 4 { abandoned = job.key }
            cancel()
        } catch {}
    }

    private func mix(_ job: Job) async throws {
        let scene = job.scene, a = scene.a, b = scene.b, player = scene.player, studio = MixStudio.shared
        guard let fileA = a.file, let fileB = b.file, let host else { return }
        // Un album écouté dans l'ordre s'enchaîne tel quel : rien à analyser.
        if scene.sameAlbum, !mixAlbums { return try await follow(job, "Album écouté dans l'ordre : enchaîné sans mix") }
        if let plain, plain.key == job.key { return try await follow(job, plain.reason) }
        step = Pace.hidden ? "analyse, app en arrière-plan" : "analyse"
        guard let studies = try await studies(job, a, fileA, b, fileB) else { return try await follow(job, "Pas de mix : pas prêt à temps (\(step))") }
        guard let studyB = studies.b else { throw Stop.because("le titre suivant n'a pas pu être analysé\(await studio.why(fileB))") }
        guard let studyA = studies.a else { throw Stop.because("le titre en cours n'a pas pu être analysé\(await studio.why(fileA))") }

        let gainB = host.gain(b.track, studyB.loudness)
        var request = MixRequest(style: "auto")
        request.sameAlbum = scene.sameAlbum
        request.mixAlbums = mixAlbums
        request.gainA = scene.gainA
        request.gainB = gainB
        request.last = lastTechnique
        request.lastLength = lastLength
        request.lyricsA = studyA.lyrics
        request.lyricsB = studyB.lyrics
        request.instrumentalA = studyA.instrumental
        request.instrumentalB = studyB.instrumental
        // Le temps de rendre et de préparer.
        request.from = player.currentTime().seconds + 8
        guard var chosen = await studio.plan(studyA, studyB, request) else { throw Stop.because("analyse illisible") }
        try alive(job)

        // Position des titres : calée sur le son lui-même, pas sur ce qu'annonce le fichier.
        step = "calage"
        lagA = try await calibrate(scene.deck, file: fileA, player: player, job: job)
        if chosen.info.aLead < player.currentTime().seconds + 3 {
            request.from = player.currentTime().seconds + 6
            guard let again = await studio.plan(studyA, studyB, request) else { throw Stop.because("analyse illisible") }
            try alive(job)
            chosen = again
        }
        plan = chosen.info
        let info = chosen.info
        step = "rendu"
        // Sans mix (album, titres trop courts…) : B part à la dernière note de A, sans blanc.
        let entry = info.mixes ? info.aLead + info.lead : studyA.duration
        while (info.mixes ? info.aLead : entry) - player.currentTime().seconds > 45 { try await pause(1, job) }

        let from = info.mixes ? MixTiming.start(hand: info.hand ?? 0, bHand: info.bHand ?? 0) : 0
        var made = try await load(b, file: fileB, start: info.mixes ? info.bOrigin + from : 0, gain: gainB, entry: entry + from + lagA, duration: studyA.duration + lagA, from: from, hand: info.mixes ? info.hand : nil, job: job)
        if info.mixes {
            let rateA = scene.deck.rate, rateB = made.deck.rate
            guard rateA > 0, rateB > 0 else { throw Stop.because("format audio non pris en charge") }
            guard let pcm = await studio.pcm(fileA, rate: rateA, from: chosen.firstNeeded - 1, to: min(chosen.lastNeeded + 1, studyA.duration)) else { throw Stop.because("fin du titre illisible") }
            let need = chosen.neededB
            guard let pcmB = await studio.pcm(fileB, rate: rateB, from: need.from, to: min(need.to, studyB.duration)) else { throw Stop.because("début du titre suivant illisible") }
            var farB: PCM?
            if let far = chosen.farB {
                farB = await studio.pcm(fileB, rate: rateB, from: far.from, to: min(far.to, studyB.duration))
                guard farB != nil else { throw Stop.because("passage du titre suivant illisible") }
            }
            try alive(job)
            guard let session = await studio.session(plan: chosen, pcm: pcm, pcmB: pcmB, farB: farB, rateA: rateA, rateB: rateB, gainA: scene.gainA, gainB: gainB) else { throw Stop.because("rendu impossible") }
            try alive(job)
            // Trop tard pour une jonction propre : on ne force pas.
            guard player.currentTime().seconds < info.aLead + lagA - 0.6 else { throw Stop.again }
            made.session = session
            made.deck.setIn(session)
            scene.deck.setOut(session)
        }
        ready = made
        step = "départ du second titre"
        // Mis en pause pendant que B était encore muet : il repart avec A.
        var again = false
        repeat {
            try await launch(job, dirty: again)
            again = true
        } while try await !relay(job, file: fileB)
    }

    /// Les deux analyses. `nil` : elles ne seront pas prêtes avant la fin du titre (elles continuent, pour la prochaine fois).
    private func studies(_ job: Job, _ a: Side, _ fileA: URL, _ b: Side, _ fileB: URL) async throws -> Studies? {
        let found = Studies(), player = job.scene.player
        Task {
            // B d'abord : il servira aussi au mix d'après.
            found.b = await MixStudio.shared.study(b.track, key: b.key, file: fileB)
            if found.b != nil { found.a = await MixStudio.shared.study(a.track, key: a.key, file: fileA) }
            found.done = true
        }
        while !found.done {
            let length = player.currentItem?.duration.seconds ?? 0
            if length > 0, length - player.currentTime().seconds < 14 { return nil }
            try await pause(0.1, job)
        }
        return found
    }
    private final class Studies { var a: MixStudio.Study?, b: MixStudio.Study?, done = false }

    /// Sans mix : B part à la dernière note de A, sans blanc et sans rien analyser.
    private func follow(_ job: Job, _ reason: String) async throws {
        let scene = job.scene, player = scene.player
        guard let fileA = scene.a.file, let fileB = scene.b.file, let host else { return }
        step = "enchaînement sans mix"
        self.reason = reason
        guard let length = await MixStudio.shared.length(fileA) else { throw Stop.because("durée du titre inconnue") }
        try alive(job)
        while length - player.currentTime().seconds > 45 { try await pause(1, job) }
        do { lagA = try await calibrate(scene.deck, file: fileA, player: player, job: job, within: length - 8) } catch Stop.because { lagA = 0 }
        // Sonie inconnue ici : sans celle du serveur, le titre garde son volume, comme hors AutoMix.
        ready = try await load(scene.b, file: fileB, start: 0, gain: host.gain(scene.b.track, -100), entry: length + lagA, duration: length + lagA, from: 0, hand: nil, job: job)
        var again = false
        repeat {
            try await launch(job, dirty: again)
            again = true
        } while try await !relay(job, file: fileB)
    }

    /// Lecteur de B, en tampon, placé sur son point d'entrée.
    private func load(_ side: Side, file: URL, start: Double, gain: Double, entry: Double, duration: Double, from: Double, hand: Double?, job: Job) async throws -> Ready {
        let item = AVPlayerItem(asset: AVURLAsset(url: file)), deck = CoreDeck()
        deck.setGain(gain)
        let player = AVPlayer(playerItem: item)
        // Départ à une heure précise : pas d'attente « intelligente ».
        player.automaticallyWaitsToMinimizeStalling = false
        player.volume = 1
        guard await host?.prepare(item, deck) == true else { throw Stop.because("traitement audio indisponible") }
        for _ in 0..<200 where item.status != .readyToPlay {
            if item.status == .failed { throw Stop.because("titre suivant illisible") }
            try await pause(0.05, job)
        }
        guard item.status == .readyToPlay else { throw Stop.because("titre suivant illisible") }
        _ = await player.seek(to: CMTime(seconds: start, preferredTimescale: 48_000), toleranceBefore: .zero, toleranceAfter: .zero)
        deck.listen()
        _ = await player.preroll(atRate: 1)
        try alive(job)
        for _ in 0..<40 where deck.rate == 0 { try await pause(0.05, job) }
        return Ready(player: player, item: item, deck: deck, gain: gain, startB: start, entryA: entry, durationA: duration, from: from, hand: hand)
    }

    /// Mesure le décalage entre ce que joue le lecteur et ce que lit l'atelier, sur un court extrait.
    private func calibrate(_ deck: CoreDeck, file: URL, player: AVPlayer, job: Job, within limit: Double = .infinity) async throws -> Double {
        for _ in 0..<6 where player.currentTime().seconds < limit {
            while player.timeControlStatus != .playing { try await pause(0.5, job) }
            let from = player.currentTime().seconds
            deck.listen()
            for _ in 0..<30 where !deck.heard { try await pause(0.1, job) }
            guard deck.heard, deck.rate > 0 else {
                if deck.position == nil { throw Stop.because("iOS ne donne pas la position du son") }
                continue
            }
            let to = max(player.currentTime().seconds, deck.position ?? 0)
            if to - from < 20, let pcm = await MixStudio.shared.pcm(file, rate: deck.rate, from: from - 1.5, to: to + 2), let found = deck.measure(pcm, window: 0.6) {
                try alive(job)
                deck.setLag(found.lag)
                deck.setScale(found.scale)
                return found.lag
            }
            // Passage trop calme ou trop répétitif : un peu plus loin.
            try await pause(3, job)
        }
        throw Stop.because("le son du lecteur ne correspond pas au fichier")
    }

    /// Programme B pour qu'il entre à l'instant exact, et recommence si A est mis en pause ou déplacé entre-temps.
    private func launch(_ job: Job, dirty replace: Bool) async throws {
        guard let ready else { throw Stop.cancelled }
        let a = job.scene.player, b = ready.player
        // B muet : on peut le relancer jusqu'à ce qu'il tombe juste, en corrigeant l'écart mesuré.
        let silent = ready.hand != nil, tries = silent ? 3 : 2
        var dirty = replace, failures = 0, nudge = 0.0
        while true {
            try alive(job)
            guard a.timeControlStatus == .playing else {
                if cued != nil { uncue() }
                dirty = dirty || moved
                try await pause(0.2, job)
                continue
            }
            moved = false
            var late = 0.0
            switch MixTiming.next(left: ready.entryA - a.currentTime().seconds, dirty: dirty, patience: max(2.5, (ready.hand ?? 0) - ready.from)) {
            case .wait(let seconds):
                try await pause(max(0.05, seconds), job)
                continue
            case .missed:
                throw Stop.again
            case .cue(let value):
                late = value
            }
            if dirty || late > 0 {
                b.pause()
                _ = await b.seek(to: CMTime(seconds: max(0, ready.startB + late + nudge), preferredTimescale: 48_000), toleranceBefore: .zero, toleranceAfter: .zero)
                _ = await b.preroll(atRate: 1)
                try alive(job)
            }
            let left = ready.entryA + late - a.currentTime().seconds
            guard left > 0.05, a.timeControlStatus == .playing, !moved else {
                dirty = true
                continue
            }
            let at = CMTimeAdd(Self.now, CMTime(seconds: left, preferredTimescale: 1_000_000_000))
            b.setRate(1, time: CMTime(seconds: max(0, ready.startB + late + nudge), preferredTimescale: 48_000), atHostTime: at)
            cued = at
            // Fichier de A presque fini à cet instant : le relais est fixé d'avance, sans attendre la mesure.
            if let session = ready.session, ready.tight { session.handOver(at: 0.05, shift: 0, rest: 0) }
            while cued != nil, CMTimeGetSeconds(CMTimeSubtract(Self.now, at)) < 0.2 {
                try await pause(0.05, job)
                // A s'est arrêté, ou a pris du retard sur l'heure prévue (mais pas parce que son fichier est fini).
                if !launched, a.currentTime().seconds < ready.durationA - 0.08, a.timeControlStatus != .playing || abs((ready.entryA + late - a.currentTime().seconds) - CMTimeGetSeconds(CMTimeSubtract(at, Self.now))) > 0.08 { uncue() }
            }
            guard cued != nil else {
                dirty = true
                continue
            }
            if b.timeControlStatus == .playing, b.currentTime().seconds > ready.startB + late + nudge + 0.02 {
                if ready.session == nil || ready.tight { return }
                let off = measure(ready, a)
                if failures >= tries || abs(off) < (silent ? MixTiming.silentShift : MixTiming.maxShift) { return }
                if silent, abs(off) < 0.3 { nudge += off }
            }
            failures += 1
            uncue()
            dirty = true
            if failures > tries { throw Stop.because("le titre suivant n'est pas parti à l'heure") }
        }
    }

    /// Mesure l'écart réel entre les deux lecteurs, passe la fin de A à B, puis B devient le titre en cours. Faux si B a été
    /// arrêté entre-temps.
    private func relay(_ job: Job, file: URL) async throws -> Bool {
        guard var ready else { throw Stop.cancelled }
        if ready.session != nil, !ready.tight {
            // Décalage propre au fichier de B, s'il en a un.
            if ready.deck.heard, let pcm = await MixStudio.shared.pcm(file, rate: ready.deck.rate, from: ready.startB - 1, to: ready.startB + 3) {
                try alive(job)
                if let found = ready.deck.measure(pcm, window: 0.1) { ready.restB = -found.lag }
                self.ready = ready
            }
            try alive(job)
        }
        guard cued != nil else { return false }
        finish(now: false)
        return true
    }

    private func measure(_ ready: Ready, _ a: AVPlayer) -> Double {
        let reads = (0..<6).map { _ in (a0: a.currentTime().seconds, b: ready.player.currentTime().seconds, a1: a.currentTime().seconds) }
        return MixTiming.shift(reads, entryA: ready.entryA, startB: ready.startB) ?? 0
    }

    /// Le relais proprement dit. `now` : pause ou fin de fichier, il n'y a plus rien à attendre de A.
    private func finish(now: Bool) {
        guard let job, let ready, let host else { return }
        let a = job.scene.player, info = plan
        var shift = 0.0, seam = 0.0
        if let session = ready.session, !ready.tight {
            shift = measure(ready, a)
            if abs(shift) > 0.5 { shift = 0 }
            seam = if let hand = ready.hand, !now { MixTiming.seam(lastOut: session.lastOut, lastIn: session.lastIn, shift: shift, hand: hand) } else { MixTiming.seam(lastOut: now ? 0 : session.lastOut, lastIn: session.lastIn, shift: shift) }
            session.handOver(at: seam, shift: shift, rest: ready.restB)
        }
        MixJournal.shared.add(from: job.scene.a.track, to: job.scene.b.track, plan: info, outcome: info?.mixes == true ? "Joué (écart entre lecteurs : \(Int((abs(shift) * 1000).rounded())) ms)" : reason ?? "Enchaîné sans mix")
        lastTechnique = info?.mixes == true ? info?.technique ?? "" : ""
        if let info, info.mixes { lastLength = info.length }
        self.job = nil
        self.ready = nil
        plan = nil
        reason = nil
        cued = nil
        lagA = 0
        // Ce fil appartient au mix terminé : rien ne l'interrompt, il n'a plus rien à faire.
        task = nil
        host.take(ready.player, job.scene.b.track, ready.deck, ready.gain)
        if let session = ready.session, let info {
            tail = (ready.deck, ready.startB - ready.from, session.end)
            playing = info
            host.mixing(true)
        }
        keep(ready.player, for: max(8, (ready.session?.end ?? 0) + 3))
        guard !now else {
            a.pause()
            return
        }
        // A joue encore jusqu'à la couture ; il s'arrête une fois muet, sans que rien ne s'entende.
        let zero = ready.entryA - ready.from, turns = Int((max(0, seam - ready.from) + 4) / 0.08)
        outgoing = (a, ready.session, shift, ready.restB, zero, seam)
        Task { [weak self] in
            for _ in 0..<turns {
                try? await Task.sleep(for: .milliseconds(80))
                if a.timeControlStatus != .playing || a.currentTime().seconds - zero > seam + 0.2 { break }
            }
            a.pause()
            if self?.outgoing?.player === a { self?.outgoing = nil }
        }
    }

    /// Sans attente « intelligente », un lecteur dont le tampon se vide (disque lent, app en arrière-plan) s'arrête et ne repart
    /// jamais. On le relance, puis on lui rend son réglage normal une fois le mix fini. Une vraie pause annule cette veille.
    private func keep(_ player: AVPlayer, for seconds: Double) {
        watch?.cancel()
        watch = Task {
            var still = 0
            for _ in 0..<Int(seconds / 0.1) {
                try? await Task.sleep(for: .milliseconds(100))
                if Task.isCancelled { return }
                still = player.timeControlStatus == .playing ? 0 : still + 1
                // Le temps qu'une interruption (appel) s'annonce.
                if still == 6 { player.play() } else if still > 20 { return }
            }
            player.automaticallyWaitsToMinimizeStalling = true
        }
    }

    private func uncue() {
        guard cued != nil else { return }
        cued = nil
        ready?.player.pause()
    }

    private func cancel() {
        task?.cancel()
        task = nil
        uncue()
        if let ready {
            ready.player.pause()
            // A revient à sa lecture normale, en fondu. Le rendu part avec lui, ou au prochain mix.
            ready.session?.release()
        }
        job = nil
        ready = nil
        plan = nil
        reason = nil
        lagA = 0
    }

    private func endTail() {
        tail?.deck.setIn(nil)
        tail = nil
        guard playing != nil else { return }
        playing = nil
        host?.mixing(false)
    }
}
