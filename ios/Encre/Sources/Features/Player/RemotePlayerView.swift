import SwiftUI

/// Lecteur plein écran quand la musique joue sur un autre appareil (le PC…) : le même écran que pour une
/// lecture ici — pochette, paroles, file —, avec la mention « Connecté à … ». Les commandes pilotent l'appareil.
/// Le clip passe tout seul devant la pochette quand il joue sur l'appareil ; les paroles, c'est au choix.
struct RemotePlayerView: View {
    var onClose: () -> Void
    @ObservedObject private var connect = ConnectManager.shared
    @StateObject private var follower = RemoteFollower()
    @AppStorage(Look.immersiveKey) private var immersive = true

    private enum Panel: Equatable { case artwork, lyrics, queue }
    @State private var panel: Panel = .artwork
    @State private var palette: [Color] = ArtworkPalette.fallback
    @State private var volume: Double?
    @Namespace private var hero

    var body: some View {
        Group {
            if let device = connect.remoteTarget { screen(device) }
        }
        .animation(.easeInOut(duration: 0.9), value: palette)
        .task { await follower.run() }
    }

    private func screen(_ device: ConnectDevice) -> some View {
        portrait(device)
            // Téléphone couché : la disposition horizontale (cinéma quand le clip joue) recouvre l'écran vertical.
            .overlay {
                GeometryReader { geo in
                    if geo.size.width > geo.size.height, let track = connect.now(on: device).track {
                        landscape(device, track).frame(width: geo.size.width, height: geo.size.height)
                    }
                }
            }
    }

    private func landscape(_ device: ConnectDevice, _ track: Track) -> some View {
        let now = connect.now(on: device)
        let clipOn = device.clip != nil
        let duration = clipOn ? (follower.clipDuration ?? Double(track.durationSeconds ?? 0)) : Double(track.durationSeconds ?? 0)
        let canClip = ["web", "desktop"].contains(device.kind)
            && ["deezer", "apple", "spotify", "youtube", "soundcloud"].contains(track.source)
        let source = LandscapeSource(
            track: track,
            paused: now.paused,
            buffering: device.buffering == true,
            position: { connect.now(on: device).position },
            duration: { duration },
            toggle: { connect.remote("toggle") },
            next: { connect.remote("next") },
            previous: { connect.remote("previous") },
            seek: { connect.remote("seek", position: $0) },
            liked: device.liked,
            like: device.liked == nil ? nil : { connect.remote("like") },
            close: onClose,
            badge: "Connecté à \(device.name)"
        )
        return LandscapePlayerView(
            source: source, palette: palette,
            clip: clipOn ? LandscapeClip(player: follower.clipPlayer, note: follower.clipNote) : nil,
            clipAction: canClip ? { connect.remote("clip", on: !clipOn) } : nil
        ) {
            RemoteLyricsPanel(follower: follower, playing: !now.paused) { time in
                connect.remote("seek", position: follower.position(forLine: time, track: track, clipOn: clipOn))
            }
        } subtitle: {
            RemoteSubtitle(follower: follower, playing: !now.paused)
        }
        .task(id: track.coverURL) { palette = await ArtworkPalette.colors(for: track.coverURL) }
    }

