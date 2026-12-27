import SwiftUI

/// Ligne de morceau : pochette, titre, artiste, bouton « … » — et un égaliseur
/// animé à la place du numéro ou sur la pochette quand c'est le morceau en cours.
struct TrackRow: View {
    let track: Track
    var index: Int?
    var showsArtwork = true
    var isCurrent = false
    var isPlaying = false
    /// Nom d'artiste tapable (vers sa fiche) et entrée « Voir l'album » du
    /// menu contextuel ; `nil` si l'écran ne peut pas naviguer ou si le
    /// serveur n'a pas l'identifiant. Déclarés avant `action` pour que la
    /// syntaxe `TrackRow(...) { lecture }` cible toujours `action`.
    var onOpenArtist: (() -> Void)? = nil
    var onOpenAlbum: (() -> Void)? = nil
    var onRemove: (() -> Void)? = nil
    /// Mots cherchés à surligner (écran de recherche) ; vide partout ailleurs.
    var highlight = ""
    var action: () -> Void
    @Environment(\.addToPlaylist) private var addToPlaylist
    @Environment(\.rowSwipes) private var rowSwipes
    @ObservedObject private var downloads = DownloadManager.shared
    @ObservedObject private var likes = LikeStore.shared
    // Piloter un autre appareil : c'est son titre qui est « en cours », pas celui resté chargé sur l'iPhone.
    @ObservedObject private var remote = RemoteFlag.shared
    private var current: Bool { remote.isRemote ? remote.trackId == track.id : isCurrent }
    private var animating: Bool { remote.isRemote ? !remote.paused : isPlaying }
    /// Les feuilles du menu : une seule à la fois, donc un seul modificateur par ligne (il y en avait cinq, sur
    /// chaque ligne de chaque liste).
    private enum Panel: String, Identifiable {
        case credits, share, quality, diagnostic, editor
        var id: String { rawValue }
    }
    @State private var panel: Panel?
    @State private var confirmsDelete = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 12) {
                if let index {
                    ZStack {
                        if current {
                            EqualizerBars(isAnimating: animating).frame(width: 14, height: 14)
                        } else {
                            Text("\(index)").font(Typo.body).foregroundStyle(Tone.tertiary).monospacedDigit()
                        }
                    }
                    .frame(width: 26)
                }
                if showsArtwork {
                    ZStack {
                        Artwork(url: track.coverURL, cornerRadius: 5)
                        if current && index == nil {
                            Color.black.opacity(0.45)
                            EqualizerBars(isAnimating: animating).frame(width: 16, height: 16)
                        }
                    }
                    .frame(width: 48, height: 48)
                }
                VStack(alignment: .leading, spacing: 1) {
                    HStack(spacing: 6) {
                        HighlightedText(text: track.shownTitle, highlight: highlight)
                            .font(Typo.rowTitle)
                            .foregroundStyle(Tone.primary)
                            .lineLimit(1)
                        ExclusiveTag(track: track)
                    }
                    HighlightedText(text: track.artistLine(), highlight: highlight)
                        .font(Typo.rowSubtitle)
                        .foregroundStyle(Tone.secondary)
                        .lineLimit(1)
                }
                Spacer(minLength: 8)
                if likes.contains(track) {
                    Image(systemName: "heart.fill")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(Tone.tertiary)
                        .transition(.scale.combined(with: .opacity))
                        .accessibilityLabel("Dans tes favoris")
                }
                downloadBadge
                if track.isReleased {
                    // La place du bouton « … », posé par-dessus la ligne.
                    Color.clear.frame(width: 26, height: 1)
                } else {
                    // Titre pas encore sorti : grisé, avec son jour de sortie.
                    HStack(spacing: 4) {
                        Image(systemName: "clock").font(.system(size: 11, weight: .semibold))
                        Text(ReleaseClock.shortLabel(isoDay: track.releaseDate) ?? "Bientôt")
                            .font(.system(size: 12, weight: .semibold))
                    }
                    .foregroundStyle(Tone.secondary)
                }
            }
            .padding(.vertical, 3.5)
            .frame(minHeight: 55)
        }
        // Le doigt se pose : le serveur cherche déjà le titre.
        .buttonStyle(TrackRowStyle { ListenAhead.shared.announce([track], after: .zero) })
        .modifier(PlayNextSwipe(enabled: rowSwipes && track.isReleased) { playNext() })
        .animation(Motion.snappy, value: likes.contains(track))
        // Pas encore sorti : estompé et sans effet (ni lecture, ni menu).
        .opacity(track.isReleased ? 1 : 0.4)
        .sheet(item: $panel) { panel in
            switch panel {
            case .credits: CreditsView(track: track)
            case .share: SonaShareSheet(target: .track(track))
            case .quality: ExclusiveQualitySheet(track: track)
            case .diagnostic: DiagnoseSheet(track: track)
            case .editor: ExclusiveEditorView(existing: track) {}
            }
        }
        .confirmationDialog("Supprimer « \(track.title) » ? Le fichier sera aussi effacé de Discord.", isPresented: $confirmsDelete, titleVisibility: .visible) {
            Button("Supprimer", role: .destructive) {
                Task { try? await APIClient.shared.deleteExclusive(id: track.sourceId) }
            }
        }
        .overlay(alignment: .trailing) {
            // Le même menu qu'en appui long, à portée de pouce. Hors du bouton : il ne lance pas le titre.
            if track.isReleased {
                Menu { menuItems } label: {
                    Image(systemName: "ellipsis").font(.system(size: 15, weight: .semibold)).foregroundStyle(Tone.primary)
                        .frame(width: 40, height: 48, alignment: .trailing)
                        .contentShape(Rectangle())
                }
                .accessibilityLabel("Plus d'actions pour \(track.title)")
            }
        }
        .contextMenu { menuItems }
        // En dernier, pour couper aussi le menu contextuel d'un titre pas encore sorti.
        .allowsHitTesting(track.isReleased)
    }
}

