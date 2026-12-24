import AuthenticationServices
import SwiftUI

/// Premier écran : compte Sona (ou Last.fm sur un serveur sans comptes). L'adresse du serveur est
/// déjà renseignée dans l'app distribuée ; sinon, un champ la demande.
struct LoginView: View {
    @EnvironmentObject private var auth: AuthManager
    @ObservedObject private var config = APIConfig.shared
    @Environment(\.webAuthenticationSession) private var webAuthenticationSession
    @State private var showsServer = false
    @State private var showsToken = false
    /// Ouvrir Mail peut fermer l'app : l'adresse et l'étape du code sont retenues le temps que le code reste valable.
    @AppStorage("encre.login.codeEmail") private var pendingEmail = ""
    @AppStorage("encre.login.codeAt") private var pendingAt = 0.0
    @State private var email = ""
    @State private var password = ""
    @State private var code = ""
    @State private var codeSent = false
    @State private var usesPassword = false
    @State private var captcha = ""
    /// Le jeton anti-robot ne sert qu'une fois : changer de tour recrée le widget.
    @State private var captchaRound = 0
    @State private var captchaLate = false

    var body: some View {
        ZStack {
            // Fond v3 : le noir de Sona, avec à peine de lumière en haut (comme l'écran de connexion de Windows).
            Tone.background.ignoresSafeArea()
            RadialGradient(colors: [Color.white.opacity(0.07), .clear], center: .topLeading, startRadius: 0, endRadius: 420)
                .ignoresSafeArea()
                .allowsHitTesting(false)
            // Tout ne tient pas sur un petit iPhone : l'écran défile, et reste calé en bas sur les grands.
            GeometryReader { screen in
            ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                SonaLogo(size: 52, live: false)
                    .padding(.top, 24)
                    .reveal(0)
                Spacer()
                Text(auth.hasLegacyAccount ? "Bon retour" : "Bienvenue")
                    .font(Typo.rowSubtitle)
                    .foregroundStyle(Tone.secondary)
                    .reveal(1)
                Text(auth.hasLegacyAccount ? "Peau neuve." : "Sona.")
                    .v3Title(auth.hasLegacyAccount ? 64 : 88)
                    .padding(.top, -6)
                    .reveal(1)
                Text(auth.hasLegacyAccount
                    ? "Crée ton compte Sona ou connecte-toi : tes playlists, ton historique et Last.fm te suivent."
                    : "Ta musique, tes amis, tes stats.")
                    .font(.system(size: 19, weight: .medium))
                    .foregroundStyle(Tone.secondary)
                    .reveal(2)

                Spacer().frame(height: 24)

                if showsServer || config.baseURL == nil || config.baseURLString.isEmpty {
                    field("Adresse du serveur (https://…)", text: $config.baseURLString, secure: false)
                        .transition(.opacity.combined(with: .move(edge: .bottom)))
                }

                if auth.supabaseEnabled {
                    accountSection
                } else {
                Button {
                    Task { await auth.signInWithLastfm(using: webAuthenticationSession) }
                } label: {
                    HStack(spacing: 10) {
                        if auth.isWorking {
                            ProgressView().tint(.white)
                        } else {
                            Image(systemName: "dot.radiowaves.left.and.right")
                        }
                        Text("Se connecter avec Last.fm")
                    }
                    .font(Typo.headline)
                    .foregroundStyle(.white)
                    .frame(maxWidth: .infinity)
                    .frame(height: 54)
                    .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(Color(hex: 0xD51007)))
                }
                .buttonStyle(.pressable)
                .disabled(auth.isWorking || config.baseURL == nil)
                .reveal(3)
                }

                if let message = auth.errorMessage {
                    Text(message)
                        .font(Typo.rowSubtitle)
                        .foregroundStyle(Tone.danger)
                        .transition(.opacity)
                }

                if showsToken {
                    field("Jeton administrateur (API_TOKEN)", text: $config.token, secure: true)
                    PillButton(title: "Utiliser ce jeton", systemImage: "key.fill", kind: .secondary) {
                        Task { await auth.refresh() }
                    }
                    .disabled(config.token.isEmpty)
                }

                HStack {
                    Button(showsServer ? "Masquer le serveur" : "Changer de serveur") {
                        withAnimation(Motion.smooth) { showsServer.toggle() }
                    }
                    Spacer()
                    Button(showsToken ? "Annuler" : "J'ai un jeton") {
                        withAnimation(Motion.smooth) { showsToken.toggle() }
                    }
                }
                .font(Typo.rowSubtitle)
                .foregroundStyle(Tone.tertiary)
                .padding(.top, 6)
            }
            .padding(.horizontal, 28)
            .padding(.bottom, 40)
            .animation(Motion.smooth, value: auth.errorMessage)
            .frame(minHeight: screen.size.height)
            }
            .scrollBounceBehavior(.basedOnSize)
            .scrollDismissesKeyboard(.interactively)
            }
        }
    }

    /// Compte Sona : code par e-mail ou mot de passe, ou Google / Discord / GitHub. (Pas de « Se connecter avec Apple » : voir docs/AUTH_SETUP.md.)
    private var accountSection: some View {
        VStack(spacing: 10) {
            field("Adresse e-mail", text: $email, secure: false, keyboard: .emailAddress)
            if codeSent {
                field("Code reçu par e-mail", text: $code, secure: false, keyboard: .numberPad)
                    .textContentType(.oneTimeCode)
                PillButton(title: "Continuer", systemImage: "person.fill", isLoading: auth.isWorking) {
                    Task {
                        await auth.verifyCode(email: email, code: code)
                        if auth.errorMessage == nil { pendingEmail = "" }
                    }
                }
                .disabled(auth.isWorking || code.isEmpty)
            } else {
                if usesPassword {
                    field("Mot de passe", text: $password, secure: true)
                }
                Turnstile(token: $captcha)
                    .frame(height: 70)
                    .id(captchaRound)
                    .task(id: captchaRound) {
                        captchaLate = false
                        try? await Task.sleep(for: .seconds(12))
                        if !Task.isCancelled { captchaLate = true }
                    }
                if captchaLate && captcha.isEmpty && !auth.isWorking {
                    Button("La vérification anti-robot tarde : réessayer") { captchaRound += 1 }
                        .font(Typo.rowSubtitle)
                        .foregroundStyle(Tone.secondary)
                }
                PillButton(title: usesPassword ? "Se connecter" : "Recevoir un code", systemImage: "person.fill", isLoading: auth.isWorking) {
                    let used = captcha
                    captcha = ""
                    Task {
                        if usesPassword {
                            await auth.signIn(email: email, password: password, captcha: used)
                        } else {
                            codeSent = await auth.sendCode(email: email, captcha: used)
                            if codeSent {
                                pendingEmail = email
                                pendingAt = Date().timeIntervalSince1970
                            }
                        }
                        captchaRound += 1
                    }
                }
                .disabled(auth.isWorking || captcha.isEmpty || email.isEmpty || (usesPassword && password.isEmpty))
            }
            if codeSent {
                Text("Rien reçu ? Regarde tes indésirables, ou reviens en arrière pour redemander un code : seul le dernier marche.")
                    .font(Typo.rowSubtitle)
                    .foregroundStyle(Tone.tertiary)
                    .multilineTextAlignment(.center)
            }
            Button(codeSent ? "Changer d'adresse ou renvoyer" : usesPassword ? "Recevoir un code (ou créer un compte)" : "J'ai un mot de passe") {
                if codeSent {
                    codeSent = false
                    code = ""
                    pendingEmail = ""
                } else {
                    usesPassword.toggle()
                }
            }
            .font(Typo.rowSubtitle)
            .foregroundStyle(Tone.secondary)
            HStack(spacing: 10) {
                ForEach(SupabaseAuth.providers, id: \.id) { provider in
                    PillButton(title: provider.name, systemImage: provider.icon, kind: .secondary) {
                        Task { await auth.signIn(provider: provider.id, using: webAuthenticationSession) }
                    }
                    .disabled(auth.isWorking)
                }
            }
        }
        .padding(.bottom, 4)
        .onAppear {
            guard !codeSent, !pendingEmail.isEmpty, Date().timeIntervalSince1970 - pendingAt < 55 * 60 else { return }
            email = pendingEmail
            codeSent = true
        }
    }

    private func field(_ placeholder: String, text: Binding<String>, secure: Bool, keyboard: UIKeyboardType = .URL) -> some View {
        Group {
            if secure {
                SecureField(placeholder, text: text)
            } else {
                TextField(placeholder, text: text).keyboardType(keyboard)
            }
        }
        .autocorrectionDisabled()
        .textInputAutocapitalization(.never)
        .padding(.horizontal, 16)
        .frame(height: 50)
        .font(Typo.body)
        .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(Color.white.opacity(0.05)))
        .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(Color.white.opacity(0.14), lineWidth: 1))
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