    private func portrait(_ device: ConnectDevice) -> some View {
        let now = connect.now(on: device)
        let clipOn = device.clip != nil && now.track != nil
        return ZStack {
            LivingBackground(colors: palette, animated: !now.paused)
                .id(palette)
                .transition(.opacity)

            ZStack {
                if immersive, panel == .artwork, !clipOn, let track = now.track {
                    ImmersiveArtwork(url: track.coverURL, playing: !now.paused, tempo: track.bpm)
                        .id(track.id)
                        .transition(.opacity)
                }
            }
            .animation(Motion.smooth, value: now.track?.id)
            .allowsHitTesting(false)

            VStack(spacing: 0) {
                topBar(device)
                if let track = now.track {
                    Group {
                        switch panel {
                        case .artwork:
                            artworkPanel(track, device: device, paused: now.paused, clipOn: clipOn)
                        case .lyrics:
                            compactPanel(track, device: device) {
                                RemoteLyricsPanel(follower: follower, playing: !now.paused) { time in
                                    connect.remote("seek", position: follower.position(forLine: time, track: track, clipOn: clipOn))
                                }
                            }
                        case .queue:
                            compactPanel(track, device: device) { RemoteQueuePanel(device: device) }
                        }
                    }
                    .frame(maxHeight: .infinity)
                    controls(device, now: now, track: track, clipOn: clipOn)
                } else {
                    emptyState(device)
                }
            }
            .padding(.horizontal, 26)
            .padding(.bottom, 8)
        }
        .task(id: now.track?.coverURL) {
            palette = await ArtworkPalette.colors(for: now.track?.coverURL)
        }
    }

    // MARK: Haut

    private func topBar(_ device: ConnectDevice) -> some View {
        HStack {
            Button(action: onClose) {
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
                // À qui on parle ; un appui propose de reprendre ici ou de se déconnecter.
                Menu {
                    if connect.now(on: device).track != nil {
                        Button("Reprendre ici, sur cet iPhone", systemImage: "iphone") { connect.listenHere(from: device) }
                    }
                    Button("Se déconnecter de \(device.name)", systemImage: "xmark.circle", role: .destructive) { connect.release() }
                } label: {
                    HStack(spacing: 5) {
                        Image(systemName: connectDeviceSymbol(device.kind))
                        Text("Connecté à \(device.name)").lineLimit(1)
                        Image(systemName: "chevron.down").font(.system(size: 9, weight: .bold))
                    }
                    .font(Typo.caption)
                    .foregroundStyle(Tone.primary)
                    .padding(.horizontal, 10).padding(.vertical, 4)
                    .background(Capsule().fill(Color.white.opacity(0.15)))
                }
                if connect.now(on: device).track != nil {
                    Button { connect.listenHere(from: device) } label: {
                        Label("Reprendre ici", systemImage: "iphone")
                            .font(Typo.caption).foregroundStyle(.black)
                            .padding(.horizontal, 14).frame(height: 30)
                            .background(Capsule().fill(.white))
                    }
                    .buttonStyle(.pressable(scale: 0.95))
                    .accessibilityHint("La musique continue sur cet iPhone, à la même seconde")
                }
            }
            Spacer()
            clipButton(device)
        }
        .padding(.top, 8)
    }

    /// Lance (ou quitte) le clip du titre sur l'appareil ; une fois lancé, il apparaît ici tout seul.
    @ViewBuilder
    private func clipButton(_ device: ConnectDevice) -> some View {
        // Seuls le web et le PC savent lancer un clip, et seulement pour un titre du catalogue.
        if let track = connect.now(on: device).track, ["web", "desktop"].contains(device.kind),
           ["deezer", "apple", "spotify", "youtube", "soundcloud"].contains(track.source) {
            let on = device.clip != nil
            Button {
                connect.remote("clip", on: !on)
                // Le serveur cherche le clip pour l'appareil ; on lui demande aussi, pour que tout soit prêt des deux côtés.
                if !on { Task { _ = try? await APIClient.shared.clipInfo(source: track.source, id: track.sourceId, height: device.clip ?? 1080) } }
            } label: {
                Image(systemName: on ? "play.rectangle.fill" : "play.rectangle")
                    .font(.system(size: 19, weight: .semibold))
                    .foregroundStyle(on ? Color.black : Tone.primary)
                    .frame(width: 40, height: 40)
                    .background(Circle().fill(on ? Color.white : Color.clear))
            }
            .buttonStyle(.pressable(scale: 0.85))
            .sensoryFeedback(.selection, trigger: on)
            .accessibilityLabel(on ? "Quitter le clip" : "Lancer le clip")
        } else {
            Color.clear.frame(width: 40, height: 40)
        }
    }

