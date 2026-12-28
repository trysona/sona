import Foundation

// Pont vers le cœur C++ commun à iOS, Android et l'outil hors ligne (automix/core). Ces classes ne font que tenir
// les pointeurs : elles se libèrent toutes seules, et passent d'un fil à l'autre sans copie.

/// Façon d'enchaîner choisie par le cœur, avec ses raisons. Mêmes noms que `Plan::json` (docs/AUTOMIX_SPEC.md).
struct MixPlanInfo: Decodable, Equatable {
    struct Node: Decodable, Equatable { var t: Double; var a: Double }
    struct Other: Codable, Equatable { var technique: String; var score: Double }

    var technique: String
    var label: String
    /// Style choisi d'après les deux titres : soft, normal ou energetic.
    var style: String?
    var beatMatched: Bool
    var score: Double
    var aLead: Double
    var aEntry: Double
    var bStart: Double
    var lead: Double
    var length: Double
    var swap: Double
    var tempo: Double
    var bars: Double
    var scores: [String: Double]
    var map: [Node]
    var reasons: [String]
    var others: [Other]
    /// Le début du second titre est rendu avec la fin du premier jusqu'à l'instant `hand` du mix ; son lecteur prend alors
    /// la suite à la seconde `bHand`. Absents si le premier fichier s'arrête trop tôt.
    var hand: Double?
    var bHand: Double?
    var headTempo: Double?
    var introBars: Double?
    var introTimes: Double?
    var loopBars: Double?

    var headed: Bool { hand != nil && bHand != nil }
    /// Seconde du second titre, à vitesse normale, qui correspond à l'instant 0 du mix pour son lecteur.
    var bOrigin: Double { if let hand, let bHand { bHand - hand } else { bStart } }

    var mixes: Bool { technique != "none" }

    /// Seconde du premier titre qu'on entend quand son lecteur est à `position` : la fin du titre glisse vers le tempo du
    /// suivant, le lecteur, lui, avance à vitesse normale.
    func heard(at position: Double) -> Double {
        guard mixes, position > aLead, let first = map.first else { return position }
        let t = position - aLead - lead
        // Après l'entrée du second titre, le temps avance, même quand la fin du premier est répétée.
        if t >= 0 { return aEntry + t }
        var previous = first
        for node in map.dropFirst() {
            if t < node.t {
                guard node.t > previous.t else { return node.a }
                return previous.a + (node.a - previous.a) * max(0, t - previous.t) / (node.t - previous.t)
            }
            previous = node
        }
        return previous.a
    }
}

/// Ce que l'app demande au cœur.
struct MixRequest: Encodable {
    struct Line: Codable { var time: Double; var length: Int }
    var style: String
    var sameAlbum = false
    var mixAlbums = false
    var from = 0.0
    var gainA = 0.0
    var gainB = 0.0
    var last = ""
    var lastLength = 0.0
    var lyricsA: [Line] = []
    var lyricsB: [Line] = []
    var instrumentalA = false
    var instrumentalB = false
}

private func take(_ text: UnsafeMutablePointer<CChar>?) -> String? {
    guard let text else { return nil }
    defer { am_free(text) }
    return String(cString: text)
}

final class CoreVoice: @unchecked Sendable {
    fileprivate let pointer: OpaquePointer
    /// Le modèle de voix livré avec l'app (`yamnet-voice.bin`).
    static let shared: CoreVoice? = {
        guard let url = Bundle.main.url(forResource: "yamnet-voice", withExtension: "bin"), let data = try? Data(contentsOf: url) else { return nil }
        return CoreVoice(data)
    }()
    init?(_ data: Data) {
        guard let made = data.withUnsafeBytes({ am_voice_load($0.baseAddress, $0.count) }) else { return nil }
        pointer = made
    }
    deinit { am_voice_free(pointer) }
}

/// Analyse d'un titre, bloc par bloc. Un seul fil à la fois.
final class CoreAnalyzer {
    private var pointer: OpaquePointer?
    init?(rate: Double, channels: Int, voice: CoreVoice?) {
        pointer = am_analyzer_new(rate, Int32(channels), voice?.pointer)
        if pointer == nil { return nil }
    }
    deinit { if let pointer { _ = take(am_analyzer_finish(pointer, true)) } }
    func push(_ samples: UnsafePointer<Float>, frames: Int) { am_analyzer_push(pointer, samples, Int32(frames)) }
    /// `pace` : le calcul se fait en plusieurs fois quand l'app n'est pas à l'écran.
    func finish(_ pace: Pace) -> String? {
        defer { pointer = nil }
        am_analyzer_set_rest(pointer, { Unmanaged<Pace>.fromOpaque($0!).takeUnretainedValue().rest() }, Unmanaged.passUnretained(pace).toOpaque())
        return withExtendedLifetime(pace) { take(am_analyzer_finish(pointer, false)) }
    }
}

