import SwiftUI
import UIKit

/// Lecteur plein écran, dans l'esprit de Musique : fond vivant aux
/// couleurs de la pochette, pochette qui se rétracte en pause, barre de
/// progression qui s'épaissit sous le doigt, paroles synchronisées floutées
/// autour de la ligne chantée. Passer aux paroles ou à la file fait glisser
/// la pochette en en-tête compact (même élément, animé d'une place à
/// l'autre).
struct FullPlayerView: View {
    @ObservedObject var player: PlayerManager
    /// Ferme le lecteur et ouvre une fiche dans l'onglet actif.
    var onOpenRoute: (Route) -> Void
    @Environment(\.dismiss) private var dismiss
    @ObservedObject private var artistsCache = TrackArtistsCache.shared
    @ObservedObject private var mix = MixEngine.shared

    private enum Panel: Equatable { case artwork, lyrics, queue, clip }
    @State private var panel: Panel = .artwork
    @State private var palette: [Color] = ArtworkPalette.fallback
    @State private var likeBounce = 0
    @State private var isStartingRadio = false
    @State private var playlistPick: PlaylistPickRequest?
    @State private var confirmingWrongVersion = false
    @State private var showingSound = false
    @State private var storyTrack: Track?
    @State private var shareTarget: ShareTarget?
    @State private var creditsTrack: Track?
    @State private var qualityTrack: Track?
    @State private var diagnosticTrack: Track?
    @State private var editingExclusive: ExclusiveEditorRequest?
    @State private var momentRequest: MomentRequest?
    @State private var moments: [TrackMoment] = []
    @State private var motionURL: URL?
    @ObservedObject private var gestures = HeadGestures.shared
    /// Paroles : commandes du bas masquées après quelques secondes sans
    /// toucher l'écran (comme Musique) ; un tap les ramène.
    @State private var controlsHidden = false
    @State private var activity = 0
    @State private var scrubbing = false
    /// Téléphone couché : la disposition horizontale couvre tout, celle du dessous n'a plus rien à dessiner.
    @State private var lyingDown = false
    @AppStorage(Look.immersiveKey) private var immersive = true
    /// Musique sur un autre appareil (PC…) : le lecteur devient sa télécommande.
    @ObservedObject private var remote = RemoteFlag.shared
    @ObservedObject private var cast = CastManager.shared
    @ObservedObject private var gta = GtaTheme.shared
    @ObservedObject private var archive = ArchiveTheme.shared
    @ObservedObject private var pnl = PnlTheme.shared
    @Namespace private var hero
    /// Paysage : un clip existe pour le titre en cours (on peut l'ouvrir en cinéma).
    @State private var clipLaunch: ClipLaunch?
    @State private var clipTrackId: String?
    @ObservedObject private var likes = LikeStore.shared
    /// Pochette glissée d'un titre à l'autre : elle suit le doigt.
    @State private var artworkDrag: CGFloat = 0
    @State private var swipes = 0
    /// Le clip du titre qui joue dans l'app, dans le lecteur (onglet « clip »).
    @StateObject private var localClip = LocalClipFollower()

    private var isLiked: Bool { player.current.map(likes.contains) ?? false }
    /// Le titre en cours a un clip : son bouton s'affiche à côté du cœur.
    private var hasClip: Bool { clipTrackId != nil && clipTrackId == player.current?.id && !player.onStation }

    private struct AutoHideKey: Equatable {
        var panel: Panel
        var activity: Int
        var playing: Bool
        var scrubbing: Bool
    }

    var body: some View {
        Group {
            if remote.isRemote {
                RemotePlayerView { dismiss() }
                    .transition(.opacity)
            } else {
                localPlayer
            }
        }
        // Déconnecté de l'autre appareil et rien de chargé ici : il n'y a plus rien à montrer.
        .onChange(of: remote.isRemote) { _, on in if !on, player.current == nil { dismiss() } }
        // Le lecteur est le seul écran qui tourne : en paysage, il change de disposition.
        .onAppear { OrientationLock.allowLandscape(true) }
        .onDisappear { OrientationLock.allowLandscape(false) }
    }

    /// Disposition horizontale : pochette à gauche, paroles et commandes à droite.
    @ViewBuilder
    private func landscape(_ track: Track) -> some View {
        let source = LandscapeSource(
            track: track,
            paused: !player.isPlaying,
            buffering: player.isLoading,
            position: { player.exactPositionSeconds },
            duration: { player.durationSeconds > 0 ? player.durationSeconds : Double(track.durationSeconds ?? 0) },
            toggle: { player.togglePlayPause() },
            next: { player.next() },
            previous: { player.previous() },
            seek: { player.seek(toSeconds: $0) },
            liked: isLiked,
            like: { Task { await toggleLike(track) } },
            close: { dismiss() },
            badge: nil
        )
        LandscapePlayerView(
            source: source, palette: palette,
            clipAction: clipTrackId == track.id ? { clipLaunch = ClipLaunch(tracks: [track], index: 0) } : nil
        ) {
            LyricsView(player: player, track: track)
        } subtitle: {
            EmptyView()
        }
    }