    // MARK: Panneaux

    @ViewBuilder
    private func artworkPanel(_ track: Track, device: ConnectDevice, paused: Bool, clipOn: Bool) -> some View {
        if clipOn {
            VStack(spacing: 0) {
                Spacer(minLength: 16)
                clipCard
                Spacer(minLength: 24)
                titleRow(track, device: device, compact: false).padding(.bottom, 18)
            }
        } else if immersive {
            // La pochette est derrière : on ne garde que le titre, calé en bas.
            VStack(spacing: 0) {
                Spacer(minLength: 0)
                titleRow(track, device: device, compact: false).padding(.bottom, 18)
            }
        } else {
            VStack(spacing: 0) {
                Spacer(minLength: 16)
                GeometryReader { proxy in
                    let side = min(proxy.size.width, proxy.size.height)
                    Artwork(url: track.coverURL, cornerRadius: 14)
                        .matchedGeometryEffect(id: "artwork", in: hero)
                        .frame(width: side, height: side)
                        .scaleEffect(paused ? 0.8 : 1)
                        .shadow(color: .black.opacity(paused ? 0.25 : 0.45), radius: paused ? 14 : 30, y: paused ? 8 : 18)
                        .animation(Motion.bouncy, value: paused)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .id(track.id)
                }
                .aspectRatio(1, contentMode: .fit)
                Spacer(minLength: 24)
                titleRow(track, device: device, compact: false).padding(.bottom, 18)
            }
        }
    }

    /// L'image du clip, muette (le son vient de l'appareil), calée sur sa position.
    private var clipCard: some View {
        ZStack {
            Color.black
            ClipVideoSurface(player: follower.clipPlayer)
            if follower.clipPlayer == nil {
                VStack(spacing: 8) {
                    if follower.clipNote == "Recherche du clip…" { ProgressView().tint(.white) }
                    Text(follower.clipNote).font(Typo.rowSubtitle).foregroundStyle(Tone.secondary)
                }
            }
        }
        .aspectRatio(16 / 9, contentMode: .fit)
        .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
        .shadow(color: .black.opacity(0.4), radius: 26, y: 16)
    }

    private func compactPanel<Content: View>(_ track: Track, device: ConnectDevice, @ViewBuilder content: () -> Content) -> some View {
        VStack(spacing: 14) {
            HStack(spacing: 14) {
                Artwork(url: track.coverURL, cornerRadius: 8)
                    .matchedGeometryEffect(id: "artwork", in: hero)
                    .frame(width: 62, height: 62)
                    .shadow(color: .black.opacity(0.3), radius: 10, y: 5)
                    // Toucher la petite pochette : retour au lecteur, comme en lecture ici.
                    .contentShape(Rectangle())
                    .onTapGesture { withAnimation(Motion.smooth) { panel = .artwork } }
                    .sensoryFeedback(.impact(weight: .light), trigger: panel)
                titleRow(track, device: device, compact: true)
            }
            .padding(.top, 14)
            content()
                .frame(maxHeight: .infinity)
                .transition(.opacity.combined(with: .move(edge: .bottom)))
        }
    }

