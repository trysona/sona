import SwiftUI

@main
struct EncreApp: App {
    @UIApplicationDelegateAdaptor(AppDelegate.self) private var appDelegate
    @AppStorage(Look.accentKey) private var accent = LookAccent.neutre.rawValue
    @ObservedObject private var launchAuth = AuthManager.shared
    @State private var showsSplash = true
    @State private var splashLeaving = false
    @State private var introDone = false

    init() {
        // Pochettes et photos d'artistes rechargées sans cesse en défilant :
        // un cache HTTP généreux (mémoire + disque) rend les listes fluides
        // et les allers-retours instantanés.
        URLCache.shared = URLCache(memoryCapacity: 64 * 1024 * 1024, diskCapacity: 300 * 1024 * 1024)
        Self.styleNavigationBars()
        // Téléchargements intelligents de la nuit : à déclarer avant la fin
        // du lancement, sinon iOS refuse la tâche.
        SmartDownloads.registerBackgroundTask()
        // Notifications (récaps, défi du jour, parties des amis).
        NotificationManager.registerBackgroundTask()
        NotificationManager.shared.setUp()
        // Widget « Mon PC » et Centre de contrôle : leurs boutons passent
        // par l'app (voir `PCRemoteButtonIntent`), même lancée en arrière-plan.
        RemoteIntentBridge.handler = { command in
            _ = await ConnectManager.shared.intentCommand(command)
        }
        LikeIntentBridge.handler = { await PlayerManager.shared.likeFromControl() }
        // Après l'ouverture : préparer les widgets ne retarde pas le premier écran.
        Task { @MainActor in WidgetFeed.shared.bind(PlayerManager.shared) }
    }

    /// Les titres des barres de navigation (« Bibliothèque », « Stats »…) prennent la police de Sona : Bricolage
    /// ExtraBold et interlettrage serré pour les grands titres, comme `.v3-title` sur Windows. Sans la police
    /// (non trouvée), le système garde la sienne.
    private static func styleNavigationBars() {
        guard let large = UIFont(name: "BricolageGrotesque-ExtraBold", size: 38),
              let small = UIFont(name: "BricolageGrotesque-Bold", size: 17) else { return }
        let bar = UINavigationBar.appearance()
        bar.largeTitleTextAttributes = [.font: large, .kern: -1.6]
        bar.titleTextAttributes = [.font: small]
    }

    var body: some Scene {
        WindowGroup {
            ZStack {
                // L'app reste telle quelle (aucune transformation ni animation sur elle : elles
                // faisaient « zoomer » ses écrans) ; l'écran de démarrage s'ouvre par-dessus.
                AppGate()
                    .environment(\.launchCovered, showsSplash && !splashLeaving)
                if showsSplash {
                    LaunchSplashView(leaving: splashLeaving, onIntroDone: { introDone = true })
                        .zIndex(1)
                        .allowsHitTesting(!splashLeaving)
                }
            }
            .preferredColorScheme(.dark)
            .tint(LookAccent(rawValue: accent)?.color)
            .task {
                // Au moins le temps de l'animation (c'est elle qui prévient, sans sauter d'images), puis dès que le
                // compte est vérifié (6 s au plus).
                let started = Date()
                while !introDone, Date().timeIntervalSince(started) < 6 {
                    try? await Task.sleep(for: .milliseconds(50))
                }
                while launchAuth.state == .checking, Date().timeIntervalSince(started) < 6 {
                    try? await Task.sleep(for: .milliseconds(150))
                }
                // Sortie en deux temps : la plongée dans le logo, puis on retire la vue.
                splashLeaving = true
                try? await Task.sleep(for: .seconds(LaunchSplashView.exitSeconds + 0.05))
                showsSplash = false
            }
        }
    }
}

/// Vrai tant que l'animation d'ouverture cache l'app : l'écran de connexion attend pour jouer son entrée.
private struct LaunchCoveredKey: EnvironmentKey {
    static let defaultValue = false
}