    private var localPlayer: some View {
        ZStack {
            if pnl.on {
                PnlBackdrop().transition(.opacity)
            } else if gta.on {
                // Thème GTA VI : le coucher de soleil de Vice City à la place du fond vivant.
                GtaBackdrop(veil: 0.22).transition(.opacity)
            } else if archive.on {
                // Thème archive : un aplat noir bleuté, sans fond vivant.
                ArchiveColor.canvas.ignoresSafeArea().transition(.opacity)
            } else {
                LivingBackground(colors: palette, animated: player.isPlaying && !lyingDown, reactive: true, tempo: player.current?.bpm)
                    .id(palette)
                    .transition(.opacity)
            }

            // Mode immersif : la pochette prend toute la largeur, sous la barre
            // d'état, et se fond dans le fond vivant (comme Musique).
            ZStack {
                if immersive, panel == .artwork, !lyingDown, let track = player.current {
                    ImmersiveArtwork(url: track.coverURL, playing: player.isPlaying, tempo: track.bpm, videoURL: motionURL)
                        .id(track.id)
                        .transition(.opacity)
                        .offset(x: artworkDrag * 0.7)
                        .opacity(1 - Double(min(0.5, abs(artworkDrag) / 500)))
                }
            }
            .animation(Motion.smooth, value: player.current?.id)
            .allowsHitTesting(false)

            if lyingDown {
                Color.clear
            } else if let track = player.current {
                VStack(spacing: 0) {
                    topBar
                    Group {
                        switch panel {
                        case .artwork:
                            artworkPanel(track)
                                .overlay(alignment: .bottomLeading) {
                                    if !moments.isEmpty {
                                        MomentsOverlay(clock: player.clock, moments: moments).padding(.bottom, 8)
                                    }
                                }
                        case .lyrics:
                            compactPanel(track) {
                                LyricsView(player: player, track: track)
                                    .simultaneousGesture(TapGesture().onEnded { revealControls() })
                            }
                        case .queue: compactPanel(track) { queueList }
                        case .clip:
                            compactPanel(track) {
                                LocalClipPanel(follower: localClip) { clipLaunch = ClipLaunch(tracks: [track], index: 0) }
                            }
                        }
                    }
                    .frame(maxHeight: .infinity)

                    if !(controlsHidden && panel == .lyrics) {
                        controls(track)
                            .transition(.move(edge: .bottom).combined(with: .opacity))
                    }
                }
                .padding(.horizontal, 26)
                .padding(.bottom, 8)
            } else {
                EmptyState(systemImage: "music.note", title: "Rien en lecture")
            }
        }
        .animation(.easeInOut(duration: 0.9), value: palette)
        .onGeometryChange(for: Bool.self) { $0.size.width > $0.size.height } action: { lyingDown = $0 }
        // Téléphone couché : la disposition horizontale recouvre l'écran vertical.
        .overlay {
            GeometryReader { geo in
                if geo.size.width > geo.size.height, let track = player.current {
                    landscape(track).frame(width: geo.size.width, height: geo.size.height)
                }
            }
        }
        .fullScreenCover(item: $clipLaunch) { launch in
            ClipPlayerView(tracks: launch.tracks, index: launch.index).environmentObject(player)
        }
        .task(id: player.current?.coverURL) {
            let colors = Look.tintEnabled
                ? await ArtworkPalette.meshColors(for: player.current?.coverURL)
                : ArtworkPalette.fallback
            palette = colors
        }
        .task { await likes.refresh() }
        .task(id: player.current?.id) { await findClip() }
        .task(id: player.current?.id) { await loadMoments() }
        // On entre en station avec la file ouverte : elle n'existe plus, retour à la pochette.
        .onChange(of: player.onStation) { _, live in
            if live && (panel == .queue || panel == .clip) { withAnimation(Motion.smooth) { panel = .artwork } }
        }
        // Le clip ne se charge et ne suit la musique que tant que son onglet est ouvert.
        .task(id: panel == .clip) {
            guard panel == .clip else { return }
            await localClip.run(music: player)
        }
        // Pochette animée Apple Music de l'album (si elle existe).
        .task(id: player.current?.albumSourceId) {
            motionURL = nil
            if let track = player.current { motionURL = await MotionStore.albumURL(for: track) }
        }
        // Le lecteur recouvre la couche de l'app : l'envol (et l'arrivée) se dessine ici quand il est ouvert.
        .overlay { SendFlightOverlay() }
        .overlay { ActionToastOverlay() }
        .overlay(alignment: .top) {
            if let gesture = gestures.lastGesture {
                Label(gesture, systemImage: "airpods")
                    .font(Typo.rowTitle)
                    .foregroundStyle(.black)
                    .padding(.horizontal, 16).padding(.vertical, 10)
                    .background(Capsule().fill(.white))
                    .padding(.top, 60)
                    .transition(.move(edge: .top).combined(with: .opacity))
            }
        }
        .sheet(isPresented: $showingSound) { SoundSettingsSheet(player: player) }
        .sheet(item: $storyTrack) { track in StoryShareSheet(track: track) }
        .sheet(item: $shareTarget) { target in SonaShareSheet(target: target) }
        .sheet(item: $creditsTrack) { track in CreditsView(track: track) }
        .sheet(item: $qualityTrack) { track in ExclusiveQualitySheet(track: track) }
        .sheet(item: $diagnosticTrack) { track in DiagnoseSheet(track: track) }
        .sheet(item: $editingExclusive) { request in ExclusiveEditorView(existing: request.existing) {} }
        .sheet(item: $momentRequest) { request in
            AddMomentSheet(track: request.track, position: request.position) {
                Task { await loadMoments() }
            }
        }
        .task(id: AutoHideKey(panel: panel, activity: activity, playing: player.isPlaying, scrubbing: scrubbing)) {
            guard panel == .lyrics, player.isPlaying, !scrubbing else {
                if controlsHidden { withAnimation(Motion.smooth) { controlsHidden = false } }
                return
            }
            try? await Task.sleep(for: .seconds(4))
            guard !Task.isCancelled else { return }
            withAnimation(.easeInOut(duration: 0.5)) { controlsHidden = true }
        }
        // Feuille à part : celle de `RootTabView` ne peut pas s'ouvrir par-dessus
        // ce plein écran.
        .sheet(item: $playlistPick) { request in
            AddToPlaylistSheet(tracks: request.tracks)
        }
        .confirmationDialog(
            "Ce n'est pas la bonne version ?", isPresented: $confirmingWrongVersion, titleVisibility: .visible
        ) {
            Button("Chercher une autre version") {
                if let track = player.current { Task { await reportWrongVersion(track) } }
            }
        } message: {
            Text("Clip avec bruitages, live, remix… Cette source sera écartée pour de bon et le titre relancé avec une autre.")
        }
        .onChange(of: player.current == nil) { _, isEmpty in
            if isEmpty { dismiss() }
        }
        // Retour de la télécommande sans titre sur l'iPhone : rien à montrer.
        .onAppear { if player.current == nil { dismiss() } }
    }

    private func revealControls() {
        withAnimation(Motion.smooth) { controlsHidden = false }
        activity += 1
    }

    // MARK: - Haut

