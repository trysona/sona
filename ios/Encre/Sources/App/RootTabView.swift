import Combine
import SwiftUI
import UIKit

/// Quelle partie de la page « Widgets » montrer (captures).
private struct CapturePart: Identifiable { let id: Int }

enum AppTab: Hashable {
    case home, new, radio, library, search
}

/// Coquille de l'app : vraie `TabView` système (Liquid Glass natif,
/// onglet Recherche intégré à la barre), mini-lecteur en accessoire de la
/// barre d'onglets (comme Musique : le système lui réserve sa place, rien
/// ne passe dessous, et il se range dans la barre quand on fait défiler),
/// et lecteur plein écran qui *grandit* depuis le mini-lecteur (transition
/// zoom système, fermeture interactive en glissant vers le bas).
struct RootTabView: View {
    /// Pas observé : la racine porte les cinq onglets, elle ne se redessine pas à chaque pause ou changement de file.
    private let player = PlayerManager.shared
    /// Un titre est chargé (le mini-lecteur s'affiche).
    @State private var hasTrack = PlayerManager.shared.current != nil
    @ObservedObject private var remote = RemoteFlag.shared
    @ObservedObject private var gta = GtaTheme.shared
    @ObservedObject private var archive = ArchiveTheme.shared
    @State private var selectedTab: AppTab

    init(startTab: AppTab = .home) {
        _selectedTab = State(initialValue: startTab)
    }
    @State private var homePath = NavigationPath()
    @State private var libraryPath = NavigationPath()
    @State private var newPath = NavigationPath()
    @State private var radioPath = NavigationPath()
    @State private var searchPath = NavigationPath()
    @State private var showingAccount = false
    @State private var showingSettings = false
    @State private var showingDevices = false
    @State private var showingPlayer = false
    @State private var playlistPick: PlaylistPickRequest?
    // Ouvertures depuis les widgets (liens `encre://`).
    @State private var showingParty = false
    @State private var recap: RecapLaunch?
    @State private var showingRecognize = false
    /// Réglages › Widgets, ouverte par les captures.
    @State private var widgetsPart: CapturePart?
    @ObservedObject private var carMode = CarMode.shared
    @Namespace private var zoomNamespace
    @Namespace private var playerNamespace

