import SwiftUI
import UIKit

/// Glissement strictement horizontal. Un geste SwiftUI ordinaire bloquerait le défilement vertical de la page, ou la
/// fermeture du lecteur d'un glissé vers le bas ; celui-ci ne commence que si le doigt part franchement sur le côté.
struct HorizontalPan: UIGestureRecognizerRepresentable {
    enum Side { case both, left }

    /// `.left` : vers la gauche seulement (vers la droite, c'est le retour à la page d'avant).
    var side: Side = .both
    var onChange: (CGFloat) -> Void
    /// Distance, et distance prévue si le doigt continuait sur sa lancée. (0, 0) : geste interrompu.
    var onEnd: (CGFloat, CGFloat) -> Void

    func makeCoordinator(converter: CoordinateSpaceConverter) -> Coordinator { Coordinator(side: side) }

    func makeUIGestureRecognizer(context: Context) -> UIPanGestureRecognizer {
        let pan = UIPanGestureRecognizer()
        pan.delegate = context.coordinator
        pan.maximumNumberOfTouches = 1
        return pan
    }

    func handleUIGestureRecognizerAction(_ recognizer: UIPanGestureRecognizer, context: Context) {
        let x = recognizer.translation(in: recognizer.view).x
        switch recognizer.state {
        case .began, .changed: onChange(x)
        case .ended: onEnd(x, x + recognizer.velocity(in: recognizer.view).x * 0.18)
        case .cancelled, .failed: onEnd(0, 0)
        default: break
        }
    }

    final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        private let side: Side
        init(side: Side) { self.side = side }

        func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
            guard let pan = recognizer as? UIPanGestureRecognizer else { return true }
            let speed = pan.velocity(in: pan.view)
            guard abs(speed.x) > abs(speed.y) * 1.4 else { return false }
            return side == .both || speed.x < 0
        }
    }
}

/// Glisser une ligne vers la gauche : le titre passe juste après celui en cours (comme dans Musique).
struct PlayNextSwipe: ViewModifier {
    var enabled: Bool
    var action: () -> Void
    @State private var offset: CGFloat = 0
    @State private var armed = false
    private static let threshold: CGFloat = 78

    func body(content: Content) -> some View {
        if enabled {
            content
                .offset(x: offset)
                .background(alignment: .trailing) {
                    if offset < -4 {
                        Image(systemName: "text.line.first.and.arrowtriangle.forward")
                            .font(.system(size: 18, weight: .bold))
                            .foregroundStyle(armed ? .black : Tone.primary)
                            .frame(width: 44, height: 44)
                            .background(Circle().fill(armed ? Color.white : Color.white.opacity(0.16)))
                            .scaleEffect(armed ? 1 : 0.75)
                            .opacity(min(1, Double(-offset) / 40))
                            .animation(Motion.bouncy, value: armed)
                            .accessibilityHidden(true)
                    }
                }
                .gesture(HorizontalPan(side: .left) { x in
                    // Passé le seuil, la ligne résiste.
                    let pull = min(0, x)
                    offset = pull < -Self.threshold ? -Self.threshold + (pull + Self.threshold) * 0.3 : pull
                    armed = pull < -Self.threshold
                } onEnd: { x, _ in
                    if x < -Self.threshold { action() }
                    armed = false
                    withAnimation(Motion.snappy) { offset = 0 }
                })
                .sensoryFeedback(.impact(weight: .medium), trigger: armed) { _, now in now }
        } else {
            content
        }
    }
}

private struct RowSwipesKey: EnvironmentKey { static let defaultValue = true }

extension EnvironmentValues {
    /// Faux dans une `List`, qui a ses propres glissements.
    var rowSwipes: Bool {
        get { self[RowSwipesKey.self] }
        set { self[RowSwipesKey.self] = newValue }
    }
}
