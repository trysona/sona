import AuthenticationServices
import SwiftUI

/// Premier écran : compte Sona (ou Last.fm sur un serveur sans comptes). L'accueil ne montre que l'essentiel (Google,
/// Discord, GitHub, e-mail) ; l'e-mail, le mot de passe et le code s'ouvrent à sa place. Appui long sur le « S » :
/// réglages avancés (autre serveur, jeton d'administrateur), comme sur Android.
struct LoginView: View {
    enum Step: String { case welcome, email, code }

    @EnvironmentObject private var auth: AuthManager
    @ObservedObject private var config = APIConfig.shared
    @Environment(\.webAuthenticationSession) private var webAuthenticationSession
    @Environment(\.launchCovered) private var launchCovered
    /// Ouvrir Mail peut fermer l'app : l'adresse et l'étape du code sont retenues le temps que le code reste valable.
    @AppStorage("encre.login.codeEmail") private var pendingEmail = ""
    @AppStorage("encre.login.codeAt") private var pendingAt = 0.0
    @State private var step = Step.welcome
    @State private var usesPassword = false
    @State private var email = ""
    @State private var password = ""
    @State private var code = ""
    @FocusState private var focus: LoginFocus?
    @State private var echo = EchoState()
    /// L'écran est découvert (fin de l'animation d'ouverture) : l'entrée peut se jouer.
    @State private var entered = false
    /// Plateforme en cours : elle seule tourne.
    @State private var busy: String?
    @State private var showsAdvanced = false
    @State private var shakes = 0

    @State private var captcha = ""
    /// Le jeton anti-robot ne sert qu'une fois : changer de tour recrée le widget.
    @State private var captchaRound = 0
    @State private var captchaLate = false
    /// Cloudflare veut une action de la personne : le widget, caché sinon, se montre.
    @State private var captchaAsks = false
    /// Bouton touché avant la fin de la vérification : la demande part dès qu'elle arrive.
    @State private var waiting = false

    init(step: Step = .welcome, usesPassword: Bool = false) {
        _step = State(initialValue: step)
        _usesPassword = State(initialValue: usesPassword)
    }

