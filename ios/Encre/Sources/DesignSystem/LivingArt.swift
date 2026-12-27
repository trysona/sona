import SwiftUI

/// Met en pause tous les visuels animés (lecteur plein écran ouvert par-dessus : ils tourneraient pour rien).
@MainActor
final class ArtClock: ObservableObject {
    static let shared = ArtClock()
    @Published var paused = false
}

/// Les dessins des stations et des ambiances de Sona.
enum ArtMotif: String, Hashable {
    /// Faisceaux qui balaient depuis un coin (Découverte).
    case beams
    /// Ondes qui partent du centre (Ta station).
    case pulse
    /// Pétales qui respirent (Détente).
    case breath
    /// Cœurs qui s'éloignent (Mélancolie).
    case heart
    /// Soleil qui tourne (Bonne humeur).
    case sun
    /// Égaliseur (Énergie, Sport).
    case bars
    /// Lignes d'eau (Concentration, acoustique).
    case waves
    /// Route qui défile (Roadtrip).
    case road
    /// Braises qui montent (Au coin du feu).
    case embers
    /// Bandes lumineuses (classements).
    case stripes
}

/// Un visuel dessiné et animé en direct. Arrêté hors de l'écran, en arrière-plan, sous le lecteur, en économie d'énergie
/// et avec « Réduire les animations ».
struct LivingArt: View {
    let motif: ArtMotif
    /// Fond (haut, bas), puis les deux teintes du dessin.
    let colors: [Color]
    var moves = true

    var body: some View {
        LivingClock(moves: moves) { time in
            Canvas { context, size in
                ArtPainter(size: size, time: time, colors: colors).paint(motif, in: context)
            }
        }
        .accessibilityHidden(true)
    }
}

/// Un dégradé maillé qui ondule lentement (playlists sur mesure, bilan de l'année). `colors` : 9 couleurs, ligne par ligne.
struct LivingMesh: View {
    let colors: [Color]
    var moves = true

    var body: some View {
        LivingClock(moves: moves) { time in
            MeshGradient(width: 3, height: 3, points: Self.points(time), colors: colors)
        }
        .accessibilityHidden(true)
    }

    private static func points(_ time: Double) -> [SIMD2<Float>] {
        func wave(_ speed: Double, _ phase: Double, _ amount: Double) -> Float { Float(sin(time * speed + phase) * amount) }
        return [
            SIMD2(0, 0), SIMD2(0.5 + wave(0.42, 0, 0.18), 0), SIMD2(1, 0),
            SIMD2(0, 0.5 + wave(0.37, 1.2, 0.18)),
            SIMD2(0.5 + wave(0.5, 2.1, 0.22), 0.5 + wave(0.44, 0.7, 0.2)),
            SIMD2(1, 0.5 + wave(0.4, 3.4, 0.18)),
            SIMD2(0, 1), SIMD2(0.5 + wave(0.35, 4.2, 0.18), 1), SIMD2(1, 1),
        ]
    }
}

/// L'horloge commune : 30 images par seconde quand le visuel est regardé, zéro sinon.
private struct LivingClock<Content: View>: View {
    var moves: Bool
    @ViewBuilder var content: (Double) -> Content
    @ObservedObject private var clock = ArtClock.shared
    @State private var visible = false
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        let running = moves && visible && !clock.paused && scenePhase == .active && !reduceMotion
            && !ProcessInfo.processInfo.isLowPowerModeEnabled
        TimelineView(.animation(minimumInterval: 1 / 30, paused: !running)) { timeline in
            content(moves ? timeline.date.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: 36_000) : 4)
        }
        .onScrollVisibilityChange(threshold: 0.05) { visible = $0 }
        .onDisappear { visible = false }
    }
}

private struct ArtPainter {
    let size: CGSize
    let time: Double
    let colors: [Color]