    private func titleRow(_ track: Track, device: ConnectDevice, compact: Bool) -> some View {
        HStack(alignment: .center, spacing: 12) {
            VStack(alignment: .leading, spacing: 3) {
                Text(track.shownTitle)
                    .font(.system(size: compact ? 17 : 22, weight: .bold))
                    .foregroundStyle(Tone.primary)
                    .lineLimit(1)
                Text(TrackArtistsCache.shared.line(for: track))
                    .font(.system(size: compact ? 15 : 19, weight: .regular))
                    .foregroundStyle(Tone.secondary)
                    .lineLimit(1)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .id(track.id)
            .transition(.opacity)

            if let liked = device.liked {
                Button { connect.remote("like") } label: {
                    Image(systemName: liked ? "heart.fill" : "heart")
                        .font(.system(size: compact ? 18 : 22, weight: .semibold))
                        .foregroundStyle(Tone.primary)
                        .contentTransition(.symbolEffect(.replace))
                        .frame(width: 40, height: 40)
                }
                .buttonStyle(.pressable(scale: 0.8))
                .accessibilityLabel(liked ? "Retirer des titres likés" : "Liker")
                .sensoryFeedback(.success, trigger: liked)
            }
        }
    }

    // MARK: Commandes

    private func controls(_ device: ConnectDevice, now: ConnectManager.RemoteNow, track: Track, clipOn: Bool) -> some View {
        // Quand le clip joue sur l'appareil, sa position et sa durée sont celles du clip.
        let duration = clipOn ? (follower.clipDuration ?? Double(track.durationSeconds ?? 0)) : Double(track.durationSeconds ?? 0)
        return VStack(spacing: 0) {
            TimelineView(.periodic(from: .now, by: 0.5)) { _ in
                let position = min(connect.now(on: device).position, duration > 0 ? duration : .infinity)
                PlayerScrubber(progress: duration > 0 ? position / duration : 0, duration: duration) { fraction in
                    connect.remote("seek", position: fraction * duration)
                }
            }

            HStack {
                Spacer()
                transportButton("backward.fill", "Précédent", 30, 70) { connect.remote("previous") }
                Spacer()
                Button { connect.remote("toggle") } label: {
                    Group {
                        if device.buffering == true {
                            ProgressView().tint(.white).scaleEffect(1.5)
                        } else {
                            Image(systemName: now.paused ? "play.fill" : "pause.fill")
                                .font(.system(size: 46))
                                .contentTransition(.symbolEffect(.replace.downUp))
                        }
                    }
                    .frame(width: 84, height: 84)
                }
                .buttonStyle(.pressable(scale: 0.82))
                .accessibilityLabel(now.paused ? "Lecture" : "Pause")
                .sensoryFeedback(.impact(weight: .medium), trigger: now.paused)
                Spacer()
                transportButton("forward.fill", "Suivant", 30, 70) { connect.remote("next") }
                Spacer()
            }
            .foregroundStyle(Tone.primary)
            .padding(.vertical, 22)

            // Les boutons de volume de l'iPhone règlent déjà celui de l'appareil ; le curseur aussi.
            HStack(spacing: 12) {
                Image(systemName: "speaker.fill").font(.system(size: 12)).foregroundStyle(Tone.tertiary)
                Slider(value: Binding(
                    get: { volume ?? device.volume ?? 1 },
                    set: { volume = $0 }
                ), in: 0...1) { editing in
                    if !editing, let chosen = volume {
                        connect.remote("volume", volume: chosen)
                        volume = nil  // ensuite, le volume réel de l'appareil
                    }
                }
                .tint(.white)
                Image(systemName: "speaker.wave.3.fill").font(.system(size: 12)).foregroundStyle(Tone.tertiary)
            }

            // Paroles · où sort la musique (cet iPhone, PC…) · file.
            HStack(alignment: .top) {
                panelButton(.lyrics, icon: "quote.bubble")
                Spacer()
                OutputButton()
                Spacer()
                panelButton(.queue, icon: "list.bullet")
            }
            .padding(.horizontal, 30)
            .padding(.top, 16)
        }
    }

    private func transportButton(_ icon: String, _ label: String, _ size: CGFloat, _ frame: CGFloat, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon)
                .font(.system(size: size))
                .frame(width: frame, height: frame)
        }
        .buttonStyle(.pressable(scale: 0.8))
        .accessibilityLabel(label)
        .sensoryFeedback(.impact(weight: .light), trigger: icon)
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

    // MARK: Rien en lecture

