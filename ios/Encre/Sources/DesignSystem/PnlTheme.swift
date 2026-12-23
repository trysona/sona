import Combine
import CoreText
import SwiftUI

// MARK: - Détection

/// Thème « PNL », réservé à PNL, Ademo et N.O.S : mêmes règles que `pnlMember` du site (`web/app.js`).
enum Pnl {
    private static let names = ["pnl": "PNL", "ademo": "Ademo", "n o s": "N.O.S", "nos": "N.O.S"]

    /// Minuscules, sans accents ni ponctuation, mots séparés d'une espace.
    private static func words(_ text: String) -> String {
        let plain = text.folding(options: [.diacriticInsensitive, .caseInsensitive], locale: nil).lowercased()
        return plain.split { !$0.isLetter && !$0.isNumber }.joined(separator: " ")
    }

    /// La section d'un crédit : « Ademo » ou « N.O.S » en solo, « PNL » à deux, `nil` si ce n'est pas eux.
    /// Seul le premier nom compte : « DTF, Ademo » est un titre de DTF.
    static func member(_ credit: String?) -> String? {
        let found = (credit ?? "")
            .replacingOccurrences(of: #",|&|\bfeat\b\.?|\bft\b\.?"#, with: "\u{1F}", options: [.regularExpression, .caseInsensitive])
            .split(separator: "\u{1F}", omittingEmptySubsequences: false)
            .map { names[words(String($0))] }
        guard let first = found.first ?? nil else { return nil }
        return found.contains("Ademo") && found.contains("N.O.S") ? "PNL" : first
    }

    struct Release: Identifiable {
        /// Identifiant de l'album chez Deezer.
        let id: String
        let title: String
        let year: String
        let hash: String
    }

    static let releases = [
        Release(id: "9715130", title: "Que la famille", year: "2015", hash: "5e78b468cd3f76c74f29262ec450b472"),
        Release(id: "11524812", title: "Le monde Chico", year: "2015", hash: "3c0d34f7576d81c8f269570d9806fb88"),
        Release(id: "113275592", title: "Dans la légende", year: "2016", hash: "3722b6f876813ecf4bdf75443bf02da1"),
        Release(id: "116180752", title: "Deux frères", year: "2019", hash: "6e14fef7ed2c5684a36badd00b693036"),
    ]

    /// Leur D.A., ce sont leurs pochettes : lues chez Deezer, rien n'est copié dans l'app.
    static func cover(_ hash: String, size: Int = 1000) -> String {
        "https://cdn-images.dzcdn.net/images/cover/\(hash)/\(size)x\(size)-000000-80-0-0.jpg"
    }

    /// « Deux frères ».
    static let art = releases[3].hash
}

// MARK: - État du thème

/// Allumé sur une page de PNL (exclus, artiste, album) ou pendant un de leurs titres. Un seul thème
/// réservé à la fois : quand il change, GTA VI et archive se revérifient et s'effacent devant lui.
@MainActor
final class PnlTheme: ObservableObject {
    static let shared = PnlTheme()

    @Published private(set) var on = false
    private var pages: Set<String> = []
    private var cancellables = Set<AnyCancellable>()

    private init() {
        PnlFont.register()
        PlayerManager.shared.$current
            .map { _ in () }
            .merge(with: ConnectManager.shared.objectWillChange.map { _ in () }.throttle(for: .milliseconds(400), scheduler: RunLoop.main, latest: true),
                   RemoteFlag.shared.objectWillChange.map { _ in () })
            .receive(on: DispatchQueue.main)
            .sink { [weak self] _ in self?.refresh() }
            .store(in: &cancellables)
    }

    func setPage(_ key: String, active: Bool) {
        if active { pages.insert(key) } else { pages.remove(key) }
        refresh()
    }

    /// À rappeler quand le réglage change.
    func refresh() {
        let enabled = UserDefaults.standard.object(forKey: Look.pnlKey) as? Bool ?? true
        // La page l'emporte sur le titre en cours : une page GTA VI affichée garde la main.
        let want = enabled && (!pages.isEmpty
            || (!GtaTheme.shared.hasPages && Pnl.member(GtaTheme.listeningTrack?.artist) != nil))
        guard want != on else { return }
        withAnimation(.easeInOut(duration: 0.5)) { on = want }
        GtaTheme.shared.refresh()
        ArchiveTheme.shared.refresh()
    }
}

// MARK: - Police et décor

/// Bricolage Grotesque ExtraBold, la police du titre PNL sur le site (licence OFL, à côté du fichier).
enum PnlFont {
    private static let name = "BricolageGrotesque-ExtraBold"

    static func register() { _ = registered }

    private static let registered: Void = {
        if let url = Bundle.main.url(forResource: PnlFont.name, withExtension: "ttf") {
            CTFontManagerRegisterFontsForURL(url as CFURL, .process, nil)
        }
    }()

    static func title(_ size: CGFloat) -> Font {
        register()
        return .custom(name, fixedSize: size)
    }
}

/// Pas de décor inventé : « Deux frères » flouté derrière, quelques étoiles, le noir.
struct PnlBackdrop: View {
    var body: some View {
        GeometryReader { geo in
            ZStack {
                Color.black
                AsyncImage(url: URL(string: Pnl.cover(Pnl.art, size: 500))) { image in
                    image.resizable().scaledToFill()
                } placeholder: {
                    Color.black
                }
                .frame(width: geo.size.width, height: geo.size.height)
                .blur(radius: 70, opaque: true)
                .saturation(1.25)
                // Calculé une fois puis gardé en image : un flou plein écran, refait à chaque défilement, est ruineux.
                .drawingGroup()
                .opacity(0.34)
                stars
            }
            .frame(width: geo.size.width, height: geo.size.height)
            .clipped()
        }
        .ignoresSafeArea()
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    /// Toujours le même ciel : un tirage à graine fixe.
    private var stars: some View {
        Canvas { context, size in
            var seed: UInt64 = 7
            func next() -> CGFloat {
                seed = seed &* 6_364_136_223_846_793_005 &+ 1_442_695_040_888_963_407
                return CGFloat(seed >> 40) / CGFloat(1 << 24)
            }
            for _ in 0..<140 {
                let radius = 0.35 + next() * next() * 1.1
                let spot = CGRect(x: next() * size.width, y: next() * size.height, width: radius * 2, height: radius * 2)
                context.fill(Path(ellipseIn: spot), with: .color(.white.opacity(0.18 + Double(next()) * 0.45)))
            }
        }
    }
}

// MARK: - Page

/// Déclare qu'une page affichée est (ou n'est plus) une page de PNL.
private struct PnlPageModifier: ViewModifier {
    let key: String
    let active: Bool

    func body(content: Content) -> some View {
        content
            .onAppear { PnlTheme.shared.setPage(key, active: active) }
            .onChange(of: active) { _, value in PnlTheme.shared.setPage(key, active: value) }
            .onDisappear { PnlTheme.shared.setPage(key, active: false) }
    }
}

extension View {
    func pnlPage(_ key: String, active: Bool) -> some View { modifier(PnlPageModifier(key: key, active: active)) }
}
