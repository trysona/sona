import Foundation

/// Les calculs d'heure du passage de relais, à part du lecteur pour être vérifiés sans iPhone (automix/tests/swift).
enum MixTiming {
    /// Au-delà, le second titre est relancé à la bonne place plutôt que rattrapé en douceur.
    static let maxShift = 0.045
    /// Marge pour préparer un départ.
    static let cueMargin = 0.6

    enum Next: Equatable {
        /// Trop tôt : revenir voir dans `seconds`.
        case wait(Double)
        /// Programmer le second titre, `late` secondes après son point d'entrée (0 : à l'heure).
        case cue(late: Double)
        /// Le point d'entrée est passé depuis trop longtemps.
        case missed
    }

    /// `left` : secondes avant l'entrée du second titre. `dirty` : il doit d'abord être replacé.
    static func next(left: Double, dirty: Bool) -> Next {
        if left > 6 { return .wait(min(2, left - 5)) }
        if left < -2.5 { return .missed }
        return left < (dirty ? cueMargin : 0.25) ? .cue(late: cueMargin - left) : .cue(late: 0)
    }

    /// Lectures alternées des deux positions (premier, second, premier) : le couple le plus serré donne l'écart entre les deux.
    /// Renvoie de combien le premier est en avance sur le second, tous deux ramenés à l'instant du mix.
    static func shift(_ reads: [(a0: Double, b: Double, a1: Double)], entryA: Double, startB: Double) -> Double? {
        guard let best = reads.min(by: { $0.a1 - $0.a0 < $1.a1 - $1.a0 }), best.a1 >= best.a0 else { return nil }
        return ((best.a0 + best.a1) / 2 - entryA) - (best.b - startB)
    }

    /// Instant du passage de relais : après tout ce que les deux lecteurs ont déjà calculé d'avance.
    static func seam(lastOut: Double, lastIn: Double, shift: Double) -> Double { max(lastOut, lastIn + shift, 0) + 0.12 }

    /// Le premier fichier s'arrête-t-il trop tôt pour mesurer avant de passer le relais ?
    static func tight(entryA: Double, durationA: Double) -> Bool { durationA - entryA < 1.6 }
}