    private var validEmail: Bool { email.trimmingCharacters(in: .whitespaces).wholeMatch(of: #/\S+@\S+\.\S+/#) != nil }
    private var showsCaptcha: Bool { captchaAsks || (captchaLate && captcha.isEmpty && !auth.isWorking) }
    private var needsServer: Bool { config.baseURL == nil || config.baseURLString.isEmpty }

    var body: some View {
        GeometryReader { screen in
            let full = CGSize(width: screen.size.width, height: screen.size.height + screen.safeAreaInsets.top + screen.safeAreaInsets.bottom)
            ZStack(alignment: .topLeading) {
                ScrollView {
                    ZStack(alignment: .topLeading) {
                        switch step {
                        case .welcome:
                            welcome.frame(minHeight: screen.size.height, alignment: .bottomLeading).transition(StepTransition())
                        case .email:
                            emailForm.frame(minHeight: screen.size.height, alignment: .topLeading).transition(StepTransition())
                        case .code:
                            codeForm.frame(minHeight: screen.size.height, alignment: .topLeading).transition(StepTransition())
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .topLeading)
                    .padding(.horizontal, 24)
                }
                .scrollBounceBehavior(.basedOnSize)
                .scrollDismissesKeyboard(.interactively)
                if step == .welcome { logoTouch(full, topInset: screen.safeAreaInsets.top) }
            }
        }
        .background {
            // Mesuré à part : le clavier ne doit pas faire bouger le décor.
            GeometryReader { whole in
                EchoField(state: echo, k: step == .welcome ? 0 : 1, topInset: whole.safeAreaInsets.top)
                    .ignoresSafeArea()
            }
            .ignoresSafeArea(.keyboard)
        }
        .background(Tone.background.ignoresSafeArea())
        .animation(Motion.smooth, value: auth.errorMessage)
        .onChange(of: launchCovered, initial: true) { _, covered in
            guard !covered, !entered else { return }
            echo.start = Date()
            entered = true
        }
        .onAppear(perform: resumeCode)
        #if DEBUG
        .task { await film() }
        #endif
        .onChange(of: email) { echo.beat(0.45) }
        .onChange(of: password) { echo.beat(0.45) }
        .onChange(of: captcha) { _, token in
            if waiting, !token.isEmpty { submit() }
        }
        .sensoryFeedback(.error, trigger: shakes)
        .sensoryFeedback(.selection, trigger: step)
        .sheet(isPresented: $showsAdvanced) { AdvancedLoginSheet().environmentObject(auth) }
    }

    // MARK: - Accueil

    private var welcome: some View {
        VStack(alignment: .leading, spacing: 10) {
            LoginTitle(text: auth.hasLegacyAccount ? "Peau neuve." : "Sona.", size: auth.hasLegacyAccount ? 64 : 96, shown: entered)
                .padding(.bottom, -8)
            Text(auth.hasLegacyAccount
                ? "Crée ton compte Sona ou connecte-toi : tes playlists, ton historique et Last.fm te suivent."
                : "Ta musique, tes amis, tes stats.")
                .font(Bricolage.font(19, .medium))
                .foregroundStyle(Tone.secondary)
                .padding(.bottom, 20)
                .enter(2, shown: entered)

            if needsServer {
                LoginField(placeholder: "Adresse du serveur (https://…)", text: $config.baseURLString, keyboard: .URL)
                    .enter(3, shown: entered)
            }
            if auth.supabaseEnabled {
                platform("google", "Continuer avec Google", solid: true).enter(3, shown: entered)
                HStack(spacing: 10) {
                    platform("discord", "Discord")
                    platform("github", "GitHub")
                }
                .enter(4, shown: entered)
                LoginButton(title: "Continuer avec un e-mail", symbol: "envelope.fill") { go(to: .email) }
                    .disabled(auth.isWorking)
                    .enter(5, shown: entered)
            } else {
                LoginButton(title: "Se connecter avec Last.fm", symbol: "dot.radiowaves.left.and.right", solid: true, isLoading: auth.isWorking) {
                    echo.beat()
                    Task { await auth.signInWithLastfm(using: webAuthenticationSession) }
                }
                .disabled(auth.isWorking || config.baseURL == nil)
                .enter(3, shown: entered)
            }
            errorLine
            Text("En continuant, tu acceptes les [conditions](https://trysona.fr/conditions) et la [confidentialité](https://trysona.fr/confidentialite).")
                .font(Bricolage.font(11, .semibold)) // une seule ligne sur iPhone
                .foregroundStyle(Color.white.opacity(0.45))
                .tint(Color.white.opacity(0.7))
                .multilineTextAlignment(.center)
                .frame(maxWidth: .infinity)
                .padding(.top, 8)
                .enter(6, shown: entered)
        }
        .padding(.bottom, 14)
    }

    private func platform(_ id: String, _ title: String, solid: Bool = false) -> some View {
        LoginButton(title: title, logo: "logo-\(id)", solid: solid, isLoading: busy == id) {
            echo.beat()
            busy = id
            Task {
                await auth.signIn(provider: id, using: webAuthenticationSession)
                busy = nil
                finish()
            }
        }
        .disabled(auth.isWorking)
    }

    /// Le grand « S » répond au doigt ; appui long : réglages avancés.
    private func logoTouch(_ full: CGSize, topInset: CGFloat) -> some View {
        let frame = EchoField.markFrame(in: full, topInset: topInset, k: 0)
        return Color.clear
            .contentShape(Rectangle())
            .frame(width: frame.width, height: frame.height)
            .onTapGesture { echo.beat() }
            .onLongPressGesture {
                echo.beat()
                showsAdvanced = true
            }
            .sensoryFeedback(.impact, trigger: showsAdvanced)
            .accessibilityElement()
            .accessibilityLabel("Sona")
            .accessibilityAction(named: "Réglages avancés") { showsAdvanced = true }
            .offset(x: frame.minX, y: frame.minY - topInset)
    }

    // MARK: - E-mail et mot de passe

    private var emailForm: some View {
        VStack(alignment: .leading, spacing: 12) {
            head(usesPassword ? "Te revoilà." : "Ton e-mail.",
                 usesPassword ? "Ton adresse et ton mot de passe." : "On t'envoie un code. Pas encore de compte ? Il se crée tout seul.") { go(to: .welcome) }
            LoginField(placeholder: "Adresse e-mail", text: $email, keyboard: .emailAddress, content: .emailAddress, isValid: validEmail, focus: $focus, id: .email)
                .submitLabel(usesPassword ? .next : .send)
                .onSubmit { if usesPassword { focus = .password } else { submit() } }
                .shake(shakes)
            if usesPassword {
                LoginField(placeholder: "Mot de passe", text: $password, secure: true, content: .password, focus: $focus, id: .password)
                    .submitLabel(.go)
                    .onSubmit(submit)
                    .transition(.opacity.combined(with: .offset(y: -16)))
            }
            // Caché tant que Cloudflare n'a besoin de rien ; jamais de hauteur nulle, le widget ne se lancerait pas.
            Turnstile(token: $captcha, asks: $captchaAsks)
                .frame(height: showsCaptcha ? 70 : 1)
                .opacity(showsCaptcha ? 1 : 0.02)
                .accessibilityHidden(!showsCaptcha)
                .id(captchaRound)
                .task(id: captchaRound) {
                    captchaLate = false
                    captchaAsks = false
                    try? await Task.sleep(for: .seconds(12))
                    if !Task.isCancelled { captchaLate = true }
                }
            if captchaLate && !captchaAsks && captcha.isEmpty && !auth.isWorking {
                quiet("La vérification anti-robot tarde : réessayer") { captchaRound += 1 }
            }
            LoginButton(title: usesPassword ? "Se connecter" : "Recevoir un code", symbol: usesPassword ? "arrow.right" : "paperplane.fill",
                        solid: true, isLoading: waiting || auth.isWorking, action: submit)
                .disabled(waiting || auth.isWorking || email.isEmpty || (usesPassword && password.isEmpty))
                .opacity(email.isEmpty || (usesPassword && password.isEmpty) ? 0.4 : 1)
                .animation(Motion.smooth, value: email.isEmpty || (usesPassword && password.isEmpty))
            errorLine
            quiet(usesPassword ? "Recevoir plutôt un code" : "J'ai un mot de passe") {
                auth.errorMessage = nil
                withAnimation(Motion.smooth) { usesPassword.toggle() }
                focus = usesPassword && validEmail ? .password : .email
            }
        }
        .animation(Motion.smooth, value: showsCaptcha)
        .task {
            // Le clavier attend que l'étape soit posée : les deux animations ne se marchent pas dessus.
            try? await Task.sleep(for: .milliseconds(420))
            if !Task.isCancelled, focus == nil { focus = .email }
        }
    }

    private func submit() {
        guard validEmail else {
            auth.errorMessage = "Cette adresse e-mail n'a pas l'air complète."
            shakes += 1
            return
        }
        guard !usesPassword || !password.isEmpty else { return }
        guard !captcha.isEmpty else {
            waiting = true
            return
        }
        waiting = false
        auth.errorMessage = nil
        echo.beat()
        let used = captcha
        captcha = ""
        Task {
            if usesPassword {
                await auth.signIn(email: email, password: password, captcha: used)
                finish()
            } else if await auth.sendCode(email: email, captcha: used) {
                pendingEmail = email
                pendingAt = Date().timeIntervalSince1970
                go(to: .code)
            } else {
                shakes += 1
            }
            captchaRound += 1
        }
    }

    // MARK: - Code

    private var codeForm: some View {
        VStack(alignment: .leading, spacing: 14) {
            head("Le code.", "Envoyé à \(email). Il est valable une heure : tu peux quitter l'app pour lire tes mails.") { leaveCode() }
            CodeField(code: $code, focus: $focus)
                .shake(shakes)
                .onChange(of: code) { old, new in
                    let clean = String(new.filter(\.isNumber).prefix(CodeField.longest))
                    if clean != new { code = clean; return }
                    echo.beat(0.7)
                    // Dernier chiffre tapé ou code collé : pas besoin de toucher le bouton.
                    if clean.count >= CodeField.length, old.count < CodeField.length { verify() }
                }
            LoginButton(title: "Continuer", symbol: "arrow.right", solid: true, isLoading: auth.isWorking, action: verify)
                .disabled(auth.isWorking || code.count < CodeField.length)
                .opacity(code.count < CodeField.length ? 0.4 : 1)
                .animation(Motion.smooth, value: code.count < CodeField.length)
            errorLine
            Text("Rien reçu ? Regarde tes indésirables. Si tu redemandes un code, seul le dernier marche.")
                .font(Typo.rowSubtitle)
                .foregroundStyle(Color.white.opacity(0.45))
            quiet("Changer d'adresse ou renvoyer un code", action: leaveCode)
        }
        .task {
            try? await Task.sleep(for: .milliseconds(420))
            if !Task.isCancelled { focus = .code }
        }
    }

    private func verify() {
        guard !auth.isWorking else { return }
        Task {
            await auth.verifyCode(email: email, code: code)
            if auth.errorMessage == nil { pendingEmail = "" } else { code = "" }
            finish()
        }
    }

    private func leaveCode() {
        code = ""
        pendingEmail = ""
        go(to: .email)
    }

    /// App fermée pendant qu'on lisait ses mails : on revient à l'étape du code.
    private func resumeCode() {
        #if DEBUG
        if let sample = CapturePreview.value("-sonaEmail") { email = sample }
        if let sample = CapturePreview.value("-sonaCode") { code = sample }
        #endif
        guard step == .welcome, !pendingEmail.isEmpty, Date().timeIntervalSince1970 - pendingAt < 55 * 60 else { return }
        email = pendingEmail
        step = .code
    }

    #if DEBUG
    /// `-sonaLogin film` : l'écran se parcourt tout seul, pour filmer les animations dans la CI.
    private func film() async {
        guard CapturePreview.value("-sonaLogin") == "film" else { return }
        func pause(_ seconds: Double) async { try? await Task.sleep(for: .seconds(seconds)) }
        while !entered { await pause(0.1) }
        await pause(5)
        go(to: .email)
        await pause(2)
        for letter in "lea@trysona.fr" { email.append(letter); await pause(0.12) }
        await pause(1.5)
        go(to: .code)
        await pause(2)
        for digit in "48213" { code.append(digit); await pause(0.3) }
        await pause(2)
        code = ""
        go(to: .welcome)
    }
    #endif

    // MARK: - Morceaux communs

    private func go(to next: Step) {
        auth.errorMessage = nil
        waiting = false
        focus = nil
        echo.beat()
        withAnimation(.spring(response: 0.6, dampingFraction: 0.84)) { step = next }
    }

    /// Fin d'une tentative : erreur, l'écran se secoue ; réussite, une dernière grande onde.
    private func finish() {
        if auth.errorMessage != nil { shakes += 1 } else { echo.beat(1.4) }
    }

    private func head(_ title: String, _ subtitle: String, back: @escaping () -> Void) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Button(action: back) {
                Image(systemName: "chevron.left")
                    .font(.system(size: 17, weight: .bold))
                    .foregroundStyle(.white)
                    .frame(width: 44, height: 44)
                    .background(Circle().fill(Color.white.opacity(0.1)))
            }
            .buttonStyle(.pressable(scale: 0.9))
            .accessibilityLabel("Retour")
            .padding(.top, 12)
            .padding(.bottom, 26)
            // Un autre titre se réécrit lettre par lettre.
            LoginTitle(text: title, size: 54).id(title)
            Text(subtitle)
                .font(Typo.body)
                .foregroundStyle(Tone.secondary)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.bottom, 12)
        }
    }

