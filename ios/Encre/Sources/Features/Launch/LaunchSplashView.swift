import SwiftUI

/// Animation d'ouverture : seulement le logo, pour que l'app s'ouvre vite. Le « S » se trace, se remplit en
/// s'illuminant, puis on plonge dedans : il devient une ouverture qui grandit jusqu'à montrer toute l'app (voir
/// `EncreApp`). L'écran de lancement système est le même fond uni, sans logo : aucun saut. L'app dessous n'est
/// jamais agrandie ni déplacée.
/// « Réduire les animations » : le « S » entier, fixe, puis un fondu.
struct LaunchSplashView: View {
    private static let delay = 0.1
    private static let duration = 1.8
    /// Durée de l'intro avant que la sortie puisse commencer.
    static let introSeconds = delay + duration
    /// Durée de la plongée dans le logo.
    static let exitSeconds = 0.7
    /// Point le plus « profond » du « S » et rayon du cercle qui y tient (fractions de son côté).
    private static let dive = (x: 0.3833, y: 0.2733, radius: 0.26)
    private static let background = Color(hex: 0x0A0A0B)

    var leaving = false
    /// Appelé une fois, quand le tracé et l'éclat sont terminés.
    var onIntroDone: () -> Void = {}
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var clock = IntroClock()
    /// Place du « S » à l'écran, et début de la plongée.
    @State private var logoFrame = CGRect.zero
    @State private var leftAt: Date?

    var body: some View {
        GeometryReader { screen in
            let vmin = min(screen.size.width, screen.size.height)
            TimelineView(.animation(paused: reduceMotion)) { timeline in
                let t = clock.advance(to: timeline.date)
                let p = reduceMotion ? 1 : clamp((t - Self.delay) / Self.duration)
                let _ = signalEnd(t)
                let q = leftAt.map { clamp(timeline.date.timeIntervalSince($0) / Self.exitSeconds) } ?? 0
                ZStack {
                    if q > 0 {
                        portal(q, screen: screen.size)
                    } else {
                        Self.background
                    }
                    halo(p, diameter: vmin * 0.8)
                    logo(p, side: min(150, max(96, vmin * 0.3)), leaving: q)
                    // Le compte se vérifie encore après l'intro : on le montre.
                    ProgressView()
                        .tint(.white)
                        .offset(y: 120)
                        .opacity(!leaving && !reduceMotion && t > Self.introSeconds + 0.4 ? 1 : 0)
                }
                .frame(width: screen.size.width, height: screen.size.height)
                .coordinateSpace(.named("splash"))
            }
        }
        .ignoresSafeArea()
        .opacity(reduceMotion && leaving ? 0 : 1)
        .animation(.easeInOut(duration: 0.45), value: leaving)
        .onChange(of: leaving) { _, gone in
            if gone && !reduceMotion { leftAt = Date() }
        }
        .accessibilityHidden(true)
    }

    /// Prévient une seule fois que l'intro est finie (hors du calcul de la vue).
    private func signalEnd(_ t: Double) {
        guard !clock.signaled, reduceMotion || t >= Self.introSeconds else { return }
        clock.signaled = true
        DispatchQueue.main.async { onIntroDone() }
    }

    private func clamp(_ value: Double) -> Double { min(1, max(0, value)) }

    /// Avancement de 0 à 1 entre deux moments de l'intro (en fraction de sa durée).
    private func segment(_ p: Double, _ from: Double, _ to: Double) -> Double { clamp((p - from) / (to - from)) }

    private func eased(_ value: Double) -> Double { 1 - pow(1 - value, 3) }

    /// Lueur du logo : un éclat juste après le tracé, qui retombe.
    private func glow(_ p: Double) -> Double {
        let pulse = segment(p, 0.68, 0.78) * (1 - segment(p, 0.78, 0.92))
        return min(1, pulse * 1.6 + 0.25 * segment(p, 0.68, 0.78) * (1 - segment(p, 0.92, 1)))
    }