    var body: some View {
        TabView(selection: $selectedTab) {
            Tab("Accueil", systemImage: "house.fill", value: AppTab.home) {
                tab(.home, path: $homePath) { HomeView(path: $homePath) }
            }
            Tab("Nouveautés", systemImage: "square.grid.2x2.fill", value: AppTab.new) {
                tab(.new, path: $newPath) { NewView(path: $newPath) }
            }
            Tab("Radio", systemImage: "dot.radiowaves.left.and.right", value: AppTab.radio) {
                tab(.radio, path: $radioPath) { RadioView(path: $radioPath) }
            }
            Tab("Bibliothèque", systemImage: "music.note.square.stack.fill", value: AppTab.library) {
                tab(.library, path: $libraryPath) { LibraryView(path: $libraryPath) }
            }
            Tab(value: AppTab.search, role: .search) {
                tab(.search, path: $searchPath) { SearchView(path: $searchPath) }
            } label: {
                Label("Recherche", systemImage: "magnifyingglass")
            }
        }
        .tabViewBottomAccessory(isEnabled: hasTrack || remote.isRemote) {
            Group {
                if remote.isRemote {
                    // Musique sur un autre appareil : mini-télécommande.
                    RemoteMiniPlayer { showingPlayer = true }
                } else {
                    MiniPlayerView(player: player) { showingPlayer = true }
                }
            }
            .matchedTransitionSource(id: "player", in: playerNamespace)
        }
        .tabBarMinimizeBehavior(.onScrollDown)
        .onReceive(player.$current.map { $0 != nil }.removeDuplicates()) { hasTrack = $0 }
        .tint(gta.on ? GtaColor.pink : archive.on ? ArchiveColor.gold : Tone.accent)
        .fontDesign(archive.on && !gta.on ? .monospaced : nil)
        .environmentObject(player)
        .environment(\.zoomNamespace, zoomNamespace)
        .environment(\.openAccount) { showingAccount = true }
        // Le lecteur recouvre tout : les visuels animés d'en dessous s'arrêtent.
        .onChange(of: showingPlayer) { _, shown in ArtClock.shared.paused = shown }
        .sheet(isPresented: $showingAccount) {
            AccountSheet { route in
                showingAccount = false
                openRoute(route)
            } run: { action in
                showingAccount = false
                Task {
                    // La feuille finit de se fermer avant d'ouvrir la suite.
                    try? await Task.sleep(for: .milliseconds(450))
                    switch action {
                    case .party: showingParty = true
                    case .recognize: showingRecognize = true
                    case .car: carMode.enter(play: false)
                    case .devices: showingDevices = true
                    }
                }
            }
            .environmentObject(AuthManager.shared)
            .environmentObject(player)
        }
        .fullScreenCover(isPresented: $showingPlayer) {
            FullPlayerView(player: player, onOpenRoute: openRoute(_:))
                .navigationTransition(.zoom(sourceID: "player", in: playerNamespace))
        }
        .environment(\.addToPlaylist, AddToPlaylistAction { playlistPick = PlaylistPickRequest(tracks: $0) })
        .sheet(item: $playlistPick) { request in
            AddToPlaylistSheet(tracks: request.tracks)
        }
        .sheet(isPresented: $showingSettings) {
            NavigationStack { SettingsView() }
                .environmentObject(AuthManager.shared)
                // Une feuille n'hérite pas de l'environnement du lecteur : sans
                // ça, ouvrir une page qui l'utilise (Exclus, depuis les Réglages) faisait planter l'app.
                .environmentObject(player)
        }
        // « Appareils » : un PC choisi, et hop, le lecteur le pilote.
        .sheet(isPresented: $showingDevices) {
            DevicesView {
                Task {
                    try? await Task.sleep(for: .milliseconds(450))
                    showingPlayer = true
                }
            }
            .presentationDetents([.medium, .large])
        }
        .fullScreenCover(item: $recap) { launch in
            RecapView(period: launch.period, offset: launch.offset)
        }
        .sheet(isPresented: $showingParty) {
            PartyView().environmentObject(player)
        }
        .modifier(PartyInviteBanner { showingParty = true })
        .modifier(AnnouncementPresenter(
            busy: showingPlayer || showingAccount || showingSettings || showingDevices || showingParty || recap != nil,
            go: openAnnouncement
        ))
        .fullScreenCover(isPresented: $carMode.requested) {
            CarModeView()
        }
        .onChange(of: carMode.opening) { Task { await openCarMode() } }
        .sheet(item: $widgetsPart) { part in NavigationStack { WidgetsGuideView(part: part.id) } }
        .sheet(isPresented: $showingRecognize) {
            RecognizeView()
        }
        .modifier(DeviceLoginAlert())
        .onOpenURL { url in open(url) }
        // Raccourcis Siri qui ouvrent l'app (défi du jour, récap…).
        .onReceive(AppRouter.shared.$pendingURL.compactMap { $0 }.receive(on: DispatchQueue.main)) { url in
            AppRouter.shared.pendingURL = nil
            open(url)
        }
        .task {
            // Écoutes restées en attente (hors connexion au dernier usage).
            await Scrobbler.shared.flush()
        }
        .task { await NotificationManager.shared.start() }
        .overlay(alignment: .top) {
            ConnectToast().padding(.top, 8)
        }
        // Le lecteur plein écran recouvre cette couche : il porte la sienne.
        .overlay { if !showingPlayer { SendFlightOverlay() } }
        .overlay { if !showingPlayer { ActionToastOverlay() } }
        .task { await LikeStore.shared.refresh() }
        .task {
            ConnectManager.shared.start()
            RemoteNowPlaying.shared.start()
            CarMode.shared.start()
        }
        .task {
            // Écran TV / PS5 choisi avant la fermeture de l'appli : on le reprend.
            await CastManager.shared.restore()
        }
        .task {
            // Le dernier titre, en pause, prêt à reprendre où on l'avait laissé.
            player.restoreSession()
            HeadGestures.shared.startIfEnabled()
            #if DEBUG
            let demo = await CapturePreview.tracks()
            if let first = demo.first { player.play(first, context: demo, name: "Démo") }
            switch CapturePreview.screen {
            case "player", "clip": showingPlayer = true
            case "exclusives": homePath.append(Route.exclusives)
            case "album": homePath.append(Route.album(source: "deezer", id: "9"))
            case "car": carMode.requested = true
            case let screen? where screen.hasPrefix("widgets"):
                widgetsPart = CapturePart(id: screen.last?.wholeNumberValue ?? 1)
            case "account": showingAccount = true
            case "top": homePath.append(DiscoverCatalog.topFrance.route)
            case "mix": homePath.append(Route.mix(id: "daily"))
            case "annee": homePath.append(DiscoverCatalog.bestOfYear.selection.route)
            case "selection": homePath.append(DiscoverCatalog.actuRap.route)
            case "genre": homePath.append(Route.genre(id: "rapfr"))
            case "friends": homePath.append(Route.friends)
            case "stats": homePath.append(Route.stats)
            case "artist": homePath.append(Route.exclusiveArtist(key: "exclusive:77"))
            default: break
            }
            #endif
        }
    }