    private var topBar: some View {
        HStack {
            Button { dismiss() } label: {
                Image(systemName: "chevron.down")
                    .font(.system(size: 17, weight: .semibold))
                    .foregroundStyle(Tone.primary)
                    .frame(width: 40, height: 40)
            }
            .buttonStyle(.pressable(scale: 0.85))
            .accessibilityLabel("Réduire le lecteur")
            Spacer()
            VStack(spacing: 6) {
                Capsule().fill(Color.white.opacity(0.35)).frame(width: 38, height: 5)
                sleepBadge
                if let plan = mix.playing {
                    Label(plan.label, systemImage: "arrow.triangle.merge")
                        .font(Typo.caption)
                        .foregroundStyle(Tone.primary)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 4)
                        .background(Capsule().fill(Color.white.opacity(0.15)))
                        .transition(.scale.combined(with: .opacity))
                        .accessibilityLabel("AutoMix, \(plan.label)")
                } else if player.isMixing {
                    // Enchaînement AutoMix en cours : sa façon (harmonique, filtre, écho) et le
                    // tempo calé s'il a fallu l'ajuster.
                    Label(
                        player.mixTempoRatio == 1
                            ? player.mixStyle.label
                            : String(format: "\(player.mixStyle.label) · tempo %+.0f %%", (player.mixTempoRatio - 1) * 100),
                        systemImage: "arrow.triangle.merge"
                    )
                    .font(Typo.caption)
                    .foregroundStyle(Tone.primary)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 4)
                    .background(Capsule().fill(Color.white.opacity(0.15)))
                    .transition(.scale.combined(with: .opacity))
                }
            }
            .animation(Motion.smooth, value: player.isMixing)
            .animation(Motion.smooth, value: mix.playing)
            Spacer()
            actionsMenu
        }
        .padding(.top, 8)
    }

    /// Minuteur de sommeil en cours : compte à rebours (ou « fin du titre »).
    @ViewBuilder
    private var sleepBadge: some View {
        if let timer = player.sleepTimer {
            HStack(spacing: 4) {
                Image(systemName: "moon.zzz.fill")
                if timer == .endOfTrack {
                    Text("Fin du titre")
                } else if timer == .endOfAlbum {
                    Text("Fin de l'album")
                } else if let deadline = player.sleepDeadline {
                    // Borne haute jamais avant la basse : une plage inversée plante.
                    let now = Date()
                    Text(timerInterval: now...max(deadline, now), countsDown: true)
                        .monospacedDigit()
                }
            }
            .font(Typo.caption)
            .foregroundStyle(Tone.secondary)
            .transition(.opacity)
        }
    }

    /// Menu « ⋯ » isolé dans sa propre vue, comparée par valeur : un menu
    /// ouvert, reconstruit quand le lecteur se redessine, scintillait.
    private var actionsMenu: some View {
        PlayerActionsMenu(
            track: player.current,
            isLiked: isLiked,
            isDownloaded: player.current.map { DownloadManager.shared.isDownloaded($0) } ?? false,
            isStartingRadio: isStartingRadio,
            sleepTimer: player.sleepTimer,
            actions: PlayerActionsMenu.Actions(
                addToPlaylist: { track in playlistPick = PlaylistPickRequest(tracks: [track]) },
                setSleepTimer: { player.setSleepTimer($0) },
                openRoute: onOpenRoute,
                startRadio: { source, id in startArtistRadio(source: source, artistId: id) },
                toggleLike: { track in Task { await toggleLike(track) } },
                reportWrongVersion: { _ in confirmingWrongVersion = true },
                openSound: { showingSound = true },
                shareStory: { track in storyTrack = track },
                shareLink: { track in shareTarget = .track(track) },
                showCredits: { track in creditsTrack = track },
                showQuality: { track in qualityTrack = track },
                showDiagnostic: { track in diagnosticTrack = track },
                editExclusive: { track in editingExclusive = ExclusiveEditorRequest(existing: track) },
                addMoment: { track in momentRequest = MomentRequest(track: track, position: player.positionSeconds) }
            )
        )
        .equatable()
        .frame(width: 40, height: 40)
    }

    // MARK: - Panneaux

    /// Glisser la pochette : titre suivant (vers la gauche) ou précédent, elle suit le doigt.
    private var trackSwipe: HorizontalPan {
        HorizontalPan { x in
            guard !player.onStation else { return }
            let blocked = x < 0 && player.upNext.isEmpty && player.repeatMode != .all
            artworkDrag = blocked ? x * 0.2 : x
        } onEnd: { x, predicted in
            defer { withAnimation(Motion.snappy) { artworkDrag = 0 } }
            guard !player.onStation, abs(x) > 20 else { return }
            if predicted < -130, !player.upNext.isEmpty || player.repeatMode == .all {
                swipes += 1
                player.next()
            } else if predicted > 130 {
                swipes += 1
                player.previousTrack()
            }
        }
    }

    private func artworkPanel(_ track: Track) -> some View {
        VStack(spacing: 0) {
            if immersive {
                // La pochette est derrière (voir `ImmersiveArtwork`) : on ne
                // garde que le titre, calé en bas.
                Color.clear
                    .contentShape(Rectangle())
                    .gesture(trackSwipe)
                    .sensoryFeedback(.impact(weight: .light), trigger: swipes)
                titleRow(track, compact: false)
                    .padding(.bottom, 18)
            } else {
                classicArtwork(track)
            }
        }
    }

    private func classicArtwork(_ track: Track) -> some View {
        VStack(spacing: 0) {
            Spacer(minLength: 16)
            GeometryReader { proxy in
                let side = min(proxy.size.width, proxy.size.height)
                Artwork(url: track.coverURL, cornerRadius: 14)
                    .matchedGeometryEffect(id: "artwork", in: hero)
                    .frame(width: side, height: side)
                    .scaleEffect(player.isPlaying || player.isLoading ? 1 : 0.8)
                    .shadow(color: .black.opacity(player.isPlaying ? 0.45 : 0.25), radius: player.isPlaying ? 30 : 14, y: player.isPlaying ? 18 : 8)
                    .animation(Motion.bouncy, value: player.isPlaying)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .id(track.id)
                    .transition(.asymmetric(
                        insertion: .scale(scale: 0.9).combined(with: .opacity),
                        removal: .opacity
                    ))
            }
            .aspectRatio(1, contentMode: .fit)
            .animation(Motion.smooth, value: track.id)
            .offset(x: artworkDrag * 0.7)
            .opacity(1 - Double(min(0.5, abs(artworkDrag) / 500)))
            .contentShape(Rectangle())
            .gesture(trackSwipe)
            .sensoryFeedback(.impact(weight: .light), trigger: swipes)
            Spacer(minLength: 24)
            titleRow(track, compact: false)
                .padding(.bottom, 18)
        }
    }

    private func compactPanel<Content: View>(_ track: Track, @ViewBuilder content: () -> Content) -> some View {
        VStack(spacing: 14) {
            HStack(spacing: 14) {
                Artwork(url: track.coverURL, cornerRadius: 8)
                    .matchedGeometryEffect(id: "artwork", in: hero)
                    .frame(width: 62, height: 62)
                    .shadow(color: .black.opacity(0.3), radius: 10, y: 5)
                    // Toucher la petite pochette : retour au lecteur (sans
                    // paroles ni file), comme dans Musique.
                    .contentShape(Rectangle())
                    .onTapGesture {
                        withAnimation(Motion.smooth) { panel = .artwork }
                    }
                    .sensoryFeedback(.impact(weight: .light), trigger: panel)
                titleRow(track, compact: true)
            }
            .padding(.top, 14)
            // Le curseur « Voix » (bouton Chante) déborde sur les paroles :
            // l'en-tête passe au-dessus d'elles.
            .zIndex(1)
            content()
                .frame(maxHeight: .infinity)
                .transition(.opacity.combined(with: .move(edge: .bottom)))
        }
    }

    private func artistLink(_ artist: TrackArtist, in track: Track) -> some View {
        Button {
            if let id = artist.sourceId { onOpenRoute(.artist(source: track.artistRouteSource, id: id)) }
        } label: { Text(artist.name) }
            .buttonStyle(.pressable)
            .disabled(artist.sourceId == nil)
    }

    private func titleRow(_ track: Track, compact: Bool) -> some View {
        HStack(alignment: .center, spacing: 12) {
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 8) {
                    // Un titre trop long défile, au lieu d'être coupé.
                    Marquee(id: track.id) {
                        Text(track.shownTitle)
                            .font(.system(size: compact ? 17 : 22, weight: .bold))
                            .foregroundStyle(Tone.primary)
                            .themeTitle(size: compact ? 18 : 24)
                    }
                    ExclusiveTag(track: track, compact: compact)
                }
                // « Favé (feat. RnBoi) » : chaque nom ouvre sa fiche artiste.
                let feats = artistsCache.featured(for: track)
                HStack(spacing: 0) {
                    Button {
                        if let artistId = track.artistSourceId {
                            onOpenRoute(.artist(source: track.artistRouteSource, id: artistId))
                        }
                    } label: { Text(track.artist) }
                        .buttonStyle(.pressable)
                        .disabled(track.artistSourceId == nil)
                    // Titre en commun : « Gazo & Tiakola » ; les invités restent en « feat. ».
                    let mains = feats.filter { $0.role == "main" }
                    let guests = feats.filter { $0.role != "main" }
                    ForEach(Array(mains.enumerated()), id: \.offset) { index, artist in
                        Text(index < mains.count - 1 ? ", " : " & ")
                        artistLink(artist, in: track)
                    }
                    if !guests.isEmpty {
                        Text(" (feat. ")
                        ForEach(Array(guests.enumerated()), id: \.offset) { index, artist in
                            artistLink(artist, in: track)
                            if index < guests.count - 1 { Text(", ") }
                        }
                        Text(")")
                    }
                }
                .font(.system(size: compact ? 15 : 19, weight: .regular))
                .foregroundStyle(Tone.secondary)
                .lineLimit(1)
                .task(id: track.id) { await artistsCache.load(track) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .id(track.id)
            .transition(.opacity)

            if compact && panel == .lyrics {
                LyricsHeaderButtons(player: player)
            }

            // Seulement quand le titre a un clip. Devant les paroles, la place est prise par leurs boutons.
            if hasClip && !(compact && panel == .lyrics) {
                Button {
                    withAnimation(Motion.smooth) { panel = panel == .clip ? .artwork : .clip }
                } label: {
                    Image(systemName: panel == .clip ? "play.rectangle.fill" : "play.rectangle")
                        .font(.system(size: compact ? 18 : 21, weight: .semibold))
                        .foregroundStyle(Tone.primary)
                        .contentTransition(.symbolEffect(.replace))
                        .frame(width: 40, height: 40)
                }
                .buttonStyle(.pressable(scale: 0.8))
                .transition(.scale(scale: 0.4).combined(with: .opacity))
                .accessibilityLabel(panel == .clip ? "Fermer le clip" : "Voir le clip")
            }

            Button {
                Task { await toggleLike(track) }
            } label: {
                Image(systemName: isLiked ? "heart.fill" : "heart")
                    .font(.system(size: compact ? 18 : 22, weight: .semibold))
                    .foregroundStyle(Tone.primary)
                    .symbolEffect(.bounce, value: likeBounce)
                    .contentTransition(.symbolEffect(.replace))
                    .frame(width: 40, height: 40)
            }
            .buttonStyle(.pressable(scale: 0.8))
            .sensoryFeedback(.success, trigger: likeBounce)
            .accessibilityLabel(isLiked ? "Retirer des favoris" : "Ajouter aux favoris")
        }
        .animation(Motion.bouncy, value: hasClip)
    }

    /// File d'attente façon Musique : les quatre bascules (aléatoire,
    /// répétition, lecture automatique, fondu enchaîné), « Poursuivre la
    /// lecture » réordonnable, puis les titres similaires qui suivront.
    /// Au-dessus, hors de vue à l'ouverture, l'historique : on remonte la
    /// liste pour retrouver les titres écoutés avant.
    private var queueList: some View {
        VStack(alignment: .leading, spacing: 14) {
            QueueToggles(player: player)
                .padding(.top, 6)

            // En-têtes en lignes ordinaires plutôt qu'en `Section` : les
            // en-têtes d'une liste simple restent collés en haut, sur un fond
            // grisé qui jure avec le lecteur.
            ScrollViewReader { proxy in
            List {
                let history = player.history.filter { $0.id != player.current?.id }
                if !history.isEmpty {
                    HStack(alignment: .firstTextBaseline) {
                        Text("Historique")
                            .font(Typo.headline)
                            .foregroundStyle(Tone.primary)
                        Spacer()
                        Button("Effacer") {
                            withAnimation(Motion.smooth) { player.clearHistory() }
                        }
                        .font(Typo.rowSubtitle)
                        .foregroundStyle(Tone.secondary)
                        .buttonStyle(.plain)
                    }
                    .padding(.bottom, 4)
                    .queueRowStyle()

                    ForEach(history) { track in
                        QueueRow(track: track, showsHandle: false) { player.playFromHistory(track) }
                            .opacity(0.6)
                            .queueRowStyle()
                    }
                }

                VStack(alignment: .leading, spacing: 2) {
                    Text("Poursuivre la lecture")
                        .font(Typo.headline)
                        .foregroundStyle(Tone.primary)
                    if let name = player.contextName {
                        Text("De \(name)")
                            .font(Typo.rowSubtitle)
                            .foregroundStyle(Tone.secondary)
                    }
                }
                .padding(.bottom, 4)
                .padding(.top, player.history.contains { $0.id != player.current?.id } ? 18 : 0)
                .queueRowStyle()
                .id(Self.queueStart)

                if player.queuedNext.isEmpty {
                    Text("Rien après ce morceau.")
                        .font(Typo.rowSubtitle)
                        .foregroundStyle(Tone.secondary)
                        .padding(.vertical, 10)
                        .queueRowStyle()
                }
                ForEach(player.queuedNext) { track in
                    QueueRow(track: track) { player.playFromUpNext(track) }
                        .queueRowStyle()
                        .swipeActions(edge: .trailing, allowsFullSwipe: true) {
                            Button(role: .destructive) {
                                withAnimation(Motion.smooth) { player.removeFromQueue(track) }
                            } label: {
                                Label("Retirer", systemImage: "minus.circle")
                            }
                        }
                }
                .onMove { source, destination in
                    player.moveQueued(from: source, to: destination)
                }

                if player.autoplayEnabled && !player.isStation {
                    VStack(alignment: .leading, spacing: 2) {
                        Label("Lecture automatique", systemImage: "infinity")
                            .font(Typo.headline)
                            .foregroundStyle(Tone.primary)
                        Text("Des morceaux similaires seront lus automatiquement.")
                            .font(Typo.rowSubtitle)
                            .foregroundStyle(Tone.secondary)
                    }
                    .padding(.top, 16)
                    .padding(.bottom, 4)
                    .queueRowStyle()

                    ForEach(player.autoplayNext) { track in
                        QueueRow(track: track, showsHandle: false) { player.playFromUpNext(track) }
                            .queueRowStyle()
                    }
                }
            }
            .listStyle(.plain)
            .scrollContentBackground(.hidden)
            .scrollIndicators(.hidden)
            .environment(\.defaultMinListRowHeight, 10)
            .mask { EdgeFade() }
            // À l'ouverture, la file démarre sur « Poursuivre la lecture » :
            // l'historique attend au-dessus, comme dans Musique.
            .task {
                try? await Task.sleep(for: .milliseconds(30))
                proxy.scrollTo(Self.queueStart, anchor: .top)
            }
            .onChange(of: player.current?.id) { _, _ in
                withAnimation(Motion.smooth) { proxy.scrollTo(Self.queueStart, anchor: .top) }
            }
            }
        }
    }

    private static let queueStart = "queue-start"

    // MARK: - Commandes

    private func controls(_ track: Track) -> some View {
        VStack(spacing: 0) {
            if player.onStation {
                // En direct, pas de position à choisir ni de temps restant : l'horloge est celle du serveur.
                LiveBadge().frame(height: 42)
            } else {
                ClockScrubber(clock: player.clock, fallbackDuration: Double(track.durationSeconds ?? 0)) { fraction in
                    player.seek(toFraction: fraction)
                } onScrub: { active in
                    scrubbing = active
                    if !active { activity += 1 }
                }
            }

            if let message = player.errorMessage {
                Text(message)
                    .font(Typo.rowSubtitle)
                    .foregroundStyle(Tone.danger)
                    .multilineTextAlignment(.center)
                    .padding(.top, 6)
                    .transition(.opacity)
            }

            TVCastBanner()
                .padding(.top, 10)

            TransportRow(player: player)
                .padding(.vertical, 22)

            if cast.active != nil {
                TVVolumeSlider()
            } else {
                HStack(spacing: 12) {
                    Image(systemName: "speaker.fill").font(.system(size: 12)).foregroundStyle(Tone.tertiary)
                    SystemVolumeView().frame(height: 30)
                    Image(systemName: "speaker.wave.3.fill").font(.system(size: 12)).foregroundStyle(Tone.tertiary)
                }
            }

            // Paroles · où sort la musique (AirPods, AirPlay, PS5, PC) · file.
            HStack(alignment: .top) {
                panelButton(.lyrics, icon: "quote.bubble")
                Spacer()
                OutputButton()
                Spacer()
                if player.onStation {
                    // La file n'a pas de sens en direct : on garde la place pour que le reste ne bouge pas.
                    Color.clear.frame(width: 44, height: 36)
                } else {
                    panelButton(.queue, icon: "list.bullet")
                }
            }
            .padding(.horizontal, 30)
            .padding(.top, 16)
        }
    }

    private func panelButton(_ target: Panel, icon: String) -> some View {
        let active = panel == target
        return Button {
            withAnimation(Motion.smooth) { panel = active ? .artwork : target }
        } label: {
            Image(systemName: icon)
                .font(.system(size: 19, weight: .semibold))
                .foregroundStyle(active ? Color.black : Tone.secondary)
                .frame(width: 44, height: 36)
                .background(
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .fill(active ? Color.white : Color.clear)
                )
        }
        .buttonStyle(.pressable(scale: 0.85))
        .accessibilityLabel(target == .queue ? "File d'attente" : "Paroles")
        .sensoryFeedback(.selection, trigger: panel)
    }

    // MARK: - Actions

    private func reportWrongVersion(_ track: Track) async {
        do {
            try await APIClient.shared.reportWrongVersion(track)
            // Un téléchargement de ce titre est la même mauvaise version.
            DownloadManager.shared.remove(track)
            if player.current?.id == track.id { player.reloadCurrent() }
        } catch {
            player.errorMessage = error.localizedDescription
        }
    }

    private func startArtistRadio(source: String, artistId: String) {
        isStartingRadio = true
        Task {
            do {
                try await player.playStation(name: player.current.map { "Radio \($0.artist)" }) {
                    try await APIClient.shared.artistRadio(source: source, id: artistId)
                }
            } catch {
                player.errorMessage = error.localizedDescription
            }
            isStartingRadio = false
        }
    }

    private func loadMoments() async {
        guard let track = player.current else { return }
        moments = (try? await APIClient.shared.moments(for: track)) ?? []
    }

    /// Le titre a-t-il un clip ? Son bouton n'apparaît que si oui ; une panne passagère se retente.
    private func findClip() async {
        guard let track = player.current else { return }
        if clipTrackId != track.id { withAnimation(Motion.smooth) { clipTrackId = nil } }
        guard Track.clipSources.contains(track.source), !player.onStation else { leaveClip(track); return }
        for attempt in 0..<3 {
            // Titres passés à la volée : on ne cherche le clip que de celui sur lequel on s'arrête.
            try? await Task.sleep(for: .milliseconds(attempt == 0 ? 500 : 3000))
            guard !Task.isCancelled else { return }
            guard let info = try? await APIClient.shared.clipInfo(source: track.source, id: track.sourceId, mix: panel == .clip) else { continue }
            guard !Task.isCancelled, player.current?.id == track.id else { return }
            if info.available {
                withAnimation(Motion.bouncy) { clipTrackId = track.id }
                #if DEBUG
                if CapturePreview.screen == "clip" { panel = .clip }
                #endif
            } else {
                leaveClip(track)
            }
            return
        }
    }

    /// L'écran du clip était ouvert et ce titre n'en a pas : retour à la pochette.
    private func leaveClip(_ track: Track) {
        guard panel == .clip, player.current?.id == track.id else { return }
        withAnimation(Motion.smooth) { panel = .artwork }
    }

    private func toggleLike(_ track: Track) async {
        if !likes.contains(track) { likeBounce += 1 }
        do {
            try await likes.toggle(track)
        } catch {
            player.errorMessage = error.localizedDescription
        }
    }
}