/// Une ligne sous le doigt : elle s'éclaire d'un bord à l'autre, comme dans Musique.
struct TrackRowStyle: ButtonStyle {
    var onPress: () -> Void = {}

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .contentShape(Rectangle())
            .background {
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .fill(Color.white.opacity(configuration.isPressed ? 0.1 : 0))
                    .padding(.horizontal, -10)
            }
            .animation(configuration.isPressed ? nil : .easeOut(duration: 0.3), value: configuration.isPressed)
            .onChange(of: configuration.isPressed) { _, pressed in if pressed { onPress() } }
    }
}

extension TrackRow {
    @ViewBuilder
    private var menuItems: some View {
        if PartyManager.shared.isGuest {
            Button { Task { await PartyManager.shared.propose(track) } } label: {
                Label("Proposer à la session", systemImage: "person.2.wave.2")
            }
        }
        Button { toggleLike() } label: {
            Label(likes.contains(track) ? "Retirer des favoris" : "Ajouter aux favoris", systemImage: likes.contains(track) ? "heart.slash" : "heart")
        }
        Button { playNext() } label: {
            Label("Lire ensuite", systemImage: "text.line.first.and.arrowtriangle.forward")
        }
        // Sona Connect : lancer le titre sur un PC allumé.
        ForEach(ConnectManager.shared.otherDevices.filter { $0.kind != "iphone" }) { device in
            Button {
                Task { await ConnectManager.shared.play([track], on: device) }
            } label: {
                Label("Écouter sur \(device.name)", systemImage: "laptopcomputer")
            }
        }
        Button {
            PlayerManager.shared.playLater([track])
            ActionToast.shared.show("Ajouté à la file", icon: "text.line.last.and.arrowtriangle.forward")
        } label: {
            Label("Lire après", systemImage: "text.line.last.and.arrowtriangle.forward")
        }
        if downloads.isDownloaded(track) {
            Button(role: .destructive) { downloads.remove(track) } label: {
                Label("Supprimer le téléchargement", systemImage: "arrow.down.circle.dotted")
            }
        } else {
            Button { downloads.download([track]) } label: {
                Label("Télécharger", systemImage: "arrow.down.circle")
            }
        }
        if let addToPlaylist {
            Button { addToPlaylist([track]) } label: {
                Label("Ajouter à une playlist…", systemImage: "text.badge.plus")
            }
        }
        if track.isExclusive {
            Button { panel = .quality } label: {
                Label("Qualité" + (track.quality.map { " · \($0)" } ?? ""), systemImage: "waveform")
            }
            if AuthManager.shared.account?.isAdmin == true {
                Button { panel = .editor } label: {
                    Label("Modifier l'exclu", systemImage: "pencil")
                }
                Button(role: .destructive) { confirmsDelete = true } label: {
                    Label("Supprimer l'exclu", systemImage: "trash")
                }
            }
        }
        if !track.isExclusive, AuthManager.shared.account?.managesPlayback == true {
            Button { panel = .diagnostic } label: { Label("Diagnostic de lecture", systemImage: "waveform.path.ecg") }
        }
        Button { panel = .credits } label: { Label("Crédits du titre", systemImage: "list.bullet.rectangle") }
        Button { panel = .share } label: { Label("Partager…", systemImage: "link") }
        if let onOpenArtist {
            Button(action: onOpenArtist) { Label("Voir l'artiste", systemImage: "person.crop.circle") }
        }
        if let onOpenAlbum {
            Button(action: onOpenAlbum) { Label("Voir l'album", systemImage: "square.stack") }
        }
        if let onRemove {
            Button(role: .destructive, action: onRemove) { Label("Retirer de la bibliothèque", systemImage: "trash") }
        }
    }

