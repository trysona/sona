import SwiftUI

/// La cover d'une radio, la même que sur le site (`radioArt`) : un artiste de la station détouré en noir et blanc, le nom
/// en très grand, un motif de gros pixels qui respire, et le logo. Sans portrait (serveur sans modèle), le reste suffit.
struct RadioArt: View {
    let radio: RadioStation
    let size: CGFloat

    private var words: [String] { radio.title.split(whereSeparator: \.isWhitespace).map(String.init) }
    /// La taille suit le mot le plus long pour qu'aucun ne déborde.
    private var titleSize: CGFloat { size * min(0.21, 1.12 / CGFloat(max(1, words.map(\.count).max() ?? 1))) }

    var body: some View {
        ZStack(alignment: .topLeading) {
            Color(red: 12 / 255, green: 12 / 255, blue: 14 / 255)
            VStack(alignment: .leading, spacing: -titleSize * 0.22) {
                ForEach(Array(words.enumerated()), id: \.offset) { _, word in
                    Text(word.uppercased()).lineLimit(1).fixedSize()
                }
            }
            .font(.system(size: titleSize, weight: .black))
            .tracking(-titleSize * 0.04)
            .foregroundStyle(.white)
            .shadow(color: .black.opacity(0.55), radius: 9, y: 2)
            .padding(.leading, size * 0.07)
            .padding(.top, size * 0.06)
            // Le portrait passe devant le titre et derrière les carrés.
            if let cover = radio.coverURL {
                CachedImage(url: cover, side: size, fit: true)
                    .grayscale(1)
                    .contrast(1.08)
                    .frame(width: size * 0.84, height: size * 0.66, alignment: .bottom)
                    .frame(width: size, height: size, alignment: .bottom)
            }
            RadioPixels(id: radio.id)
            SonaMark().fill(.white)
                .frame(width: size * 0.13, height: size * 0.13)
                .shadow(color: .black.opacity(0.7), radius: 3, y: 1)
                .padding(size * 0.07)
                .frame(width: size, height: size, alignment: .bottomLeading)
        }
        .frame(width: size, height: size)
        .clipped()
        .accessibilityHidden(true)
    }
}

/// Gros « pixels » blancs, en trois calques qui respirent à tour de rôle. Le tirage dépend de la radio (même suite que
/// `radioPixels` sur le site) : chaque cover garde son propre motif.
private struct RadioPixels: View {
    private struct Pixel { let x, y: Int; let opacity: Double }

    @Environment(\.accessibilityReduceMotion) private var still
    @State private var lit = false
    private let layers: [[Pixel]]

    init(id: String) {
        var seed = id.utf16.reduce(UInt32(7)) { $0 &* 31 &+ UInt32($1) }
        if seed == 0 { seed = 1 }
        func random() -> Double {
            seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5
            return Double(seed) / 4_294_967_296
        }
        var layers: [[Pixel]] = [[], [], []]
        for y in 0..<5 {
            for x in 0..<5 where random() >= 0.3 {
                let layer = Int(random() * 3)
                let first = random(), second = random()
                layers[layer].append(Pixel(x: x, y: y, opacity: 0.05 + first * second * 0.5))
            }
        }
        self.layers = layers
    }

    var body: some View {
        ZStack {
            ForEach(0..<3, id: \.self) { index in
                Canvas { context, size in
                    let cell = size.width / 5
                    for pixel in layers[index] {
                        let rect = CGRect(x: (CGFloat(pixel.x) + 0.04) * cell, y: (CGFloat(pixel.y) + 0.04) * cell, width: 0.92 * cell, height: 0.92 * cell)
                        context.fill(Path(roundedRect: rect, cornerRadius: 0.07 * cell), with: .color(.white.opacity(pixel.opacity)))
                    }
                }
                .opacity(still ? 0.45 : lit ? 0.7 : 0.2)
                .animation(still ? nil : .easeInOut(duration: 2.4).repeatForever(autoreverses: true).delay(Double(index) * 0.8), value: lit)
            }
        }
        .allowsHitTesting(false)
        .onAppear { lit = true }
    }
}

extension RadioStation {
    /// Le portrait détouré servi par Sona (public, comme sur le site).
    var coverURL: String? {
        APIConfig.shared.baseURL?.appendingPathComponent("radios/\(id)/cover").absoluteString
    }
}