/// Précédent / lecture-pause / suivant : gros symboles nus, rebond et retour
/// haptique à chaque appui, comme Musique.
private struct TransportRow: View {
    @ObservedObject var player: PlayerManager
    @State private var backTaps = 0
    @State private var forwardTaps = 0
    @State private var showsSpinner = false

    var body: some View {
        HStack {
            Spacer()
            if !player.onStation {
                Button {
                    backTaps += 1
                    player.previous()
                } label: {
                    Image(systemName: "backward.fill")
                        .font(.system(size: 30))
                        .symbolEffect(.bounce.byLayer, value: backTaps)
                        .frame(width: 70, height: 70)
                }
                .buttonStyle(.pressable(scale: 0.8))
                .accessibilityLabel("Précédent")
                Spacer()
            }
            Button {
                player.togglePlayPause()
            } label: {
                Group {
                    if showsSpinner {
                        ProgressView().tint(.white).scaleEffect(1.5).transition(.opacity)
                    } else {
                        // Le titre se lance : on montre déjà « pause », comme si le son était là.
                        Image(systemName: player.isPlaying || player.isLoading ? "pause.fill" : "play.fill")
                            .font(.system(size: 46))
                            .contentTransition(.symbolEffect(.replace.downUp))
                            .transition(.opacity)
                    }
                }
                .frame(width: 84, height: 84)
                .animation(Motion.snappy, value: showsSpinner)
                // Un chargement court ne mérite pas un sablier : il ne faisait que clignoter à chaque titre.
                .task(id: player.isLoading) {
                    guard player.isLoading else { showsSpinner = false; return }
                    try? await Task.sleep(for: .milliseconds(600))
                    if !Task.isCancelled { showsSpinner = true }
                }
            }
            .buttonStyle(.pressable(scale: 0.82))
            .accessibilityLabel(player.isPlaying || player.isLoading ? "Pause" : "Lecture")
            .sensoryFeedback(.impact(weight: .medium), trigger: player.isPlaying)
            Spacer()
            if !player.onStation {
                Button {
                    forwardTaps += 1
                    player.next()
                } label: {
                    Image(systemName: "forward.fill")
                        .font(.system(size: 30))
                        .symbolEffect(.bounce.byLayer, value: forwardTaps)
                        .frame(width: 70, height: 70)
                }
                .buttonStyle(.pressable(scale: 0.8))
                .accessibilityLabel("Suivant")
                .sensoryFeedback(.impact(weight: .light), trigger: forwardTaps)
                Spacer()
            }
        }
        .foregroundStyle(Tone.primary)
    }
}

