import SwiftUI

/// Un titre trop long pour sa place défile doucement, puis revient au début ; sinon c'est un texte ordinaire.
struct Marquee<Label: View>: View {
    /// Change avec le contenu : le défilement repart du début.
    let id: String
    var gap: CGFloat = 46
    @ViewBuilder var label: Label

    @State private var labelWidth: CGFloat = 0
    @State private var boxWidth: CGFloat = 0
    @State private var offset: CGFloat = 0
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private var overflows: Bool { labelWidth > boxWidth + 1 && boxWidth > 0 }
    private var scrolls: Bool { overflows && !reduceMotion }

    var body: some View {
        // Le texte tronqué fixe la hauteur et la largeur ; celui qui défile est posé dessus.
        label
            .lineLimit(1)
            .opacity(scrolls ? 0 : 1)
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { boxWidth = $0 }
            .background(alignment: .leading) {
                label.lineLimit(1).fixedSize().hidden()
                    .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { labelWidth = $0 }
                    .accessibilityHidden(true)
            }
            .overlay(alignment: .leading) {
                if scrolls {
                    HStack(spacing: gap) {
                        label.lineLimit(1).fixedSize()
                        label.lineLimit(1).fixedSize().accessibilityHidden(true)
                    }
                    .offset(x: offset)
                    .frame(width: boxWidth, alignment: .leading)
                    .clipped()
                    .mask {
                        HStack(spacing: 0) {
                            LinearGradient(colors: [.black.opacity(offset < -1 ? 0 : 1), .black], startPoint: .leading, endPoint: .trailing).frame(width: 14)
                            Color.black
                            LinearGradient(colors: [.black, .clear], startPoint: .leading, endPoint: .trailing).frame(width: 22)
                        }
                    }
                }
            }
            .task(id: "\(id)|\(scrolls)|\(Int(labelWidth))") {
                offset = 0
                guard scrolls else { return }
                while !Task.isCancelled {
                    try? await Task.sleep(for: .seconds(2.5))
                    guard !Task.isCancelled else { return }
                    let distance = labelWidth + gap
                    let duration = Double(distance) / 32
                    withAnimation(.linear(duration: duration)) { offset = -distance }
                    try? await Task.sleep(for: .seconds(duration))
                    guard !Task.isCancelled else { return }
                    // La copie est exactement là où était l'original : le retour ne se voit pas.
                    var instant = Transaction()
                    instant.disablesAnimations = true
                    withTransaction(instant) { offset = 0 }
                }
            }
    }
}