    @ViewBuilder
    private var errorLine: some View {
        if let message = auth.errorMessage {
            Label(message, systemImage: "exclamationmark.circle.fill")
                .font(Typo.rowSubtitle)
                .foregroundStyle(Tone.danger)
                .fixedSize(horizontal: false, vertical: true)
                .transition(.opacity.combined(with: .offset(y: -8)))
        }
    }

    private func quiet(_ title: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .font(Bricolage.font(15, .semibold))
                .foregroundStyle(Tone.secondary)
                .frame(maxWidth: .infinity, minHeight: 44)
        }
        .buttonStyle(.pressable)
    }
}

/// Réglages avancés : un autre serveur, ou le jeton d'administrateur.
private struct AdvancedLoginSheet: View {
    @EnvironmentObject private var auth: AuthManager
    @ObservedObject private var config = APIConfig.shared
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Réglages avancés").font(Typo.title).foregroundStyle(Tone.primary)
            Text("Pour utiliser ton propre serveur Sona. Au quotidien, tu n'as rien à changer ici.")
                .font(Typo.rowSubtitle).foregroundStyle(Tone.secondary).padding(.bottom, 6)
            LoginField(placeholder: "Adresse du serveur (https://…)", text: $config.baseURLString, keyboard: .URL)
            LoginField(placeholder: "Jeton administrateur (API_TOKEN)", text: $config.token, secure: true)
            LoginButton(title: config.token.isEmpty ? "Utiliser ce serveur" : "Utiliser ce jeton", symbol: "checkmark", solid: true) {
                dismiss()
                Task { await auth.refresh() }
            }
            .padding(.top, 6)
        }
        .padding(24)
        .frame(maxHeight: .infinity, alignment: .top)
        .presentationDetents([.height(380), .large])
        .presentationDragIndicator(.visible)
    }
}