/// Remplace la barre de progression en station : « En direct » (même mot que le web).
private struct LiveBadge: View {
    var body: some View {
        HStack(spacing: 6) {
            Circle().frame(width: 7, height: 7)
            Text("En direct").tracking(0.6).textCase(.uppercase)
        }
        .font(.system(size: 12, weight: .bold))
        .foregroundStyle(Tone.secondary)
        .frame(maxWidth: .infinity)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("En direct")
    }
}

/// La barre du lecteur branchée sur l'horloge : elle seule se redessine à chaque battement, pas tout le lecteur.
private struct ClockScrubber: View {
    @ObservedObject var clock: PlaybackClock
    let fallbackDuration: Double
    var onSeek: (Double) -> Void
    var onScrub: (Bool) -> Void

    var body: some View {
        PlayerScrubber(
            progress: clock.time.progress,
            duration: clock.time.duration > 0 ? clock.time.duration : fallbackDuration,
            onSeek: onSeek, onScrub: onScrub
        )
    }
}

/// Barre de progression : fine au repos, elle s'épaissit et s'allume sous le
/// doigt ; la position n'est envoyée au lecteur qu'au relâchement (un saut
/// par geste, pas cinquante).
struct PlayerScrubber: View {
    let progress: Double
    let duration: Double
    var onSeek: (Double) -> Void
    /// Début / fin d'un glissement du doigt sur la barre.
    var onScrub: (Bool) -> Void = { _ in }