    private var width: CGFloat { size.width }
    private var height: CGFloat { size.height }
    private var side: CGFloat { min(size.width, size.height) }
    private var ink: Color { colors.count > 2 ? colors[2] : .white }
    private var glow: Color { colors.count > 3 ? colors[3] : ink }

    func paint(_ motif: ArtMotif, in context: GraphicsContext) {
        let top = colors.first ?? .black
        let bottom = colors.count > 1 ? colors[1] : top
        context.fill(
            Path(CGRect(origin: .zero, size: size)),
            with: .linearGradient(Gradient(colors: [top, bottom]), startPoint: .zero, endPoint: CGPoint(x: width, y: height))
        )
        switch motif {
        case .beams: beams(context)
        case .pulse: pulse(context)
        case .breath: breath(context)
        case .heart: heart(context)
        case .sun: sun(context)
        case .bars: bars(context)
        case .waves: waves(context)
        case .road: road(context)
        case .embers: embers(context)
        case .stripes: stripes(context)
        }
    }

    private func beams(_ context: GraphicsContext) {
        let origin = CGPoint(x: -width * 0.08, y: height * 1.06)
        let reach = hypot(width, height) * 1.4
        let count = 10
        func edge(_ index: Int) -> Double {
            -Double.pi / 2 * Double(index) / Double(count) + 0.05 * sin(time * 0.55 + Double(index) * 0.9)
        }
        for index in 0..<count {
            var beam = Path()
            beam.move(to: origin)
            for angle in [edge(index), edge(index + 1)] {
                beam.addLine(to: CGPoint(x: origin.x + reach * cos(angle), y: origin.y + reach * sin(angle)))
            }
            beam.closeSubpath()
            let light = 0.5 + 0.5 * sin(time * 0.8 - Double(index) * 0.75)
            context.fill(beam, with: .linearGradient(
                Gradient(colors: [(index.isMultiple(of: 2) ? ink : glow).opacity(0.18 + 0.72 * light), (index.isMultiple(of: 2) ? glow : ink).opacity(0.06 + 0.4 * light)]),
                startPoint: origin, endPoint: CGPoint(x: width, y: 0)
            ))
        }
    }

    private func pulse(_ context: GraphicsContext) {
        let center = CGPoint(x: width / 2, y: height * 0.42)
        let count = 7
        for index in 0..<count {
            let progress = (Double(index) + time * 0.45).truncatingRemainder(dividingBy: Double(count)) / Double(count)
            let radius = side * (0.12 + 0.75 * progress)
            let ring = Path(ellipseIn: CGRect(x: center.x - radius, y: center.y - radius, width: radius * 2, height: radius * 2))
            context.fill(ring, with: .color((index.isMultiple(of: 2) ? ink : glow).opacity(0.22 * (1 - progress))))
            context.stroke(ring, with: .color(.white.opacity(0.75 * (1 - progress))), lineWidth: side * 0.012)
        }
        let beat = side * (0.105 + 0.012 * sin(time * 2.8))
        context.fill(Path(ellipseIn: CGRect(x: center.x - beat, y: center.y - beat, width: beat * 2, height: beat * 2)), with: .color(.white))
    }

    private func breath(_ context: GraphicsContext) {
        let center = CGPoint(x: width / 2, y: height * 0.42)
        let open = 0.5 + 0.5 * sin(time * 0.75)
        let petals = 8
        for index in 0..<petals {
            let long = side * (0.3 + 0.09 * open), wide = side * (0.09 + 0.075 * open)
            let petal = Path(ellipseIn: CGRect(x: -wide, y: -long, width: wide * 2, height: long * 2))
            let turn = Double(index) * .pi / Double(petals) + time * 0.06
            let placed = petal.applying(CGAffineTransform(translationX: center.x, y: center.y).rotated(by: turn))
            context.fill(placed, with: .color(ink.opacity(0.1)))
            context.stroke(placed, with: .color(ink.opacity(0.85)), lineWidth: max(1.2, side * 0.009))
        }
    }