    private func playNext() {
        PlayerManager.shared.playNext([track])
        ActionToast.shared.show("Lu juste après", icon: "text.line.first.and.arrowtriangle.forward")
    }

    private func toggleLike() {
        Task {
            do {
                let liked = try await LikeStore.shared.toggle(track)
                ActionToast.shared.show(liked ? "Ajouté aux favoris" : "Retiré des favoris", icon: liked ? "heart.fill" : "heart.slash")
            } catch {
                ActionToast.shared.show(error.localizedDescription, icon: "exclamationmark.triangle")
            }
        }
    }

    /// Pastille « téléchargé » (ou en cours) à côté de la durée.
    @ViewBuilder
    fileprivate var downloadBadge: some View {
        switch downloads.state(of: track) {
        case .done:
            Image(systemName: "arrow.down.circle.fill")
                .font(.system(size: 12))
                .foregroundStyle(Tone.tertiary)
        case .downloading:
            ProgressView().controlSize(.mini).tint(.white)
        case .queued:
            Image(systemName: "arrow.down.circle.dotted")
                .font(.system(size: 12))
                .foregroundStyle(Tone.tertiary)
        case .failed:
            Image(systemName: "exclamationmark.circle")
                .font(.system(size: 12))
                .foregroundStyle(Tone.danger)
        case .none:
            EmptyView()
        }
    }
}

/// Égaliseur trois barres du morceau en cours (figé en pause).
struct EqualizerBars: View {
    var isAnimating: Bool

    var body: some View {
        TimelineView(.animation(minimumInterval: 1 / 20, paused: !isAnimating)) { timeline in
            let t = timeline.date.timeIntervalSinceReferenceDate
            GeometryReader { proxy in
                HStack(alignment: .bottom, spacing: proxy.size.width * 0.18) {
                    ForEach(0..<3, id: \.self) { i in
                        let phase = t * (5.5 + Double(i) * 1.7) + Double(i) * 1.3
                        let level = isAnimating ? 0.3 + 0.7 * abs(sin(phase)) : 0.3
                        Capsule()
                            .fill(Tone.primary)
                            .frame(height: proxy.size.height * level)
                    }
                }
                .frame(maxHeight: .infinity, alignment: .bottom)
            }
        }
    }
}