final class CorePlan: @unchecked Sendable {
    fileprivate let pointer: OpaquePointer
    let info: MixPlanInfo
    init?(_ a: String, _ b: String, _ request: MixRequest) {
        guard let data = try? JSONEncoder().encode(request), let made = am_plan_new(a, b, String(decoding: data, as: UTF8.self)) else { return nil }
        guard let json = take(am_plan_json(made)), let info = try? JSONDecoder().decode(MixPlanInfo.self, from: Data(json.utf8)) else {
            am_plan_free(made)
            return nil
        }
        pointer = made
        self.info = info
    }
    deinit { am_plan_free(pointer) }
    /// Première et dernière position du premier titre dont le rendu a besoin.
    var firstNeeded: Double { am_plan_start_position(pointer) }
    var lastNeeded: Double { am_plan_end_position(pointer) }
    /// Passage du second titre à décoder : sa tête, et de quoi prévoir le volume du mix.
    var neededB: (from: Double, to: Double) { (am_plan_b_need_from(pointer), am_plan_b_need_to(pointer)) }
    /// Passage emprunté plus loin dans le second titre, à décoder à part.
    var farB: (from: Double, to: Double)? {
        let from = am_plan_b_far_from(pointer), to = am_plan_b_far_to(pointer)
        return to > from ? (from, to) : nil
    }
}

/// Un morceau de son décodé : stéréo entrelacée, premier échantillon à `origin` secondes.
struct PCM: Sendable {
    var samples: [Float]
    var origin: Double
    var rate: Double
    var frames: Int { samples.count / 2 }
}

final class CoreStem: @unchecked Sendable {
    fileprivate let pointer: OpaquePointer
    init?(plan: CorePlan, pcm: PCM, rate: Double) {
        guard let made = pcm.samples.withUnsafeBufferPointer({
            am_stem_render(plan.pointer, $0.baseAddress, $0.count / 2, pcm.origin, pcm.rate, rate, nil)
        }) else { return nil }
        pointer = made
    }
    deinit { am_stem_free(pointer) }
    /// Ajoute le début du second titre. À faire avant de créer la session.
    func addHead(plan: CorePlan, pcm: PCM, far: PCM? = nil, rate: Double) -> Bool {
        let other = far?.samples ?? []
        return pcm.samples.withUnsafeBufferPointer { near in
            other.withUnsafeBufferPointer { am_stem_add_head(pointer, plan.pointer, near.baseAddress, near.count / 2, pcm.origin, $0.baseAddress, $0.count / 2, far?.origin ?? 0, pcm.rate, rate, nil) }
        }
    }
}

final class CoreSession: @unchecked Sendable {
    fileprivate let pointer: OpaquePointer
    init?(plan: CorePlan, out: CoreStem, into: CoreStem, rate: Double, gainA: Double, gainB: Double) {
        guard let made = am_session_new(plan.pointer, out.pointer, into.pointer, rate, gainA, gainB) else { return nil }
        pointer = made
    }
    deinit { am_session_free(pointer) }
    /// Prévoit la baisse de volume qui évite toute saturation. À faire avant de brancher la session.
    func protect(plan: CorePlan, pcm: PCM) -> Bool {
        pcm.samples.withUnsafeBufferPointer { am_session_protect(pointer, plan.pointer, $0.baseAddress, $0.count / 2, pcm.origin, pcm.rate, nil) }
    }
    var end: Double { am_session_end(pointer) }
    var lastOut: Double { am_session_last_out(pointer) }
    var lastIn: Double { am_session_last_in(pointer) }
    func handOver(at time: Double, shift: Double, rest: Double) { am_session_hand_over(pointer, time, shift, rest) }
    func release() { am_session_release(pointer) }
}

/// Branchement d'un titre : appelé par son traitement audio (`tapProcess`), réglé par `MixEngine`.
final class CoreDeck: @unchecked Sendable {
    private let pointer: OpaquePointer
    init() { pointer = am_deck_new() }
    deinit { am_deck_free(pointer) }

    // Fil de l'app.
    func setOut(_ session: CoreSession?) { am_deck_set_out(pointer, session?.pointer) }
    func setIn(_ session: CoreSession?) { am_deck_set_in(pointer, session?.pointer) }
    func setGain(_ decibels: Double) { am_deck_set_gain(pointer, decibels) }
    func setLag(_ seconds: Double) { am_deck_set_lag(pointer, seconds) }
    func setScale(_ scale: Double) { am_deck_set_scale(pointer, scale) }
    /// Cadence du son qui passe ici, 0 tant qu'il n'a pas de format utilisable.
    var rate: Double { am_deck_rate(pointer) }
    /// Dernière position vue, `nil` si iOS ne la donne pas.
    var position: Double? { let p = am_deck_position(pointer); return p.isFinite ? p : nil }
    func listen() { am_deck_listen(pointer) }
    var heard: Bool { am_deck_heard(pointer) }
    /// Décalage entre ce lecteur et le fichier décodé, et niveau du son. `nil` si l'extrait ne correspond pas.
    func measure(_ pcm: PCM, window: Double) -> (lag: Double, scale: Double)? {
        var lag = 0.0, scale = 1.0
        let ok = pcm.samples.withUnsafeBufferPointer { am_deck_measure(pointer, $0.baseAddress, $0.count / 2, pcm.origin, pcm.rate, window, &lag, &scale) }
        return ok ? (lag, scale) : nil
    }

    // Fil audio.
    func prepare(rate: Double) { am_deck_prepare(pointer, rate) }
    @inline(__always)
    func process(at position: Double, left: UnsafeMutablePointer<Float>, right: UnsafeMutablePointer<Float>, frames: Int, rate: Double) {
        am_deck_process(pointer, position, left, right, 1, Int32(frames), rate)
    }
}