/// Compte banni ou suspendu : la raison, la date de fin éventuelle, et de quoi se déconnecter. (La contestation se fait
/// depuis le site : trysona.fr.)
struct SanctionView: View {
    let sanction: APIError.Sanction
    @EnvironmentObject private var auth: AuthManager

    private var suspended: Bool { sanction.status == "suspended" }

    var body: some View {
        ZStack {
            Tone.background.ignoresSafeArea()
            VStack(spacing: 18) {
                Spacer()
                Image(systemName: suspended ? "pause.circle.fill" : "hand.raised.fill")
                    .font(.system(size: 52, weight: .semibold))
                    .foregroundStyle(Tone.secondary)
                Text(suspended ? "Compte suspendu" : "Compte banni")
                    .font(Typo.largeTitle)
                    .foregroundStyle(Tone.primary)
                if let reason = sanction.reason, !reason.isEmpty {
                    Text(reason).font(Typo.body).foregroundStyle(Tone.secondary).multilineTextAlignment(.center).padding(.horizontal, 32)
                }
                if suspended, let until = sanction.until, let date = ISO8601DateFormatter().date(from: until) {
                    Text("Jusqu'au \(date.formatted(date: .long, time: .shortened))").font(Typo.body).foregroundStyle(Tone.secondary)
                }
                Text("Tu peux contester cette décision depuis le site, en te connectant sur trysona.fr.")
                    .font(Typo.rowSubtitle).foregroundStyle(Tone.tertiary).multilineTextAlignment(.center).padding(.horizontal, 32)
                Spacer()
                PillButton(title: "Se déconnecter", systemImage: "rectangle.portrait.and.arrow.right", kind: .secondary) {
                    Task { await auth.signOut() }
                }
                .padding(.horizontal, 28)
                .padding(.bottom, 40)
            }
        }
    }
}