/// Vignette carrée d'un morceau (accueil).
struct TrackTile: View {
    let track: Track
    var size: CGFloat = Shelf.tile
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 7) {
                Artwork(url: track.coverURL, cornerRadius: Shelf.radius)
                    .frame(width: size, height: size)
                VStack(alignment: .leading, spacing: 1) {
                    Text(track.shownTitle).font(Typo.tileTitle).foregroundStyle(Tone.primary).lineLimit(1)
                    Text(track.artistLine()).font(Typo.tileSubtitle).foregroundStyle(Tone.secondary).lineLimit(1)
                }
            }
            .frame(width: size, alignment: .leading)
        }
        .buttonStyle(.pressable)
    }
}

/// Vignette d'album : pochette, titre, artiste · année.
struct AlbumTile: View {
    let album: Album
    var size: CGFloat = Shelf.tile
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 7) {
                Artwork(url: album.coverURL, cornerRadius: Shelf.radius, symbol: "square.stack")
                    .frame(width: size, height: size)
                    .zoomSource(.album(source: album.source, id: album.sourceId))
                VStack(alignment: .leading, spacing: 1) {
                    Text(album.shownTitle).font(Typo.tileTitle).foregroundStyle(Tone.primary).lineLimit(1)
                    Text([album.artistLine, album.year].compactMap { $0 }.joined(separator: " · "))
                        .font(Typo.tileSubtitle).foregroundStyle(Tone.secondary).lineLimit(1)
                }
            }
            .frame(width: size, alignment: .leading)
        }
        .buttonStyle(.pressable)
    }
}

/// Album annoncé (accueil) : la pochette avec son compte à rebours posé dessus.
struct UpcomingAlbumTile: View {
    let album: Album
    let moment: Date
    var size: CGFloat = Shelf.tile
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 7) {
                Artwork(url: album.coverURL, cornerRadius: Shelf.radius, symbol: "square.stack")
                    .frame(width: size, height: size)
                    .overlay(alignment: .bottomLeading) {
                        CountdownChip(target: moment)
                            .background(Capsule().fill(.black.opacity(0.55)))
                            .padding(8)
                    }
                    .zoomSource(.album(source: album.source, id: album.sourceId))
                VStack(alignment: .leading, spacing: 1) {
                    Text(album.shownTitle).font(Typo.tileTitle).foregroundStyle(Tone.primary).lineLimit(1)
                    Text([album.artistLine, ReleaseClock.dayLabel(moment)].joined(separator: " · "))
                        .font(Typo.tileSubtitle).foregroundStyle(Tone.secondary).lineLimit(1)
                }
            }
            .frame(width: size, alignment: .leading)
        }
        .buttonStyle(.pressable)
    }
}

/// Portrait circulaire d'artiste.
struct ArtistBubble: View {
    let name: String
    let pictureURL: String?
    var route: Route?
    var size: CGFloat = 110
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(spacing: 10) {
                Group {
                    if let route {
                        Artwork(url: pictureURL, cornerRadius: size / 2, symbol: "person.fill").zoomSource(route)
                    } else {
                        Artwork(url: pictureURL, cornerRadius: size / 2, symbol: "person.fill")
                    }
                }
                .frame(width: size, height: size)
                Text(name)
                    .font(Typo.tileTitle)
                    .foregroundStyle(Tone.primary)
                    .multilineTextAlignment(.center)
                    .lineLimit(2)
                    .frame(width: size)
            }
        }
        .buttonStyle(.pressable)
    }
}