    /// Bouton d'une annonce : le Sonadump, ou la page que le propriétaire a choisie.
    private func openAnnouncement(_ news: Announcement) {
        Task {
            // La feuille de l'annonce finit de se fermer avant d'ouvrir la suite.
            try? await Task.sleep(for: .milliseconds(450))
            if news.style == "sonadump" {
                if let info = try? await APIClient.shared.sonadumpInfo(), info.available {
                    recap = RecapLaunch(period: "year", offset: info.offset)
                } else {
                    openRoute(.stats)
                }
                return
            }
            switch news.link {
            case "#/stats": openRoute(.stats)
            case "#/friends": openRoute(.friends)
            case "#/library": selectedTab = .library
            case "#/settings": showingSettings = true
            case "#/exclusives":
                selectedTab = .home
                homePath.append(Route.exclusives)
            default: break
            }
        }
    }

    /// Lien de partage : l'album s'ouvre ; un titre ou une playlist se lance.
    private func openShare(_ token: String) async {
        do {
            let content = try await APIClient.shared.openShare(token: token)
            if content.kind == "album" {
                selectedTab = .home
                homePath.append(Route.album(source: content.source, id: content.sourceId))
            } else if let first = content.tracks.first {
                player.play(first, context: content.tracks, name: content.title)
                showingPlayer = true
            }
        } catch {
            player.errorMessage = "Ce lien de partage n'existe plus (expiré ou révoqué)."
        }
    }

    /// Liens `encre://…` des widgets, de la Live Activity et des notifications.
    private func open(_ url: URL) {
        guard url.scheme == "encre" else { return }
        showingPlayer = false
        showingAccount = false
        showingSettings = false
        showingDevices = false
        let query = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems ?? []
        let code = query.first { $0.name == "code" }?.value
        switch url.host() {
        case "recap":
            // Dernière semaine ou dernier mois terminés.
            let period = query.first { $0.name == "period" }?.value == "week" ? "week" : "month"
            recap = RecapLaunch(period: period, offset: -1)
        case "album":
            if let source = query.first(where: { $0.name == "source" })?.value,
               let id = query.first(where: { $0.name == "id" })?.value {
                selectedTab = .home
                homePath.append(Route.album(source: source, id: id))
            }
        case "party":
            if let code {
                Task {
                    await PartyManager.shared.join(code: code)
                    showingParty = true
                }
            } else {
                showingParty = true
            }
        case "car":
            CarMode.shared.enter(play: query.first { $0.name == "play" }?.value == "1")
        case "search":
            selectedTab = .search
        case "library":
            selectedTab = .library
        case "pin":
            guard let id = query.first(where: { $0.name == "id" })?.value, let pin = PinStore.shared.pins.first(where: { $0.id == id }) else { break }
            selectedTab = .library
            libraryPath = NavigationPath([pin.route])
        case "shazam":
            showingRecognize = true
        case "devices":
            showingDevices = true
        case "share":
            // Lien de partage reçu (page publique › « Ouvrir dans l'app »).
            if let token = query.first(where: { $0.name == "token" })?.value {
                Task { await openShare(token) }
            }
        case "exclusives":
            selectedTab = .home
            homePath.append(Route.exclusives)
        case "player":
            if player.current != nil || remote.isRemote { showingPlayer = true }
        default:
            break
        }
    }