    @State private var dragFraction: Double?

    var body: some View {
        let fraction = min(1, max(0, dragFraction ?? progress))
        let dragging = dragFraction != nil
        return VStack(spacing: 8) {
            GeometryReader { proxy in
                ZStack(alignment: .leading) {
                    Capsule().fill(Color.white.opacity(0.2))
                    Capsule()
                        .fill(Color.white.opacity(dragging ? 1 : 0.75))
                        .frame(width: max(0, proxy.size.width * fraction))
                }
                .frame(height: dragging ? 12 : 6)
                .frame(maxHeight: .infinity)
                .contentShape(Rectangle())
                .gesture(
                    DragGesture(minimumDistance: 0)
                        .onChanged { value in
                            if dragFraction == nil { onScrub(true) }
                            dragFraction = min(1, max(0, Double(value.location.x / max(1, proxy.size.width))))
                        }
                        .onEnded { _ in
                            if let dragFraction { onSeek(dragFraction) }
                            dragFraction = nil
                            onScrub(false)
                        }
                )
            }
            .frame(height: 24)
            .scaleEffect(x: dragging ? 1.03 : 1, y: 1)

            HStack {
                Text(Self.format(fraction * duration))
                Spacer()
                Text("-" + Self.format(max(0, duration - fraction * duration)))
            }
            .font(Typo.mono)
            .foregroundStyle(dragging ? Tone.primary : Tone.tertiary)
        }
        .animation(Motion.snappy, value: dragging)
        .sensoryFeedback(.selection, trigger: dragging)
    }

    static func format(_ seconds: Double) -> String {
        guard seconds.isFinite else { return "0:00" }
        let total = max(0, Int(seconds))
        return String(format: "%d:%02d", total / 60, total % 60)
    }
}

/// Fondu en haut et en bas d'une zone défilante : le contenu apparaît et
/// disparaît au lieu d'être coupé net.
struct EdgeFade: View {
    var body: some View {
        LinearGradient(
            stops: [
                .init(color: .clear, location: 0),
                .init(color: .black, location: 0.08),
                .init(color: .black, location: 0.9),
                .init(color: .clear, location: 1),
            ],
            startPoint: .top, endPoint: .bottom
        )
    }
}

