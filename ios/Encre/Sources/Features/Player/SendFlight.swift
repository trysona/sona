import SwiftUI

/// Un titre qui part vers un autre appareil : de quoi dessiner l'envol.
struct SendFlight: Identifiable, Equatable {
    let id = UUID()
    let coverURL: String?
    let deviceName: String
    let deviceKind: String
    /// Vrai : le titre arrive ici (depuis `deviceName`) ; faux : il part vers `deviceName`.
    var incoming = false
}

/// Par-dessus l'app (et le lecteur plein écran, qui la recouvre) : la pochette se tasse en tremblant,
/// s'allume et part comme une fusée vers le haut de l'écran ; à l'arrivée, elle retombe en comète
/// dans une onde de choc, puis la pastille « Envoyé sur … » apparaît.
struct SendFlightOverlay: View {
    @ObservedObject private var connect = ConnectManager.shared

    var body: some View {
        ZStack {
            if let flight = connect.flight {
                SendFlightView(flight: flight)
                    .id(flight.id)
                    .transition(.opacity)
            }
        }
        .allowsHitTesting(false)
        .animation(.easeOut(duration: 0.3), value: connect.flight?.id)
    }
}

/// Ce que l'animation fait varier d'un instant à l'autre (une seule horloge pour tout : pochette, flamme, halo).
private struct RocketValues {
    var y: CGFloat = 0
    var x: CGFloat = 0
    var scale: CGFloat = 0.9
    var squash: CGFloat = 1   // écrasement à l'impact (hauteur)
    var flame: Double = 0
    var glow: Double = 0
    var opacity: Double = 1
}

/// Décollage : lent puis de plus en plus vite. Atterrissage : très vite puis freiné.
private let rocketCurve = UnitCurve.bezier(startControlPoint: UnitPoint(x: 0.55, y: 0), endControlPoint: UnitPoint(x: 0.95, y: 0.45))
private let landingCurve = UnitCurve.bezier(startControlPoint: UnitPoint(x: 0.1, y: 0.65), endControlPoint: UnitPoint(x: 0.3, y: 1))

private struct SendFlightView: View {
    let flight: SendFlight
    @State private var step = 0  // 0 : charge / attente · 1 : décollage ou impact · 2 : « Envoyé sur … »
    @State private var launched = false
    @State private var burst = false  // l'onde de choc part au décollage / à l'impact
    @State private var gone = false  // la pochette a quitté l'écran (ne reprend pas sa place de départ)
    private let size: CGFloat = 190
    /// Le PC prépare son envol pendant ce temps-là : l'arrivée ici commence quand sa pochette est partie.
    private let wait: Double = 0.6