    /// Une seule page à la fois par-dessus les onglets : ouvert depuis le lecteur ou les réglages, le mode voiture ne
    /// s'affichait qu'une fois ceux-ci refermés à la main.
    private func openCarMode() async {
        showingPlayer = false
        showingAccount = false
        showingSettings = false
        showingDevices = false
        showingParty = false
        showingRecognize = false
        playlistPick = nil
        recap = nil
        let root = UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow?.rootViewController }.first
        for _ in 0..<20 where root?.presentedViewController != nil {
            // Ce qui vient d'une page (un clip ouvert depuis l'accueil) ne dépend pas des interrupteurs ci-dessus.
            if root?.presentedViewController?.isBeingDismissed == false { root?.dismiss(animated: true) }
            try? await Task.sleep(for: .milliseconds(60))
        }
        carMode.requested = true
    }

    /// Ferme le lecteur plein écran et pousse la fiche sur la pile de
    /// l'onglet actif.
    private func openRoute(_ route: Route) {
        showingPlayer = false
        switch selectedTab {
        case .home: homePath.append(route)
        case .library: libraryPath.append(route)
        case .new: newPath.append(route)
        case .radio: radioPath.append(route)
        case .search: searchPath.append(route)
        }
    }

    @ViewBuilder
    private func tab<Content: View>(_ tab: AppTab, path: Binding<NavigationPath>, @ViewBuilder content: () -> Content) -> some View {
        NavigationStack(path: path) {
            content()
                .toolbar {
                    // Les autres onglets posent eux-mêmes la photo du compte.
                    if tab == .search {
                        ToolbarItem(placement: .topBarTrailing) { AccountButton(size: 32) }.sharedBackgroundVisibility(.hidden)
                    }
                }
                .navigationDestination(for: Route.self) { route in
                    Group {
                        switch route {
                        case .album(let source, let id):
                            AlbumDetailView(source: source, id: id, path: path)
                        case .playlist(let source, let id):
                            AlbumDetailView(source: source, id: id, isPlaylist: true, path: path)
                        case .artist(let source, let id):
                            ArtistPage(source: source, id: id, path: path)
                        case .userPlaylist(let id):
                            UserPlaylistView(playlistId: id, path: path)
                        case .downloads:
                            DownloadsView(path: path)
                        case .mix(let id):
                            MixDetailView(mixId: id, path: path)
                        case .friend(let accountId):
                            FriendProfileView(accountId: accountId, path: path)
                        case .smart(let id, let title):
                            SmartPlaylistView(id: id, title: title)
                        case .exclusives:
                            ExclusivesView(path: path)
                        case .exclusiveArtist(let key):
                            ExclusiveArtistPage(key: key, path: path)
                        case .exclusiveRelease(let key, let album):
                            ArtistExclusiveReleaseView(key: key, album: album)
                        case .recentPlays:
                            RecentPlaysView()
                        case .release(let source, let id, let persona, let album):
                            ExclusiveReleaseView(source: source, id: id, persona: persona, album: album, path: path)
                        case .clips:
                            ClipsView()
                        case .genre(let id):
                            GenreView(genre: DiscoverCatalog.genre(id) ?? DiscoverCatalog.genres[0], path: path)
                        case .friends:
                            FriendsView(path: path)
                        case .stats:
                            StatsView(path: path)
                        case .libraryList(let kind):
                            LibraryListView(kind: LibraryKind(rawValue: kind) ?? .playlists, path: path)
                        }
                    }
                    .zoomDestination(route)
                }
        }
        .environment(\.zoomNamespace, zoomNamespace)
        // Le bleu est pour l'onglet actif : dans les pages, boutons et retours restent blancs, barre du haut comprise.
        .tint(gta.on ? GtaColor.pink : archive.on ? ArchiveColor.gold : .white)
    }
}

/// Un casque (Meta Quest), une TV… sur le même réseau demande l'accès : un appui suffit. À part, pour que les relevés
/// de Sona Connect ne redessinent pas toute l'app.
private struct DeviceLoginAlert: ViewModifier {
    @ObservedObject private var connect = ConnectManager.shared

    func body(content: Content) -> some View {
        content
            .alert(
                "\(connect.loginRequest?.name ?? "Un appareil") veut se connecter",
                isPresented: Binding(
                    get: { connect.loginRequest != nil },
                    set: { if !$0 { connect.dismissLoginRequest() } }
                ),
                presenting: connect.loginRequest
            ) { ask in
                Button("Autoriser") { Task { await connect.answerLoginRequest(ask, approve: true) } }
                Button("Refuser", role: .cancel) { Task { await connect.answerLoginRequest(ask, approve: false) } }
            } message: { ask in
                Text("Le code affiché sur son écran doit être \(ask.userCode). Si tu ne reconnais pas l'appareil, refuse.")
            }
    }
}