/// Connecté, mais l'accès n'est pas (ou plus) accordé : on attend un admin.
struct AccessPendingView: View {
    let account: AppAccount
    let rejected: Bool
    @EnvironmentObject private var auth: AuthManager
    @State private var pulse = false

    var body: some View {
        ZStack {
            Tone.background.ignoresSafeArea()
            VStack(spacing: 18) {
                Spacer()
                ZStack {
                    Circle()
                        .fill(Color.white.opacity(0.06))
                        .frame(width: 150, height: 150)
                        .scaleEffect(pulse ? 1.12 : 0.92)
                        .opacity(rejected ? 0 : 1)
                    Artwork(url: account.avatarURL, cornerRadius: 50, symbol: "person.fill")
                        .frame(width: 100, height: 100)
                }
                .animation(.easeInOut(duration: 1.6).repeatForever(autoreverses: true), value: pulse)
                Text(rejected ? "Accès refusé" : "Demande envoyée")
                    .font(Typo.largeTitle)
                    .foregroundStyle(Tone.primary)
                Text(rejected
                     ? "Un administrateur n'a pas accordé l'accès à \(account.name)."
                     : "Salut \(account.name) ! Un administrateur doit accepter ton compte avant que tu puisses entrer. Cet écran se met à jour tout seul.")
                    .font(Typo.body)
                    .foregroundStyle(Tone.secondary)
                    .multilineTextAlignment(.center)
                    .padding(.horizontal, 32)
                Spacer()
                PillButton(title: "Se déconnecter", systemImage: "rectangle.portrait.and.arrow.right", kind: .secondary) {
                    Task { await auth.signOut() }
                }
                .padding(.horizontal, 28)
                .padding(.bottom, 40)
            }
        }
        .onAppear { pulse = true }
        .task(id: rejected) {
            guard !rejected else { return }
            // Vérifie régulièrement si l'accès a été accordé.
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(8))
                await auth.refresh()
            }
        }
    }
}