    private func halo(_ p: Double, diameter: CGFloat) -> some View {
        let light = glow(p)
        return Circle()
            .fill(RadialGradient(colors: [SonaMark.color.opacity(0.22), .clear], center: .center, startRadius: 0, endRadius: diameter / 2))
            .frame(width: diameter, height: diameter)
            .scaleEffect(0.8 + CGFloat(light) * 0.4)
            .opacity(light)
    }

    /// La plongée : le fond est percé d'un « S » qui grandit autour de son point profond, ramené au centre de
    /// l'écran. Le « S » gris s'efface et on voit l'app à travers.
    @ViewBuilder
    private func portal(_ q: Double, screen: CGSize) -> some View {
        let anchor = CGPoint(
            x: logoFrame.minX + CGFloat(Self.dive.x) * logoFrame.width,
            y: logoFrame.minY + CGFloat(Self.dive.y) * logoFrame.height
        )
        let travel = CGFloat(q * q * (3 - 2 * q))
        let target = CGPoint(
            x: anchor.x + (screen.width / 2 - anchor.x) * travel,
            y: anchor.y + (screen.height / 2 - anchor.y) * travel
        )
        // À la fin, le cercle tenu dans le « S » dépasse les coins de l'écran.
        let full = hypot(screen.width, screen.height) / 2 / max(1, CGFloat(Self.dive.radius) * logoFrame.width) * 1.1
        let zoom = pow(full, CGFloat(pow(q, 1.5)))
        let transform = CGAffineTransform(translationX: target.x, y: target.y)
            .scaledBy(x: zoom, y: zoom)
            .translatedBy(x: -anchor.x, y: -anchor.y)
        let hole = SonaMark().path(in: logoFrame).applying(transform)
        let cover = Path { path in
            path.addRect(CGRect(origin: .zero, size: screen).insetBy(dx: -2, dy: -2))
            path.addPath(hole)
        }
        cover.fill(Self.background, style: FillStyle(eoFill: true))
        hole.fill(SonaMark.color).opacity(1 - clamp(q / 0.35))
        // Contour blanc, de la même épaisseur tout du long : le « S » reste lisible pendant qu'on y entre.
        hole.stroke(Color.white, style: StrokeStyle(lineWidth: 2.5, lineJoin: .round))
    }

    /// Le « S » : tracé d'abord, puis rempli. Au centre de l'écran.
    private func logo(_ p: Double, side: CGFloat, leaving q: Double) -> some View {
        let light = glow(p)
        return ZStack {
            SonaMark()
                .fill(SonaMark.color)
                .opacity(segment(p, 0.62, 0.78))
            SonaMark()
                .trim(from: 0, to: segment(p, 0, 0.66))
                .stroke(SonaMark.color, style: StrokeStyle(lineWidth: side * 4 / 163, lineJoin: .round))
        }
        .frame(width: side, height: side)
        .compositingGroup()
        .shadow(color: Color(red: 236 / 255, green: 236 / 255, blue: 244 / 255).opacity(light * 0.95), radius: CGFloat(light) * 18)
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .named("splash")) } action: { logoFrame = $0 }
        // Pendant la plongée, c'est `portal` qui dessine le « S ».
        .opacity(q > 0 ? 0 : 1)
    }
}

/// L'horloge de l'intro. Elle n'avance que de 1/30 s au plus par image : si l'app est occupée au lancement
/// (compte, réseau, première mise en page) et saute des images, le tracé du « S » se dessine quand même au lieu
/// d'être avalé.
private final class IntroClock {
    private(set) var elapsed = 0.0
    private var last: Date?
    var signaled = false

    func advance(to now: Date) -> Double {
        if let last, now > last { elapsed += min(now.timeIntervalSince(last), 1.0 / 30) }
        if last == nil || now > last! { last = now }
        return elapsed
    }
}
