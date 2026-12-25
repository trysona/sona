import SwiftUI

// Les pièces de l'écran de connexion (`LoginView`).

enum LoginFocus { case email, password, code }

/// Un titre qui s'écrit lettre par lettre : chacune monte et devient nette (comme « ona » dans l'intro du site).
struct LetterReveal: TextRenderer, Animatable {
    var progress: Double

    var animatableData: Double {
        get { progress }
        set { progress = newValue }
    }

    var displayPadding: EdgeInsets { EdgeInsets(top: 24, leading: 24, bottom: 24, trailing: 24) }

    func draw(layout: Text.Layout, in context: inout GraphicsContext) {
        let letters = layout.flatMap { $0 }.flatMap { $0 }
        for (i, letter) in letters.enumerated() {
            let p = min(1, max(0, (progress * Double(letters.count + 5) - Double(i)) / 5))
            guard p > 0 else { continue }
            let shown = 1 - pow(1 - p, 3)
            var copy = context
            copy.opacity = shown
            copy.translateBy(x: 0, y: (1 - shown) * letter.typographicBounds.rect.height * 0.35)
            if shown < 1 { copy.addFilter(.blur(radius: (1 - shown) * 12)) }
            copy.draw(letter)
        }
    }
}

struct LoginTitle: View {
    let text: String
    let size: CGFloat
    /// Faux tant que l'animation d'ouverture cache l'écran.
    var shown = true
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var progress = 0.0

    var body: some View {
        Text(text)
            .v3Title(size)
            .textRenderer(LetterReveal(progress: reduceMotion ? 1 : progress))
            .onChange(of: shown, initial: true) { _, now in
                if now { withAnimation(.linear(duration: 0.35 + Double(text.count) * 0.05)) { progress = 1 } }
            }
            .accessibilityAddTraits(.isHeader)
    }
}

/// Entrée en cascade : flou, fondu et montée, décalés par rang.
private struct EnterModifier: ViewModifier {
    let index: Int
    let shown: Bool
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func body(content: Content) -> some View {
        content
            .opacity(shown ? 1 : 0)
            .blur(radius: shown || reduceMotion ? 0 : 8)
            .offset(y: shown || reduceMotion ? 0 : 26)
            .animation(.spring(response: 0.6, dampingFraction: 0.82).delay(Double(index) * 0.07), value: shown)
    }
}

/// D'une étape à l'autre : l'ancienne monte et se floute, la suivante arrive d'en dessous.
struct StepTransition: Transition {
    func body(content: Content, phase: TransitionPhase) -> some View {
        content
            .opacity(phase.isIdentity ? 1 : 0)
            .blur(radius: phase.isIdentity ? 0 : 12)
            .offset(y: phase == .willAppear ? 34 : phase == .didDisappear ? -34 : 0)
    }
}

extension View {
    func enter(_ index: Int, shown: Bool) -> some View { modifier(EnterModifier(index: index, shown: shown)) }

    /// Secoue de gauche à droite à chaque changement de `trigger` (adresse ou code refusé).
    func shake(_ trigger: Int) -> some View {
        keyframeAnimator(initialValue: CGFloat(0), trigger: trigger) { view, x in
            view.offset(x: x)
        } keyframes: { _ in
            KeyframeTrack {
                LinearKeyframe(-10, duration: 0.06)
                LinearKeyframe(9, duration: 0.08)
                LinearKeyframe(-6, duration: 0.08)
                SpringKeyframe(0, duration: 0.3, spring: .snappy)
            }
        }
    }
}

/// Bouton de l'écran de connexion : plein (blanc) ou translucide, avec le logo de la plateforme ou un symbole.
struct LoginButton: View {
    let title: String
    var logo: String?
    var symbol: String?
    var solid = false
    var isLoading = false
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 10) {
                if isLoading {
                    ProgressView().tint(solid ? .black : .white).frame(width: 20, height: 20)
                } else if let logo {
                    Image(logo).resizable().scaledToFit().frame(width: 20, height: 20)
                } else if let symbol {
                    Image(systemName: symbol).font(.system(size: 16, weight: .semibold))
                }
                Text(title).lineLimit(1).minimumScaleFactor(0.8).contentTransition(.opacity)
            }
            .font(Typo.headline)
            .foregroundStyle(solid ? Tone.background : Tone.primary)
            .frame(maxWidth: .infinity)
            .frame(height: 56)
            .background(RoundedRectangle(cornerRadius: 16, style: .continuous).fill(Color.white.opacity(solid ? 1 : 0.08)))
            .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(Color.white.opacity(solid ? 0 : 0.08), lineWidth: 1))
            .animation(Motion.snappy, value: isLoading)
        }
        .buttonStyle(.pressable(scale: 0.97))
    }
}