    private func heart(_ context: GraphicsContext) {
        let count = 6
        for index in (0..<count).reversed() {
            let progress = (Double(index) + time * 0.32).truncatingRemainder(dividingBy: Double(count)) / Double(count)
            let half = side * (0.08 + 0.52 * progress)
            let shape = Self.heartPath(center: CGPoint(x: width / 2, y: height * 0.42), half: half)
            context.fill(shape, with: .color(ink.opacity(0.16 * (1 - progress))))
            context.stroke(shape, with: .color(ink.opacity(0.95 * (1 - progress))), style: StrokeStyle(lineWidth: side * 0.013, lineJoin: .round))
        }
    }

    private static func heartPath(center: CGPoint, half: CGFloat) -> Path {
        var path = Path()
        let steps = 60
        for step in 0...steps {
            let t = Double(step) / Double(steps) * 2 * Double.pi
            let x = 16 * pow(sin(t), 3)
            let y = -(13 * cos(t) - 5 * cos(2 * t) - 2 * cos(3 * t) - cos(4 * t))
            let point = CGPoint(x: center.x + half * x / 16, y: center.y + half * y / 16)
            if step == 0 { path.move(to: point) } else { path.addLine(to: point) }
        }
        path.closeSubpath()
        return path
    }

    private func sun(_ context: GraphicsContext) {
        let center = CGPoint(x: width / 2, y: height * 0.42)
        let rays = 16
        for index in 0..<rays {
            let angle = Double(index) / Double(rays) * 2 * .pi + time * 0.16
            let inner = side * 0.21
            let outer = side * (index.isMultiple(of: 2) ? 0.4 : 0.32) + side * 0.02 * sin(time * 1.6 + Double(index))
            var ray = Path()
            ray.move(to: CGPoint(x: center.x + inner * cos(angle), y: center.y + inner * sin(angle)))
            ray.addLine(to: CGPoint(x: center.x + outer * cos(angle), y: center.y + outer * sin(angle)))
            context.stroke(ray, with: .color(ink.opacity(0.9)), style: StrokeStyle(lineWidth: side * 0.028, lineCap: .round))
        }
        let disc = side * 0.15
        context.fill(Path(ellipseIn: CGRect(x: center.x - disc, y: center.y - disc, width: disc * 2, height: disc * 2)), with: .color(ink))
    }

    private func bars(_ context: GraphicsContext) {
        let count = 9
        let gap = width / CGFloat(count)
        for index in 0..<count {
            let rhythm = abs(sin(time * (1.7 + 0.23 * Double(index % 4)) + Double(index) * 0.8))
            let tall = height * (0.1 + 0.46 * rhythm)
            let rect = CGRect(x: gap * (CGFloat(index) + 0.2), y: height * 0.42 - tall / 2, width: gap * 0.6, height: tall)
            context.fill(Path(roundedRect: rect, cornerRadius: gap * 0.3), with: .linearGradient(
                Gradient(colors: [ink, glow]), startPoint: CGPoint(x: 0, y: rect.minY), endPoint: CGPoint(x: 0, y: rect.maxY)))
        }
    }

    private func waves(_ context: GraphicsContext) {
        let count = 9
        for index in 0..<count {
            let depth = Double(index) / Double(count - 1)
            let base = height * (0.14 + 0.62 * depth)
            var line = Path()
            for step in 0...40 {
                let x = Double(step) / 40
                let y = base + height * 0.035 * sin(x * 7 + time * (0.5 + 0.35 * depth) + Double(index) * 0.7) * (0.5 + 0.5 * sin(time * 0.3 + Double(index)))
                let point = CGPoint(x: width * x, y: y)
                if step == 0 { line.move(to: point) } else { line.addLine(to: point) }
            }
            context.stroke(line, with: .color(ink.opacity(0.35 + 0.6 * depth)), lineWidth: max(1.2, side * 0.01))
        }
    }