extension EnvironmentValues {
    var launchCovered: Bool {
        get { self[LaunchCoveredKey.self] }
        set { self[LaunchCoveredKey.self] = newValue }
    }
}

/// Aiguillage selon le compte : connexion, attente de validation par un
/// admin, accès refusé, ou l'app elle-même.
struct AppGate: View {
    @StateObject private var auth = AuthManager.shared
    @Environment(\.scenePhase) private var scenePhase

    /// `-sonaTab home|library|friends|stats|search` au lancement : montre l'app sans compte. Absent des compilations
    /// de distribution.
    private static var previewTab: AppTab? {
        #if DEBUG
        let args = ProcessInfo.processInfo.arguments
        guard let at = args.firstIndex(of: "-sonaTab"), args.indices.contains(at + 1) else { return nil }
        switch args[at + 1] {
        case "home": return .home
        case "library": return .library
        case "friends": return .friends
        case "stats": return .stats
        case "search": return .search
        default: return nil
        }
        #else
        return nil
        #endif
    }

    /// `-sonaLogin welcome|email|code|password` : l'écran de connexion à l'étape voulue (captures de la CI).
    private static var previewLogin: LoginView? {
        #if DEBUG
        guard let value = CapturePreview.value("-sonaLogin") else { return nil }
        return value == "password" ? LoginView(step: .email, usesPassword: true) : LoginView(step: LoginView.Step(rawValue: value) ?? .welcome)
        #else
        return nil
        #endif
    }

    var body: some View {
        ZStack {
            if let login = Self.previewLogin {
                login
            } else if Self.previewTab != nil {
                // Aperçu pour les captures de la CI (compilation Debug seulement) : l'app sans compte, onglet au choix.
                RootTabView(startTab: Self.previewTab ?? .home)
            } else {
            switch auth.state {
            case .checking:
                Tone.background.ignoresSafeArea()
                ProgressView().tint(.white)
            case .signedOut:
                LoginView().transition(.opacity)
            case .unreachable(let message):
                if auth.offline {
                    // Hors ligne : l'app quand même, pour les téléchargements.
                    RootTabView(startTab: .library).transition(.opacity)
                } else {
                    ServerUnreachableView(message: message).transition(.opacity)
                }
            case .sanctioned(let sanction):
                SanctionView(sanction: sanction).transition(.opacity)
            case .pending(let account):
                AccessPendingView(account: account, rejected: false).transition(.opacity)
            case .rejected(let account):
                AccessPendingView(account: account, rejected: true).transition(.opacity)
            case .approved:
                RootTabView().transition(.opacity)
            }
            }
        }
        .animation(Motion.smooth, value: auth.state)
        .environmentObject(auth)
        .task {
            LyricsActivity.shared.bind(PlayerManager.shared)
            SleepActivity.shared.bind(PlayerManager.shared)
            ReleaseActivity.resume()
            await auth.refresh()
            // La qualité audio du compte (Réglages) : le serveur en dépend pour choisir le fichier.
            await PlaybackQuality.refresh()
            await DeviceLibrary.syncImported()
            await AccountPrefs.sync()
        }
        .onChange(of: scenePhase) { _, phase in
            // Au retour dans l'app : un accès accordé (ou révoqué) entre-temps
            // est pris en compte sans relancer l'app.
            if phase == .active {
                Task {
                    await auth.refresh()
                    await DeviceLibrary.syncImported()
                    await AccountPrefs.sync()
                }
                SmartDownloads.shared.runIfDue()
                ReleaseActivity.resume()
                Task {
                    await StationManager.shared.restore()
                    await PartyManager.shared.restore()
                }
            }
            if phase == .background {
                PlayerManager.shared.saveSession(force: true)
                SmartDownloads.shared.schedule()
                NotificationManager.shared.scheduleRefresh()
            }
        }
    }
}