    var body: some View {
        GeometryReader { geo in
            let height = geo.size.height
            ZStack {
                Color.black.opacity(step == 2 ? 0 : 0.45)
                    .ignoresSafeArea()
                    .animation(.easeInOut(duration: 0.45), value: step)

                // Onde de choc : sous la pochette au décollage, sous elle aussi à l'impact.
                ForEach(0..<3, id: \.self) { i in ShockRing(index: i, trigger: burst) }

                rocket(height: height)
                    .opacity(gone ? 0 : 1)

                // « Envoyé sur … », là où la pochette est partie ou arrivée.
                Label(flight.incoming ? "Reprise ici depuis \(flight.deviceName)" : "Envoyé sur \(flight.deviceName)",
                      systemImage: connectDeviceSymbol(flight.deviceKind))
                    .font(Typo.rowTitle)
                    .foregroundStyle(.black)
                    .padding(.horizontal, 16).padding(.vertical, 10)
                    .background(Capsule().fill(.white))
                    .scaleEffect(step == 2 ? 1 : 0.4)
                    .opacity(step == 2 ? 1 : 0)
                    .offset(y: flight.incoming ? size / 2 + 40 : -height * 0.34)
                    .animation(Motion.bouncy, value: step)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .sensoryFeedback(.impact(weight: .heavy), trigger: step == 1)
        .sensoryFeedback(.success, trigger: step == 2)
        .task { await run() }
    }

    // MARK: Pochette-fusée

    @ViewBuilder
    private func rocket(height: CGFloat) -> some View {
        let artwork = Artwork(url: flight.coverURL, cornerRadius: 18).frame(width: size, height: size)
        let upward = flight.incoming   // la flamme suit la pochette : en dessous au décollage, au-dessus à l'arrivée
        if flight.incoming {
            artwork.keyframeAnimator(initialValue: RocketValues(y: -height * 1.1, scale: 0.34, flame: 0, opacity: 0), trigger: launched) { content, v in
                rocketBody(of: content, v, upward: upward)
            } keyframes: { _ in
                landingKeyframes(height: height)
            }
        } else {
            artwork.keyframeAnimator(initialValue: RocketValues(), trigger: launched) { content, v in
                rocketBody(of: content, v, upward: upward)
            } keyframes: { _ in
                launchKeyframes(height: height)
            }
        }
    }

    private func rocketBody(of content: some View, _ v: RocketValues, upward: Bool) -> some View {
        ZStack {
            RocketExhaust(intensity: v.flame, size: size, upward: upward)
            content
                .shadow(color: .white.opacity(v.glow * 0.7), radius: 36)
                .shadow(color: Color(red: 1, green: 0.62, blue: 0.3).opacity(v.glow * 0.55), radius: 60)
        }
        .scaleEffect(x: v.scale, y: v.scale * v.squash, anchor: .center)
        .offset(x: v.x, y: v.y)
        .opacity(v.opacity)
    }

    /// Une demi-seconde de charge (elle se tasse, tremble de plus en plus, s'embrase), puis elle part en accélérant.
    @KeyframesBuilder<RocketValues>
    private func launchKeyframes(height: CGFloat) -> some Keyframes<RocketValues> {
        KeyframeTrack(\.scale) {
            LinearKeyframe(0.9, duration: 0.02)
            LinearKeyframe(0.8, duration: 0.5, timingCurve: .easeOut)
            LinearKeyframe(0.88, duration: 0.1, timingCurve: .easeOut)
            LinearKeyframe(0.3, duration: 0.74, timingCurve: rocketCurve)
        }
        KeyframeTrack(\.x) {
            LinearKeyframe(-1.5, duration: 0.05)
            LinearKeyframe(1.5, duration: 0.05)
            LinearKeyframe(-2.5, duration: 0.05)
            LinearKeyframe(2.5, duration: 0.05)
            LinearKeyframe(-3.5, duration: 0.05)
            LinearKeyframe(3.5, duration: 0.05)
            LinearKeyframe(-4.5, duration: 0.05)
            LinearKeyframe(4.5, duration: 0.05)
            LinearKeyframe(-5, duration: 0.05)
            LinearKeyframe(5, duration: 0.05)
            LinearKeyframe(0, duration: 0.86)
        }
        KeyframeTrack(\.y) {
            LinearKeyframe(0, duration: 0.62)
            LinearKeyframe(-height * 1.15, duration: 0.74, timingCurve: rocketCurve)
        }
        KeyframeTrack(\.flame) {
            LinearKeyframe(0, duration: 0.45)
            LinearKeyframe(0.45, duration: 0.07)   // étincelles avant la poussée
            LinearKeyframe(1, duration: 0.1, timingCurve: .easeOut)
            LinearKeyframe(1, duration: 0.6)
            LinearKeyframe(0, duration: 0.14)
        }
        KeyframeTrack(\.glow) {
            LinearKeyframe(1, duration: 0.55, timingCurve: .easeIn)
            LinearKeyframe(0.8, duration: 0.7)
            LinearKeyframe(0, duration: 0.11)
        }
        KeyframeTrack(\.opacity) {
            LinearKeyframe(1, duration: 1.2)
            LinearKeyframe(0, duration: 0.16)
        }
    }

    /// Elle arrive du haut en comète, freine, s'écrase un peu en touchant, puis se redresse.
    @KeyframesBuilder<RocketValues>
    private func landingKeyframes(height: CGFloat) -> some Keyframes<RocketValues> {
        KeyframeTrack(\.y) {
            LinearKeyframe(-height * 1.1, duration: 0.01)
            LinearKeyframe(0, duration: 0.8, timingCurve: landingCurve)
        }
        KeyframeTrack(\.opacity) {
            LinearKeyframe(1, duration: 0.01)
            LinearKeyframe(1, duration: 0.8)
        }
        KeyframeTrack(\.scale) {
            LinearKeyframe(0.34, duration: 0.01)
            LinearKeyframe(0.98, duration: 0.8, timingCurve: landingCurve)
            LinearKeyframe(1.07, duration: 0.1, timingCurve: .easeOut)
            LinearKeyframe(1, duration: 0.3, timingCurve: .easeInOut)
        }
        KeyframeTrack(\.squash) {
            LinearKeyframe(1, duration: 0.81)
            LinearKeyframe(0.88, duration: 0.09, timingCurve: .easeOut)
            LinearKeyframe(1, duration: 0.31, timingCurve: .easeInOut)
        }
        KeyframeTrack(\.flame) {
            LinearKeyframe(1, duration: 0.55)
            LinearKeyframe(0, duration: 0.3, timingCurve: .easeIn)
            LinearKeyframe(0, duration: 0.37)
        }
        KeyframeTrack(\.glow) {
            LinearKeyframe(1, duration: 0.8)
            LinearKeyframe(0.2, duration: 0.5, timingCurve: .easeOut)
        }
    }

    private func run() async {
        if flight.incoming {
            try? await Task.sleep(for: .milliseconds(Int(wait * 1000)))
            launched = true
            try? await Task.sleep(for: .milliseconds(800))   // le temps d'arriver
            step = 1
            burst = true
            try? await Task.sleep(for: .milliseconds(260))
            step = 2
            try? await Task.sleep(for: .milliseconds(1800))
        } else {
            launched = true
            try? await Task.sleep(for: .milliseconds(620))   // charge terminée : poussée
            step = 1
            burst = true
            try? await Task.sleep(for: .milliseconds(760))
            gone = true
            step = 2
            try? await Task.sleep(for: .milliseconds(1800))
        }
        ConnectManager.shared.endFlight(flight.id)
    }
}

/// Flamme et étincelles de la fusée, redessinées à chaque image ; `intensity` va de 0 (éteinte) à 1 (pleine poussée).
private struct RocketExhaust: View {
    let intensity: Double
    let size: CGFloat
    /// Vrai : la flamme part vers le haut (la pochette descend).
    let upward: Bool
    @State private var start = Date()

    var body: some View {
        TimelineView(.animation) { timeline in
            Canvas { gc, canvas in
                guard intensity > 0.02 else { return }
                let t = timeline.date.timeIntervalSince(start)
                let dir: CGFloat = upward ? -1 : 1
                let center = CGPoint(x: canvas.width / 2, y: canvas.height / 2)
                let base = CGPoint(x: center.x, y: center.y + dir * size * 0.46)
                let flicker = 1 + 0.09 * sin(t * 46) + 0.05 * sin(t * 71)
                let length = size * (0.25 + 1.25 * intensity) * flicker
                let half = size * 0.2 * (0.6 + 0.4 * intensity)
                let tip = CGPoint(x: base.x, y: base.y + dir * length)

                // Flamme : une goutte qui s'effile, blanche au cœur, orange puis transparente au bout.
                var flame = Path()
                flame.move(to: CGPoint(x: base.x - half, y: base.y))
                flame.addQuadCurve(to: tip, control: CGPoint(x: base.x - half * 0.9, y: base.y + dir * length * 0.55))
                flame.addQuadCurve(to: CGPoint(x: base.x + half, y: base.y), control: CGPoint(x: base.x + half * 0.9, y: base.y + dir * length * 0.55))
                flame.closeSubpath()
                var blurred = gc
                blurred.addFilter(.blur(radius: 7))
                blurred.fill(flame, with: .linearGradient(
                    Gradient(colors: [
                        .white.opacity(0.95),
                        Color(red: 1, green: 0.85, blue: 0.5).opacity(0.9),
                        Color(red: 1, green: 0.42, blue: 0.18).opacity(0.55),
                        Color(red: 1, green: 0.3, blue: 0.1).opacity(0),
                    ]),
                    startPoint: base, endPoint: tip
                ))

                // Étincelles : elles se détachent et retombent derrière, chacune à son rythme.
                for i in 0..<22 {
                    let seed = Double(i) * 12.9898
                    let rate = 1.3 + (sin(seed) * 0.5 + 0.5) * 0.9
                    let phase = (t * rate + Double(i) / 22).truncatingRemainder(dividingBy: 1)
                    let spread = CGFloat(sin(seed * 3.1)) * size * 0.4 * CGFloat(phase + 0.15)
                    let p = CGPoint(x: base.x + spread, y: base.y + dir * (size * 0.1 + CGFloat(phase) * size * 1.7))
                    let r = CGFloat(1 - phase) * 3.6 + 0.8
                    let alpha = (1 - phase) * intensity
                    gc.fill(
                        Path(ellipseIn: CGRect(x: p.x - r, y: p.y - r, width: r * 2, height: r * 2)),
                        with: .color(Color(red: 1, green: 0.78 - phase * 0.3, blue: 0.4).opacity(alpha))
                    )
                }
            }
        }
        .frame(width: size * 1.8, height: size * 3.6)
        .allowsHitTesting(false)
    }
}

/// Onde de choc : un anneau qui s'élargit en s'effaçant, chacun un peu après le précédent.
private struct ShockRing: View {
    let index: Int
    let trigger: Bool

    private struct Values {
        var scale: CGFloat = 0.2
        var opacity: Double = 0
    }

    var body: some View {
        let delay = Double(index) * 0.12
        Circle()
            .stroke(Color.white.opacity(0.75), lineWidth: 2)
            .frame(width: 56, height: 56)
            .keyframeAnimator(initialValue: Values(), trigger: trigger) { content, v in
                content.scaleEffect(v.scale).opacity(v.opacity)
            } keyframes: { _ in
                KeyframeTrack(\.scale) {
                    LinearKeyframe(0.2, duration: delay + 0.01)
                    LinearKeyframe(3.4 + CGFloat(index) * 1.8, duration: 0.95, timingCurve: .easeOut)
                }
                KeyframeTrack(\.opacity) {
                    LinearKeyframe(0, duration: delay)
                    LinearKeyframe(0.85, duration: 0.01)
                    LinearKeyframe(0, duration: 0.95, timingCurve: .easeOut)
                }
            }
    }
}
