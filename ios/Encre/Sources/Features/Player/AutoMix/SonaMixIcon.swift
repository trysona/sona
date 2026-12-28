import SwiftUI

/// Icône de SonaMix : une ligne par titre. Éteint, elles courent côte à côte ; allumé, elles se tressent et ondulent ; pendant un mix, elles s'emballent.
struct SonaMixIcon: View {
    enum Mode { case off, on, mixing }
    var state: Mode
    @Environment(\.accessibilityReduceMotion) private var still

    var body: some View {
        TimelineView(.animation(minimumInterval: 1 / 40, paused: still || state == .off)) { time in
            let turn = still ? 0.6 : time.date.timeIntervalSinceReferenceDate * (state == .mixing ? 4.6 : 1.7)
            ZStack {
                strand(-1, turn).opacity(0.45)
                strand(1, turn)
            }
            .animation(Motion.bouncy, value: state)
        }
        .aspectRatio(1, contentMode: .fit)
        .accessibilityHidden(true)
    }

    private func strand(_ side: CGFloat, _ turn: Double) -> some View {
        SonaMixStrand(side: side, turn: turn.truncatingRemainder(dividingBy: 2 * .pi), braid: state == .off ? 0 : 1, swell: state == .mixing ? 0.34 : 0.27)
    }
}

/// Une des deux lignes : `braid` 0 = droite, 1 = tressée avec l'autre.
private struct SonaMixStrand: Shape {
    let side: CGFloat, turn: Double
    var braid: CGFloat, swell: CGFloat
    var animatableData: AnimatablePair<CGFloat, CGFloat> {
        get { .init(braid, swell) }
        set { braid = newValue.first; swell = newValue.second }
    }

    func path(in rect: CGRect) -> Path {
        let s = min(rect.width, rect.height)
        var path = Path()
        for i in 0...32 {
            let u = CGFloat(i) / 32, wave = CGFloat(cos(2 * .pi * Double(u) - turn))
            let point = CGPoint(x: rect.midX + s * (0.84 * u - 0.42), y: rect.midY - side * s * ((1 - braid) * 0.17 + braid * swell * wave))
            if i == 0 { path.move(to: point) } else { path.addLine(to: point) }
        }
        return path.strokedPath(StrokeStyle(lineWidth: s * 0.105, lineCap: .round, lineJoin: .round))
    }
}

/// Pastille du lecteur pendant un mix : l'icône s'emballe, un reflet fait le tour du bord.
struct SonaMixBadge: View {
    let detail: String
    @Environment(\.accessibilityReduceMotion) private var still

    var body: some View {
        HStack(spacing: 6) {
            SonaMixIcon(state: .mixing).frame(width: 17, height: 17)
            Text("SonaMix").fontWeight(.bold)
            if !detail.isEmpty { Text(detail).foregroundStyle(Tone.secondary).contentTransition(.opacity) }
        }
        .font(Typo.caption)
        .foregroundStyle(Tone.primary)
        .lineLimit(1)
        .padding(.horizontal, 11)
        .padding(.vertical, 5)
        .background(Capsule().fill(Color.white.opacity(0.14)))
        .overlay {
            TimelineView(.animation(minimumInterval: 1 / 40, paused: still)) { time in
                let turn = still ? 0 : (time.date.timeIntervalSinceReferenceDate * 150).truncatingRemainder(dividingBy: 360)
                Capsule().strokeBorder(AngularGradient(colors: [.white.opacity(0.08), .white.opacity(0.08), .white.opacity(0.9), .white.opacity(0.08)], center: .center, angle: .degrees(turn)), lineWidth: 1)
            }
        }
        .transition(.scale(scale: 0.7).combined(with: .opacity))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(detail.isEmpty ? "SonaMix" : "SonaMix, \(detail)")
    }
}
