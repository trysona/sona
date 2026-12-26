import SwiftUI

/// Ce qui fait vivre `EchoField` sans redessiner l'écran autour : début de l'entrée et battements en cours.
final class EchoState {
    /// `nil` tant que l'animation d'ouverture cache l'écran.
    var start: Date?
    private(set) var beats: [(at: Date, force: Double)] = []

    /// Une onde part du « S » : frappe au clavier (faible), bouton ou réussite (forte).
    func beat(_ force: Double = 1) {
        let now = Date()
        beats = beats.filter { now.timeIntervalSince($0.at) < 1.6 }.suffix(5) + [(now, force)]
    }
}

/// Le décor de la connexion : le « S » de Sona et son écho, des contours parallèles d'où la lumière part comme une onde
/// sonore. `k` va de 0 (accueil : grand « S » à droite) à 1 (formulaire : petit « S » en haut à droite).
struct EchoField: View, Animatable {
    let state: EchoState
    var k: CGFloat
    var topInset: CGFloat
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var animatableData: CGFloat {
        get { k }
        set { k = newValue }
    }

    /// Côté du « S » dans lequel les contours sont calculés, une fois pour toutes.
    private static let side: CGFloat = 190
    private static let mark = SonaMark().path(in: CGRect(x: 0, y: 0, width: side, height: side))
    private static let rings: [Path] = {
        var offset: CGFloat = 0
        return (0..<13).map { i in
            offset += 13 + CGFloat(i) * 1.8
            let thick = mark.cgPath.copy(strokingWithWidth: offset * 2, lineCap: .round, lineJoin: .round, miterLimit: 10)
            return outline(thick.union(mark.cgPath, using: .winding))
        }
    }()

    /// Le bord extérieur seul : les boucles intérieures du tracé épaissi se croiseraient.
    private static func outline(_ path: CGPath) -> Path {
        var parts: [Path] = []
        Path(path).forEach { element in
            if case .move = element { parts.append(Path()) }
            guard let last = parts.indices.last else { return }
            switch element {
            case .move(let to): parts[last].move(to: to)
            case .line(let to): parts[last].addLine(to: to)
            case .quadCurve(let to, let control): parts[last].addQuadCurve(to: to, control: control)
            case .curve(let to, let first, let second): parts[last].addCurve(to: to, control1: first, control2: second)
            case .closeSubpath: parts[last].closeSubpath()
            }
        }
        return parts.max { $0.boundingRect.width < $1.boundingRect.width } ?? Path(path)
    }

    static func markFrame(in size: CGSize, topInset: CGFloat, k: CGFloat) -> CGRect {
        let big = min(size.width * 0.485, 230)
        let side = big + (44 - big) * k
        let from = CGPoint(x: size.width * 0.665, y: size.height * 0.245)
        let to = CGPoint(x: size.width - 24 - 22, y: topInset + 12 + 22)
        let center = CGPoint(x: from.x + (to.x - from.x) * k, y: from.y + (to.y - from.y) * k)
        return CGRect(x: center.x - side / 2, y: center.y - side / 2, width: side, height: side)
    }

    var body: some View {
        TimelineView(.animation(paused: reduceMotion)) { timeline in
            Canvas { context, size in
                draw(in: context, size: size, now: timeline.date)
            }
        }
        .accessibilityHidden(true)
    }

    private func draw(in base: GraphicsContext, size: CGSize, now: Date) {
        let t = reduceMotion ? 3 : state.start.map { now.timeIntervalSince($0) } ?? -1
        guard t > 0 else { return }
        let beats = state.beats.map { (age: now.timeIntervalSince($0.at), force: $0.force) }
        let kick = beats.reduce(0) { $0 + $1.force * exp(-$1.age * 7) }
        let frame = Self.markFrame(in: size, topInset: topInset, k: k)
        let born = Self.eased(t / 0.9)
        let breathe = 1 + 0.012 * sin(t * 1.6) + 0.035 * min(1, kick)
        let scale = frame.width / Self.side * CGFloat(breathe * (0.82 + 0.18 * born))

        var halo = base
        halo.opacity = born * (0.8 + 0.4 * min(1, kick))
        let reach = frame.width * 1.5
        halo.fill(
            Path(CGRect(x: frame.midX - reach, y: frame.midY - reach, width: reach * 2, height: reach * 2)),
            with: .radialGradient(Gradient(colors: [.white.opacity(0.14), .clear]), center: CGPoint(x: frame.midX, y: frame.midY), startRadius: 0, endRadius: reach)
        )

        var context = base
        context.translateBy(x: frame.midX, y: frame.midY)
        context.scaleBy(x: scale, y: scale)
        context.translateBy(x: -Self.side / 2, y: -Self.side / 2)
        let middle = CGPoint(x: Self.side / 2, y: Self.side / 2)

        for (i, ring) in Self.rings.enumerated() {
            let u = Double(i + 1) / Double(Self.rings.count + 1)
            let appear = Self.eased((t - 0.15 - Double(i) * 0.055) / 0.8)
            guard appear > 0 else { break }
            // Une onde lente en continu, et une par battement.
            var light = 0.5 * pow(max(0, cos((u * 1.5 - t * 0.2) * 2 * .pi)), 6)
            for beat in beats where beat.age < 1.6 {
                let gap = u - beat.age * 1.05
                light += beat.force * exp(-gap * gap / 0.009) * (1 - beat.age / 1.6)
            }
            var layer = context
            layer.opacity = min(1, (0.17 + light) * pow(1 - u, 0.8) * appear * (1 - 0.3 * Double(k)))
            layer.stroke(
                ring,
                with: .conicGradient(Self.metal, center: middle, angle: .radians(t * 0.35 - 2.2)),
                lineWidth: (1.1 + 0.9 * min(1, light)) / scale
            )
        }

        // Le bas de l'écran reste au texte.
        base.fill(
            Path(CGRect(x: 0, y: size.height * 0.4, width: size.width, height: size.height * 0.6)),
            with: .linearGradient(Gradient(colors: [Tone.background.opacity(0), Tone.background]), startPoint: CGPoint(x: 0, y: size.height * 0.4), endPoint: CGPoint(x: 0, y: size.height * 0.64))
        )

        context.opacity = born
        context.fill(Self.mark, with: .linearGradient(
            Gradient(colors: [.white, Color(hex: 0xC4C3CC), Color(hex: 0xF0F0F4)]), startPoint: .zero, endPoint: CGPoint(x: Self.side, y: Self.side)
        ))
        // Un reflet traverse le « S » de temps en temps.
        let sweep = CGFloat((t / 5).truncatingRemainder(dividingBy: 1)) * 3.2 - 0.6
        let at = Self.side * sweep
        context.fill(Self.mark, with: .linearGradient(
            Gradient(colors: [.white.opacity(0), .white.opacity(0.9), .white.opacity(0)]),
            startPoint: CGPoint(x: at - 45, y: at - 45), endPoint: CGPoint(x: at + 45, y: at + 45)
        ))
    }

    private static let metal = Gradient(stops: [
        .init(color: .white, location: 0), .init(color: .white.opacity(0.3), location: 0.18), .init(color: .white.opacity(0.65), location: 0.45),
        .init(color: .white.opacity(0.18), location: 0.7), .init(color: .white, location: 1),
    ])

    private static func eased(_ value: Double) -> Double { 1 - pow(1 - min(1, max(0, value)), 3) }
}