/// Carte de radio thématique : image de la station, nom posé en bas.
struct RadioTile: View {
    let radio: RadioStation
    var size: CGFloat = Shelf.tile
    var isLoading = false
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            ZStack {
                RadioArt(radio: radio, size: size)
                    .clipShape(RoundedRectangle(cornerRadius: Shelf.radius, style: .continuous))
                if isLoading {
                    ProgressView()
                        .tint(.white)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .background(Color.black.opacity(0.35))
                        .clipShape(RoundedRectangle(cornerRadius: Shelf.radius, style: .continuous))
                }
            }
            .frame(width: size, height: size)
        }
        .buttonStyle(.pressable)
        .accessibilityLabel("Radio \(radio.title)")
    }
}

/// Des éléments côte à côte qui passent à la ligne quand ils ne tiennent plus (les actions de l'en-tête d'accueil).
struct FlowLayout: Layout {
    var spacing: CGFloat = 10

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width ?? .infinity
        var x: CGFloat = 0, y: CGFloat = 0, row: CGFloat = 0, widest: CGFloat = 0
        for view in subviews {
            let size = view.sizeThatFits(.unspecified)
            if x > 0 && x + size.width > width {
                x = 0
                y += row + spacing
                row = 0
            }
            x += size.width + spacing
            row = max(row, size.height)
            widest = max(widest, x - spacing)
        }
        return CGSize(width: widest, height: y + row)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var x = bounds.minX, y = bounds.minY, row: CGFloat = 0
        for view in subviews {
            let size = view.sizeThatFits(.unspecified)
            if x > bounds.minX && x + size.width > bounds.maxX {
                x = bounds.minX
                y += row + spacing
                row = 0
            }
            view.place(at: CGPoint(x: x, y: y), proposal: .unspecified)
            x += size.width + spacing
            row = max(row, size.height)
        }
    }
}

/// Titre de section ; quand il mène quelque part, il porte un chevron et se touche en entier (`actionLabel` : ce que dit
/// VoiceOver).
struct SectionHeader: View {
    let title: String
    var actionLabel: String?
    var action: (() -> Void)?

    var body: some View {
        if let action, let actionLabel {
            Button(action: action) {
                HStack(spacing: 5) {
                    label
                    Image(systemName: "chevron.right").font(.system(size: 15, weight: .bold)).foregroundStyle(Tone.tertiary)
                    Spacer(minLength: 0)
                }
                // Le doigt a 46 points de haut, sans décaler la rangée.
                .padding(.vertical, 10)
            }
            .buttonStyle(.pressable(scale: 0.98))
            .padding(.vertical, -10)
            .accessibilityHint(actionLabel)
        } else {
            label.frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private var label: some View {
        Text(title).font(Typo.title).foregroundStyle(Tone.primary).themeTitle(size: 22).lineLimit(1).minimumScaleFactor(0.8)
            .accessibilityAddTraits(.isHeader)
    }
}

/// Rangée horizontale défilante avec la marge de l'écran, qui s'arrête toujours au bord d'une vignette.
struct Carousel<Item: Identifiable, Content: View>: View {
    let items: [Item]
    var spacing: CGFloat = Shelf.gap
    @ViewBuilder var content: (Item) -> Content

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            LazyHStack(alignment: .top, spacing: spacing) {
                ForEach(items) { item in
                    content(item)
                }
            }
            .scrollTargetLayout()
            .padding(.horizontal, 20)
        }
        .scrollTargetBehavior(.viewAligned)
        .scrollClipDisabled()
    }
}

/// Message vide/erreur centré, sobre.
struct EmptyState: View {
    let systemImage: String
    let title: String
    var message: String?

    var body: some View {
        VStack(spacing: 10) {
            Image(systemName: systemImage)
                .font(.system(size: 34, weight: .light))
                .foregroundStyle(Tone.tertiary)
                .padding(.bottom, 4)
            Text(title).font(Typo.headline).foregroundStyle(Tone.primary)
            if let message {
                Text(message)
                    .font(Typo.rowSubtitle)
                    .foregroundStyle(Tone.secondary)
                    .multilineTextAlignment(.center)
            }
        }
        .frame(maxWidth: .infinity)
        .padding(.horizontal, 32)
        .padding(.vertical, 40)
    }
}