/// Pochette immersive : pleine largeur (légèrement plus haute que large),
/// sous la barre d'état, fondue vers le bas dans le fond vivant. Elle respire
/// et dérive en continu pendant la lecture (`livingImage`), bat avec les
/// basses, se fige en pause.
struct ImmersiveArtwork: View {
    let url: String?
    let playing: Bool
    var tempo: Double? = nil
    /// Pochette animée Apple Music, quand l'album en a une : elle apparaît en
    /// fondu par-dessus la pochette fixe.
    var videoURL: URL? = nil

    @State private var pulse = PulseFollower()

    var body: some View {
        // Avec les basses mesurées (ou le tempo), la pochette bat avec le son.
        let beats = playing && !ProcessInfo.processInfo.isLowPowerModeEnabled
        GeometryReader { proxy in
            let width = proxy.size.width
            let height = width * 1.15
            ZStack {
                Artwork(url: url, cornerRadius: 0)
                    .frame(width: width, height: height)
                    .livingImage(running: playing, energy: beats ? { pulse.energy(at: $0, tempo: tempo) } : nil)
                if let videoURL {
                    MotionOverlay(url: videoURL, playing: playing)
                        .frame(width: width, height: height)
                }
            }
            .frame(width: width, height: height)
            .clipped()
                .mask {
                    LinearGradient(
                        stops: [
                            .init(color: .black, location: 0),
                            .init(color: .black, location: 0.6),
                            .init(color: .clear, location: 1),
                        ],
                        startPoint: .top, endPoint: .bottom
                    )
                }
                .overlay(alignment: .top) {
                    // Les boutons du haut restent lisibles sur une pochette claire.
                    LinearGradient(colors: [.black.opacity(0.45), .clear], startPoint: .top, endPoint: .bottom)
                        .frame(height: 150)
                }
        }
        .frame(maxHeight: .infinity, alignment: .top)
        .ignoresSafeArea(edges: .top)
    }
}

// MARK: - File d'attente

/// Les quatre bascules en tête de file, comme dans Musique : actives, elles
/// passent en pastille blanche à pictogramme sombre.
private struct QueueToggles: View {
    @ObservedObject var player: PlayerManager

    var body: some View {
        HStack(spacing: 10) {
            toggle("shuffle", isOn: player.shuffleEnabled, label: "Aléatoire") {
                player.toggleShuffle()
            }
            toggle(player.repeatMode == .one ? "repeat.1" : "repeat", isOn: player.repeatMode != .off, label: "Répéter") {
                player.cycleRepeat()
            }
            toggle("infinity", isOn: player.autoplayEnabled && !player.isStation, label: "Lecture automatique") {
                player.toggleAutoplay()
            }
            .disabled(player.isStation)
            toggle("arrow.triangle.merge", isOn: player.crossfadeEnabled, label: "AutoMix") {
                player.toggleCrossfade()
            }
        }
    }

    private func toggle(_ icon: String, isOn: Bool, label: String, action: @escaping () -> Void) -> some View {
        Button {
            withAnimation(Motion.smooth) { action() }
        } label: {
            Image(systemName: icon)
                .font(.system(size: 16, weight: .semibold))
                .contentTransition(.symbolEffect(.replace))
                .foregroundStyle(isOn ? Color.black : Tone.primary)
                .frame(maxWidth: .infinity)
                .frame(height: 38)
                .background(
                    Capsule(style: .continuous)
                        .fill(isOn ? Color.white : Color.white.opacity(0.12))
                )
        }
        .buttonStyle(.pressable(scale: 0.9))
        .sensoryFeedback(.selection, trigger: isOn)
        .accessibilityLabel(label)
        .accessibilityAddTraits(isOn ? .isSelected : [])
    }
}

/// Ligne de file : pochette, titre, artiste, et poignée de déplacement (un
/// appui long suffit à glisser la ligne).
struct QueueRow: View {
    let track: Track
    var showsHandle = true
    let action: () -> Void

    var body: some View {
        HStack(spacing: 12) {
            Button(action: action) {
                HStack(spacing: 12) {
                    Artwork(url: track.coverURL, cornerRadius: 6)
                        .frame(width: 44, height: 44)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(track.shownTitle)
                            .font(Typo.rowTitle)
                            .foregroundStyle(Tone.primary)
                            .lineLimit(1)
                        Text(track.artistLine())
                            .font(Typo.rowSubtitle)
                            .foregroundStyle(Tone.secondary)
                            .lineLimit(1)
                    }
                    Spacer(minLength: 0)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            if showsHandle {
                Image(systemName: "line.3.horizontal")
                    .font(.system(size: 15, weight: .medium))
                    .foregroundStyle(Tone.tertiary)
            }
        }
        .padding(.vertical, 4)
    }
}

extension View {
    func queueRowStyle() -> some View {
        self
            .listRowBackground(Color.clear)
            .listRowSeparator(.hidden)
            .listRowInsets(EdgeInsets(top: 0, leading: 0, bottom: 0, trailing: 0))
    }
}

/// Contenu du menu « ⋯ » du lecteur plein écran (voir `actionsMenu`).
/// Menu « ⋯ » du lecteur : un vrai menu UIKit (`UIButton` + `UIMenu`),
/// reconstruit seulement quand son contenu change (titre, bibliothèque,
/// téléchargement, minuteur). Le menu SwiftUI se reconstruisait à chaque
/// avancée de la lecture : ouvert, il scintillait et remontait en haut.
struct PlayerActionsMenu: UIViewRepresentable, Equatable {
    struct Actions {
        var addToPlaylist: (Track) -> Void
        var setSleepTimer: (PlayerManager.SleepTimer?) -> Void
        var openRoute: (Route) -> Void
        var startRadio: (String, String) -> Void
        var toggleLike: (Track) -> Void
        var reportWrongVersion: (Track) -> Void
        var openSound: () -> Void
        var shareStory: (Track) -> Void
        var shareLink: (Track) -> Void
        var showCredits: (Track) -> Void
        var showQuality: (Track) -> Void
        var showDiagnostic: (Track) -> Void
        var editExclusive: (Track) -> Void
        var addMoment: (Track) -> Void
    }

    let track: Track?
    let isLiked: Bool
    let isDownloaded: Bool
    let isStartingRadio: Bool
    let sleepTimer: PlayerManager.SleepTimer?
    let actions: Actions

    static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.signature == rhs.signature && lhs.isStartingRadio == rhs.isStartingRadio
    }