/// Session enregistrée, mais le serveur ne répond pas : réessai
/// automatique toutes les 5 s, sans repasser par la connexion.
struct ServerUnreachableView: View {
    let message: String
    @EnvironmentObject private var auth: AuthManager
    @ObservedObject private var downloads = DownloadManager.shared
    @State private var retrying = false

    var body: some View {
        ZStack {
            Tone.background.ignoresSafeArea()
            VStack(spacing: 18) {
                Spacer()
                Image(systemName: "wifi.exclamationmark")
                    .font(.system(size: 46, weight: .semibold))
                    .foregroundStyle(Tone.secondary)
                    .symbolEffect(.pulse, options: .repeating)
                Text("Serveur injoignable")
                    .font(Typo.largeTitle)
                    .foregroundStyle(Tone.primary)
                Text(message)
                    .font(Typo.body)
                    .foregroundStyle(Tone.secondary)
                    .multilineTextAlignment(.center)
                    .padding(.horizontal, 32)
                Spacer()
                PillButton(title: "Réessayer", systemImage: "arrow.clockwise", isLoading: retrying) {
                    Task {
                        retrying = true
                        await auth.refresh()
                        retrying = false
                    }
                }
                .padding(.horizontal, 28)
                if !downloads.items.isEmpty {
                    PillButton(
                        title: "Écouter hors ligne (\(downloads.items.count))",
                        systemImage: "arrow.down.circle",
                        kind: .secondary
                    ) {
                        auth.offline = true
                    }
                    .padding(.horizontal, 28)
                }
                Button("Se déconnecter") { Task { await auth.signOut() } }
                    .font(Typo.rowSubtitle)
                    .foregroundStyle(Tone.tertiary)
                    .padding(.bottom, 40)
            }
        }
        .task {
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(5))
                await auth.refresh()
            }
        }
    }
}