    private func road(_ context: GraphicsContext) {
        let horizon = height * 0.44
        let disc = side * 0.2
        context.fill(Path(ellipseIn: CGRect(x: width / 2 - disc, y: horizon - disc * 1.15, width: disc * 2, height: disc * 2)), with: .color(glow))
        context.fill(Path(CGRect(x: 0, y: horizon, width: width, height: height - horizon)), with: .color(colors.count > 1 ? colors[1] : .black))
        var tarmac = Path()
        tarmac.move(to: CGPoint(x: width * 0.49, y: horizon))
        tarmac.addLine(to: CGPoint(x: width * 0.51, y: horizon))
        tarmac.addLine(to: CGPoint(x: width * 1.02, y: height))
        tarmac.addLine(to: CGPoint(x: -width * 0.02, y: height))
        tarmac.closeSubpath()
        context.fill(tarmac, with: .color(.black.opacity(0.45)))
        let count = 7
        for index in 0..<count {
            let near = (Double(index) + time * 1.1).truncatingRemainder(dividingBy: Double(count)) / Double(count)
            func y(_ p: Double) -> CGFloat { horizon + (height - horizon) * p * p }
            let start = y(near), end = y(near + 0.055)
            let half = width * 0.022 * near
            var dash = Path()
            dash.move(to: CGPoint(x: width / 2 - half * 0.8, y: start))
            dash.addLine(to: CGPoint(x: width / 2 + half * 0.8, y: start))
            dash.addLine(to: CGPoint(x: width / 2 + half, y: end))
            dash.addLine(to: CGPoint(x: width / 2 - half, y: end))
            dash.closeSubpath()
            context.fill(dash, with: .color(ink.opacity(0.35 + 0.65 * near)))
        }
    }

    private func embers(_ context: GraphicsContext) {
        let heat = 0.55 + 0.08 * sin(time * 3.1) + 0.05 * sin(time * 7.3)
        context.fill(Path(CGRect(origin: .zero, size: size)), with: .radialGradient(
            Gradient(colors: [glow.opacity(0.95), ink.opacity(0.35), .clear]),
            center: CGPoint(x: width / 2, y: height * 0.98), startRadius: 0, endRadius: height * heat * 1.25))
        for index in 0..<34 {
            // Une suite fixe par braise : place, vitesse et taille ne changent pas d'une image à l'autre.
            let seed = Double(index) * 12.9898
            let place = abs(sin(seed) * 43758.5453).truncatingRemainder(dividingBy: 1)
            let speed = 0.06 + 0.09 * abs(sin(seed * 1.7))
            let rise = (time * speed + place * 3).truncatingRemainder(dividingBy: 1)
            let x = width * (0.12 + 0.76 * place) + width * 0.05 * sin(time * 0.9 + seed)
            let dot = side * (0.006 + 0.012 * abs(cos(seed))) * (1 - 0.5 * rise)
            context.fill(Path(ellipseIn: CGRect(x: x - dot, y: height * (1 - rise) - dot, width: dot * 2, height: dot * 2)),
                         with: .color(ink.opacity(0.9 * (1 - rise))))
        }
    }

    /// Les bandes glissent sans fin vers la droite pendant qu'une lumière les traverse.
    private func stripes(_ context: GraphicsContext) {
        let count = 9
        let band = width / CGFloat(count)
        let travel = time * 0.16
        let slid = travel.rounded(.down)
        for index in -1..<count {
            let rank = Double(index) - slid
            let light = 0.5 + 0.5 * sin(time * 0.9 - rank * 0.62)
            let x = band * (CGFloat(index) + CGFloat(travel - slid))
            context.fill(Path(CGRect(x: x, y: 0, width: band + 0.5, height: height)), with: .linearGradient(
                Gradient(colors: [ink.opacity(0.06 + 0.54 * light), glow.opacity(0.03 + 0.4 * light)]),
                startPoint: .zero, endPoint: CGPoint(x: 0, y: height)))
        }
    }
}