/// Champ de saisie : le contour s'allume quand on y écrit, une coche apparaît quand la saisie est bonne.
struct LoginField: View {
    let placeholder: String
    @Binding var text: String
    var secure = false
    var keyboard: UIKeyboardType = .default
    var content: UITextContentType?
    var isValid = false
    var focus: FocusState<LoginFocus?>.Binding?
    var id: LoginFocus?
    @State private var reveals = false

    private var isFocused: Bool { id != nil && focus?.wrappedValue == id }

    var body: some View {
        HStack(spacing: 10) {
            Group {
                if secure && !reveals {
                    SecureField(placeholder, text: $text)
                } else {
                    TextField(placeholder, text: $text).keyboardType(keyboard)
                }
            }
            .textContentType(content)
            .autocorrectionDisabled()
            .textInputAutocapitalization(.never)
            .font(Bricolage.font(18, .medium))
            .modifier(Focused(focus: focus, id: id))
            if secure {
                Button { reveals.toggle() } label: {
                    Image(systemName: reveals ? "eye.slash.fill" : "eye.fill")
                        .contentTransition(.symbolEffect(.replace))
                        .foregroundStyle(Tone.secondary)
                        .frame(width: 44, height: 44)
                }
                .accessibilityLabel(reveals ? "Masquer le mot de passe" : "Afficher le mot de passe")
            } else if isValid {
                Image(systemName: "checkmark.circle.fill")
                    .foregroundStyle(.white)
                    .transition(.scale(scale: 0.3).combined(with: .opacity))
            }
        }
        .padding(.leading, 18)
        .padding(.trailing, secure ? 6 : 18)
        .frame(height: 60)
        .background(RoundedRectangle(cornerRadius: 16, style: .continuous).fill(Color.white.opacity(isFocused ? 0.09 : 0.06)))
        .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(Color.white.opacity(isFocused ? 0.75 : 0.12), lineWidth: isFocused ? 1.5 : 1))
        .shadow(color: .white.opacity(isFocused ? 0.12 : 0), radius: 16)
        .animation(Motion.snappy, value: isFocused)
        .animation(Motion.bouncy, value: isValid)
    }
}

private struct Focused: ViewModifier {
    let focus: FocusState<LoginFocus?>.Binding?
    let id: LoginFocus?

    func body(content: Content) -> some View {
        if let focus, let id { content.focused(focus, equals: id) } else { content }
    }
}

/// Le code reçu par e-mail, un chiffre par case. Un seul vrai champ, invisible, par-dessus : le clavier propose
/// le code et le collage marche.
struct CodeField: View {
    @Binding var code: String
    let focus: FocusState<LoginFocus?>.Binding

    /// Six chiffres (réglage de Supabase) ; les cases suivent si le code collé est plus long.
    static let length = 6
    static let longest = 8

    var body: some View {
        let isFocused = focus.wrappedValue == .code
        let count = max(Self.length, code.count)
        let digits = Array(code)
        ZStack {
            HStack(spacing: 8) {
                ForEach(0..<count, id: \.self) { i in
                    let active = isFocused && i == min(digits.count, count - 1)
                    ZStack {
                        RoundedRectangle(cornerRadius: 14, style: .continuous).fill(Color.white.opacity(i < digits.count ? 0.12 : 0.06))
                        RoundedRectangle(cornerRadius: 14, style: .continuous)
                            .strokeBorder(Color.white.opacity(active ? 0.85 : 0.12), lineWidth: active ? 1.5 : 1)
                        if i < digits.count {
                            Text(String(digits[i]))
                                .font(Bricolage.font(28, .bold))
                                .transition(.scale(scale: 0.4).combined(with: .opacity).combined(with: .offset(y: 14)))
                        }
                    }
                    .frame(height: 64)
                    .scaleEffect(active ? 1.05 : 1)
                }
            }
            .animation(Motion.bouncy, value: code)
            .animation(Motion.snappy, value: isFocused)
            .accessibilityHidden(true)
            TextField("", text: $code)
                .keyboardType(.numberPad)
                .textContentType(.oneTimeCode)
                .focused(focus, equals: .code)
                .foregroundStyle(.clear)
                .tint(.clear)
                .frame(height: 64)
                .contentShape(Rectangle())
                .accessibilityLabel("Code reçu par e-mail")
        }
    }
}