    /// Tout ce qui change le contenu du menu.
    private var signature: String {
        "\(track?.id ?? "")|\(isLiked)|\(isDownloaded)|\(String(describing: sleepTimer))"
    }

    final class Coordinator {
        var signature: String?
    }

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeUIView(context: Context) -> UIButton {
        var configuration = UIButton.Configuration.plain()
        configuration.image = UIImage(
            systemName: "ellipsis", withConfiguration: UIImage.SymbolConfiguration(pointSize: 17, weight: .semibold)
        )
        configuration.baseForegroundColor = .white
        configuration.background.backgroundColor = UIColor.white.withAlphaComponent(0.12)
        configuration.cornerStyle = .capsule
        let button = UIButton(configuration: configuration)
        button.showsMenuAsPrimaryAction = true
        button.accessibilityLabel = "Plus d'options"
        return button
    }

    func updateUIView(_ button: UIButton, context: Context) {
        if button.configuration?.showsActivityIndicator != isStartingRadio {
            button.configuration?.showsActivityIndicator = isStartingRadio
        }
        guard context.coordinator.signature != signature else { return }
        context.coordinator.signature = signature
        button.menu = menu()
    }

    private func item(
        _ title: String, _ image: String, attributes: UIMenuElement.Attributes = [],
        _ handler: @escaping @MainActor () -> Void
    ) -> UIAction {
        UIAction(title: title, image: UIImage(systemName: image), attributes: attributes) { _ in
            MainActor.assumeIsolated { handler() }
        }
    }

    private func menu() -> UIMenu {
        guard let track else { return UIMenu(children: []) }
        let actions = actions
        var main: [UIMenuElement] = [
            item("Ajouter à une playlist…", "text.badge.plus") { actions.addToPlaylist(track) },
            item(isLiked ? "Retirer de la bibliothèque" : "Ajouter à la bibliothèque",
                 isLiked ? "minus.circle" : "plus.circle") { actions.toggleLike(track) },
        ]
        if isDownloaded {
            main.append(item("Supprimer le téléchargement", "arrow.down.circle.dotted", attributes: .destructive) {
                DownloadManager.shared.remove(track)
            })
        } else {
            main.append(item("Télécharger", "arrow.down.circle") { DownloadManager.shared.download([track]) })
        }
        if track.isExclusive {
            var exclusive: [UIMenuElement] = [
                item("Qualité" + (track.quality.map { " · \($0)" } ?? ""), "waveform") { actions.showQuality(track) },
            ]
            if AuthManager.shared.account?.isAdmin == true {
                exclusive.append(item("Modifier l'exclu", "pencil") { actions.editExclusive(track) })
            }
            main.append(UIMenu(title: "Exclu", image: UIImage(systemName: "sparkles"), children: exclusive))
        }
        if !track.isExclusive, AuthManager.shared.account?.managesPlayback == true {
            main.append(item("Diagnostic de lecture", "waveform.path.ecg") { actions.showDiagnostic(track) })
        }
        main.append(UIMenu(title: "Réagir et partager", image: UIImage(systemName: "square.and.arrow.up"), children: [
            item("Crédits du titre", "list.bullet.rectangle") { actions.showCredits(track) },
            item("Réagir à ce moment", "bubble.left.and.exclamationmark.bubble.right") { actions.addMoment(track) },
            item("Partager le titre…", "link") { actions.shareLink(track) },
            item("Partager en story", "square.and.arrow.up.on.square") { actions.shareStory(track) },
        ]))
        var radios: [UIMenuElement] = []
        if let artistId = track.artistSourceId {
            radios.append(item("Radio de l'artiste", "dot.radiowaves.left.and.right") {
                actions.startRadio(track.artistRouteSource, artistId)
            })
        }
        if let artistId = track.artistSourceId {
            // « Si tu aimes ce titre » : artistes proches, jamais écoutés.
            radios.append(item("Si tu aimes ce titre…", "sparkles") {
                Task { @MainActor in
                    let player = PlayerManager.shared
                    do {
                        let tracks = try await APIClient.shared.discoverRadio(source: track.artistRouteSource, artistId: artistId, artist: track.artist)
                        guard let first = tracks.first else {
                            player.errorMessage = "Tu connais déjà tous les artistes proches de \(track.artist) !"
                            return
                        }
                        player.play(first, context: tracks, name: "Si tu aimes \(track.artist)")
                    } catch {
                        player.errorMessage = error.localizedDescription
                    }
                }
            })
        }
        main.append(UIMenu(title: "Radios", image: UIImage(systemName: "dot.radiowaves.left.and.right"), children: radios))
        main.append(item("Son, égaliseur et AirPods", "slider.vertical.3") { actions.openSound() })
        var sleep: [UIMenuElement] = [15, 30, 45, 60].map { minutes in
            item("\(minutes) minutes", "timer") { actions.setSleepTimer(.minutes(minutes)) }
        }
        sleep.append(item("Fin du titre", "music.note") { actions.setSleepTimer(.endOfTrack) })
        if track.album != nil || track.albumSourceId != nil {
            sleep.append(item("Fin de l'album", "square.stack") { actions.setSleepTimer(.endOfAlbum) })
        }
        if sleepTimer != nil {
            sleep.append(item("Désactiver", "xmark.circle", attributes: .destructive) { actions.setSleepTimer(nil) })
        }
        main.append(UIMenu(title: sleepTimer == nil ? "Minuteur de sommeil" : "Minuteur activé",
                           image: UIImage(systemName: "moon.zzz"), children: sleep))
        main.append(item("Mode voiture", "car.fill") { Task { @MainActor in CarMode.shared.enter(play: false) } })

        var navigation: [UIMenuElement] = []
        if let artistId = track.artistSourceId {
            navigation.append(item("Voir l'artiste", "person.crop.circle") {
                actions.openRoute(.artist(source: track.artistRouteSource, id: artistId))
            })
        }
        if let albumId = track.albumSourceId {
            navigation.append(item("Voir l'album", "square.stack") {
                actions.openRoute(.album(source: track.source, id: albumId))
            })
        }
        var groups = [
            UIMenu(options: .displayInline, children: main),
            UIMenu(options: .displayInline, children: navigation),
        ]
        if AuthManager.shared.account?.managesPlayback == true {
            groups.append(UIMenu(options: .displayInline, children: [
                item("Mauvaise version ?", "exclamationmark.bubble") { actions.reportWrongVersion(track) },
            ]))
        }
        return UIMenu(children: groups)
    }
}

/// Réaction à poster à un instant du titre.
struct MomentRequest: Identifiable {
    let id = UUID()
    let track: Track
    let position: Double
}