    private func emptyState(_ device: ConnectDevice) -> some View {
        VStack(spacing: 0) {
            Spacer()
            VStack(spacing: 10) {
                Image(systemName: connectDeviceSymbol(device.kind))
                    .font(.system(size: 54, weight: .light)).foregroundStyle(Tone.tertiary)
                Text("Rien en lecture sur \(device.name)").font(Typo.headline).foregroundStyle(Tone.primary)
                Text("Envoie-lui ta musique, ou lance un titre dessus.")
                    .font(Typo.rowSubtitle).foregroundStyle(Tone.secondary)
            }
            .multilineTextAlignment(.center)
            .frame(maxWidth: .infinity)
            Spacer()
            HStack {
                if let session = connect.session, session.deviceId != device.id {
                    Button {
                        Task { await connect.listen(on: device) }
                    } label: {
                        Label("Envoyer « \(session.track.title) »", systemImage: "laptopcomputer.and.arrow.down")
                            .font(Typo.rowTitle).foregroundStyle(.black).lineLimit(1)
                            .padding(.horizontal, 16).frame(height: 38)
                            .background(Capsule().fill(.white))
                    }
                    .buttonStyle(.pressable(scale: 0.95))
                }
                Spacer()
                OutputButton()
            }
            .padding(.bottom, 8)
        }
    }
}

/// « À suivre » de l'appareil piloté, dans le panneau de la file : aléatoire et répétition (s'il les donne), puis
/// les titres qui suivent ; un appui lance le titre dessus.
struct RemoteQueuePanel: View {
    let device: ConnectDevice
    @ObservedObject private var connect = ConnectManager.shared
    @State private var queue: ConnectQueue?
    @State private var failed = false

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 10) {
                if let shuffle = device.shuffle {
                    toggle("shuffle", on: shuffle, label: "Aléatoire") { connect.remote("shuffle") }
                }
                if let mode = device.repeatMode {
                    toggle(mode == "one" ? "repeat.1" : "repeat", on: mode != "off", label: "Répéter") { connect.remote("repeat") }
                }
            }
            .padding(.top, 6)

            List {
                Text("Poursuivre la lecture").font(Typo.headline).foregroundStyle(Tone.primary)
                    .padding(.bottom, 4).queueRowStyle()
                if let queue {
                    let upcoming = Array(queue.queue.enumerated()).filter { $0.offset > queue.index }
                    if upcoming.isEmpty {
                        Text("Rien après ce morceau.").font(Typo.rowSubtitle).foregroundStyle(Tone.secondary)
                            .padding(.vertical, 10).queueRowStyle()
                    }
                    ForEach(upcoming, id: \.offset) { item in
                        QueueRow(track: item.element, showsHandle: false) { connect.remote("play_index", index: item.offset) }
                            .queueRowStyle()
                    }
                } else if failed {
                    Text("\(device.name) ne répond pas.").font(Typo.rowSubtitle).foregroundStyle(Tone.secondary).queueRowStyle()
                } else {
                    ProgressView().tint(.white).frame(maxWidth: .infinity).queueRowStyle()
                }
            }
            .listStyle(.plain)
            .scrollContentBackground(.hidden)
            .scrollIndicators(.hidden)
            .environment(\.defaultMinListRowHeight, 10)
            .mask { EdgeFade() }
        }
        .task(id: connect.now(on: device).track?.id) {
            queue = nil
            failed = false
            do { queue = try await APIClient.shared.connectQueue(deviceId: device.id) } catch { failed = true }
        }
    }

    private func toggle(_ icon: String, on: Bool, label: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon)
                .font(.system(size: 16, weight: .semibold))
                .contentTransition(.symbolEffect(.replace))
                .foregroundStyle(on ? Color.black : Tone.primary)
                .frame(maxWidth: .infinity)
                .frame(height: 38)
                .background(Capsule(style: .continuous).fill(on ? Color.white : Color.white.opacity(0.12)))
        }
        .buttonStyle(.pressable(scale: 0.9))
        .sensoryFeedback(.selection, trigger: on)
        .accessibilityLabel(label)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}
