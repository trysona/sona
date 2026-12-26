import SwiftUI

/// Direction artistique « v3 », celle de Sona sur Windows : noir (#0A0A0A), blanc, et des gris obtenus par
/// transparence du blanc — rien d'autre. La seule couleur de l'app vient des
/// pochettes elles-mêmes (fond du lecteur, halo des fiches album), comme
/// dans Musique.
enum Tone {
    /// Le noir de Sona (`--canvas` du site) : un cheveu au-dessus du noir pur.
    static let background = Color(hex: 0x0A0A0A)
    /// Cartes, champs, boutons secondaires : à peine détachés du fond.
    static let surface = Color.white.opacity(0.07)
    static let surfaceStrong = Color.white.opacity(0.12)
    static let separator = Color.white.opacity(0.08)

    static let primary = Color.white
    static let secondary = Color.white.opacity(0.6)
    static let tertiary = Color.white.opacity(0.45)

    /// Réservé aux erreurs : un rouge doux, jamais une couleur d'interface.
    static let danger = Color(red: 1, green: 0.42, blue: 0.42)
}

/// Bricolage Grotesque, la police de Sona sur Windows et le site (licence OFL, à côté des fichiers). Déclarée dans
/// `UIAppFonts` (project.yml) ; seuls les chiffres des durées restent en police système, à chasse fixe.
enum Bricolage {
    enum Weight: String { case medium = "Medium", semibold = "SemiBold", bold = "Bold", extrabold = "ExtraBold" }

    static func font(_ size: CGFloat, _ weight: Weight) -> Font {
        .custom("BricolageGrotesque-\(weight.rawValue)", fixedSize: size)
    }
}

enum Typo {
    static let hero = Bricolage.font(40, .extrabold)
    static let largeTitle = Bricolage.font(32, .extrabold)
    static let title = Bricolage.font(22, .bold)
    static let headline = Bricolage.font(17, .semibold)
    static let body = Bricolage.font(16, .medium)
    static let rowTitle = Bricolage.font(16, .medium)
    static let rowSubtitle = Bricolage.font(14, .medium)
    static let caption = Bricolage.font(12, .semibold)
    static let mono = Font.system(size: 12, weight: .medium).monospacedDigit()
    /// Les grands titres de page (« Ce soir. », « Clips. ») : très gras, interlettrage serré (voir `v3Title`).
    static func display(_ size: CGFloat) -> Font { Bricolage.font(size, .extrabold) }
}

enum Motion {
    /// Ressort par défaut de l'app : vif, sans rebond appuyé.
    static let snappy = Animation.spring(response: 0.35, dampingFraction: 0.85)
    static let smooth = Animation.spring(response: 0.55, dampingFraction: 0.9)
    static let bouncy = Animation.spring(response: 0.45, dampingFraction: 0.68)
}

extension Color {
    init(hex: UInt32) {
        let r = Double((hex >> 16) & 0xFF) / 255
        let g = Double((hex >> 8) & 0xFF) / 255
        let b = Double(hex & 0xFF) / 255
        self.init(red: r, green: g, blue: b)
    }
}

// MARK: - Textes

/// « 1 titre », « 12 titres ».
func nb(_ count: Int, _ word: String) -> String { "\(count) \(word)\(count > 1 ? "s" : "")" }

// MARK: - Boutons

/// Enfoncement au toucher (léger rétrécissement + atténuation) pour tout ce
/// qui se tape : la réponse tactile qui donne à l'app sa sensation « native ».
struct PressableStyle: ButtonStyle {
    var scale: CGFloat = 0.96

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .contentShape(Rectangle())
            .scaleEffect(configuration.isPressed ? scale : 1)
            .opacity(configuration.isPressed ? 0.75 : 1)
            .animation(Motion.snappy, value: configuration.isPressed)
    }
}

extension ButtonStyle where Self == PressableStyle {
    static var pressable: PressableStyle { PressableStyle() }
    static func pressable(scale: CGFloat) -> PressableStyle { PressableStyle(scale: scale) }
}

/// Bouton plein (blanc sur noir) ou contour, pleine largeur, angles à peine arrondis comme `.v3-solid` / `.v3-outline`
/// sur Windows — les « Lecture » / « Aléatoire » des fiches.
struct PillButton: View {
    enum Kind { case primary, secondary }

    let title: String
    let systemImage: String
    var kind: Kind = .primary
    var isLoading = false
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 8) {
                if isLoading {
                    ProgressView().tint(kind == .primary ? .black : .white)
                } else {
                    Image(systemName: systemImage)
                }
                Text(title)
            }
            .font(Typo.headline)
            .foregroundStyle(kind == .primary ? Tone.background : Tone.primary)
            .frame(maxWidth: .infinity)
            .frame(height: 50)
            .background(
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .fill(kind == .primary ? Color.white : Color.clear)
            )
            .overlay(
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .strokeBorder(Color.white.opacity(0.22), lineWidth: kind == .primary ? 0 : 1)
            )
        }
        .buttonStyle(.pressable)
        .disabled(isLoading)
    }
}

/// Les boutons d'action d'une page v3 (`.v3-solid` / `.v3-outline`) : 40 pt de haut, angles à peine arrondis.
/// Plein pour l'action principale (Lecture), contour pour le reste.
struct V3Button: View {
    let title: String
    var systemImage: String?
    var solid = false
    /// Prend toute la largeur offerte (deux boutons côte à côte).
    var fills = false
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 8) {
                if let systemImage { Image(systemName: systemImage).font(.system(size: 14, weight: .bold)) }
                Text(title).lineLimit(1)
            }
            .font(Bricolage.font(14, solid ? .bold : .semibold))
            .foregroundStyle(solid ? Tone.background : Tone.primary)
            .padding(.horizontal, solid ? 22 : 18)
            .frame(maxWidth: fills ? .infinity : nil)
            .frame(height: 40)
            .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(solid ? Color.white : Color.clear))
            .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(Color.white.opacity(solid ? 0 : 0.22), lineWidth: 1))
        }
        .buttonStyle(.pressable(scale: 0.95))
    }
}

// MARK: - Apparition en cascade

/// Fondu + léger glissement vers le haut à la première apparition, décalé
/// par `index` : les sections d'un écran se posent l'une après l'autre au
/// lieu d'apparaître d'un bloc.
private struct RevealModifier: ViewModifier {
    let index: Int
    @State private var shown = false

    func body(content: Content) -> some View {
        content
            .opacity(shown ? 1 : 0)
            .offset(y: shown ? 0 : 8)
            .onAppear {
                guard !shown else { return }
                withAnimation(Motion.smooth.delay(Double(min(index, 8)) * 0.06)) { shown = true }
            }
    }
}

extension View {
    func reveal(_ index: Int = 0) -> some View {
        modifier(RevealModifier(index: index))
    }

}

extension Text {
    /// Titre de page v3 : Bricolage ExtraBold, interlettrage serré, texte en dégradé blanc (comme `.v3-title`).
    func v3Title(_ size: CGFloat = 64) -> some View {
        font(Typo.display(size))
            .tracking(-size * 0.05)
            .foregroundStyle(LinearGradient(
                stops: [
                    .init(color: Color.white, location: 0),
                    .init(color: Color.white.opacity(0.68), location: 0.52),
                    .init(color: Color.white, location: 1),
                ],
                startPoint: .top, endPoint: .bottom
            ))
            .lineLimit(1)
            .minimumScaleFactor(0.6)
    }
}

extension View {

    /// Les vignettes d'une rangée horizontale rétrécissent et s'estompent en
    /// sortant de l'écran : la rangée respire au défilement.
    func carouselItem() -> some View {
        scrollTransition(.interactive, axis: .horizontal) { content, phase in
            content
                .scaleEffect(phase.isIdentity ? 1 : 0.9)
                .opacity(phase.isIdentity ? 1 : 0.55)
        }
    }
}

// MARK: - Transition « zoom » vers les fiches

/// Espace de noms partagé par la vignette tapée et la fiche ouverte :
/// `.navigationTransition(.zoom)` fait alors grandir la pochette jusqu'à
/// devenir la page (et la rétrécit au retour, geste interactif compris),
/// exactement comme Photos ou Musique.
private struct ZoomNamespaceKey: EnvironmentKey {
    static let defaultValue: Namespace.ID? = nil
}

extension EnvironmentValues {
    var zoomNamespace: Namespace.ID? {
        get { self[ZoomNamespaceKey.self] }
        set { self[ZoomNamespaceKey.self] = newValue }
    }
}

private struct ZoomSourceModifier: ViewModifier {
    let route: Route
    @Environment(\.zoomNamespace) private var namespace

    @ViewBuilder
    func body(content: Content) -> some View {
        if let namespace {
            content.matchedTransitionSource(id: route, in: namespace)
        } else {
            content
        }
    }
}

private struct ZoomDestinationModifier: ViewModifier {
    let route: Route
    @Environment(\.zoomNamespace) private var namespace

    @ViewBuilder
    func body(content: Content) -> some View {
        if let namespace {
            content.navigationTransition(.zoom(sourceID: route, in: namespace))
        } else {
            content
        }
    }
}

extension View {
    func zoomSource(_ route: Route) -> some View { modifier(ZoomSourceModifier(route: route)) }
    func zoomDestination(_ route: Route) -> some View { modifier(ZoomDestinationModifier(route: route)) }
}
