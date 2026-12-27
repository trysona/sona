import SwiftUI

/// Les mesures communes d'Accueil, Nouveautés et Radio.
enum Shelf {
    static let margin: CGFloat = 20
    static let gap: CGFloat = 12
    static let tile: CGFloat = 157
    static let radius: CGFloat = 9
    /// Grandes cartes (« Pour toi », « Tes playlists sur mesure »).
    static let poster = CGSize(width: 242, height: 322)
    static let posterRadius: CGFloat = 14
    static let spacing: CGFloat = 38
}

// MARK: - En-tête de page

private struct OpenAccountKey: EnvironmentKey {
    static let defaultValue: () -> Void = {}
}

extension EnvironmentValues {
    /// Ouvre le compte (amis, stats, appareils, réglages).
    var openAccount: () -> Void {
        get { self[OpenAccountKey.self] }
        set { self[OpenAccountKey.self] = newValue }
    }
}

/// La photo du compte, en haut à droite de chaque onglet.
struct AccountButton: View {
    var size: CGFloat = 36
    @EnvironmentObject private var auth: AuthManager
    @Environment(\.openAccount) private var openAccount

    var body: some View {
        Button(action: openAccount) {
            Group {
                if let url = auth.account?.avatarURL {
                    Artwork(url: url, cornerRadius: size / 2, symbol: "person.fill")
                } else {
                    ZStack {
                        Circle().fill(Tone.surfaceStrong)
                        Text(String((auth.account?.name ?? "S").prefix(1)).uppercased())
                            .font(.system(size: size * 0.42, weight: .semibold)).foregroundStyle(Tone.primary)
                    }
                }
            }
            .frame(width: size, height: size)
            .frame(minWidth: 44, minHeight: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.pressable(scale: 0.9))
        .accessibilityLabel("Compte, amis, stats et réglages")
    }
}

/// Le grand titre d'un onglet, avec la photo du compte sur la même ligne.
struct PageHeader: View {
    let title: String

    var body: some View {
        HStack(alignment: .center) {
            Text(title).font(Typo.page).foregroundStyle(Tone.primary).accessibilityAddTraits(.isHeader)
            Spacer(minLength: 12)
            AccountButton()
        }
        .padding(.horizontal, Shelf.margin)
    }
}

extension View {
    /// Une page d'onglet : sans barre en haut, le contenu se fond sous l'heure en défilant.
    func rootPage(_ title: String) -> some View {
        scrollIndicators(.hidden)
            .overlay(alignment: .top) { StatusShade() }
            .pageBackground()
            .navigationTitle(title)
            .toolbar(.hidden, for: .navigationBar)
            .modifier(CaptureScroll())
    }
}

/// Le haut de l'écran s'assombrit derrière l'heure et la batterie : ce qui défile dessous ne les brouille pas.
private struct StatusShade: View {
    var body: some View {
        Color.clear.frame(height: 0).frame(maxWidth: .infinity)
            .background(alignment: .bottom) {
                LinearGradient(stops: [.init(color: .black.opacity(0.92), location: 0), .init(color: .black.opacity(0.75), location: 0.55), .init(color: .clear, location: 1)],
                               startPoint: .top, endPoint: .bottom)
                    .frame(height: 96)
                    .offset(y: 10)
            }
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}

/// Captures de la CI : `-sonaScroll 900` descend dans la page (compilation Debug seulement).
private struct CaptureScroll: ViewModifier {
    #if DEBUG
    @State private var position = ScrollPosition(edge: .top)

    func body(content: Content) -> some View {
        if let y = CapturePreview.value("-sonaScroll").flatMap(Double.init) {
            content.scrollPosition($position).task {
                // Par étapes : les rangées ne se chargent qu'en approchant.
                try? await Task.sleep(for: .seconds(4))
                var at = 0.0
                while at < y {
                    at = min(y, at + 300)
                    withAnimation(.linear(duration: 0.3)) { position.scrollTo(y: at) }
                    try? await Task.sleep(for: .milliseconds(500))
                }
            }
        } else {
            content
        }
    }
    #else
    func body(content: Content) -> some View { content }
    #endif
}

// MARK: - Vignettes

/// Une vignette carrée : image ou dessin, titre, sous-titre.
struct ShelfTile<Cover: View>: View {
    let title: String
    var subtitle: String?
    var size: CGFloat = Shelf.tile
    @ViewBuilder var cover: Cover

    var body: some View {
        VStack(alignment: .leading, spacing: 7) {
            cover.frame(width: size, height: size)
                .clipShape(RoundedRectangle(cornerRadius: Shelf.radius, style: .continuous))
            VStack(alignment: .leading, spacing: 1) {
                Text(title).font(Typo.tileTitle).foregroundStyle(Tone.primary).lineLimit(1)
                if let subtitle { Text(subtitle).font(Typo.tileSubtitle).foregroundStyle(Tone.secondary).lineLimit(1) }
            }
        }
        .frame(width: size, alignment: .leading)
    }
}

/// Le petit logo Sona posé sur les visuels dessinés.
struct ArtMark: View {
    var size: CGFloat = 16
    var body: some View {
        SonaMark().fill(.white.opacity(0.92)).frame(width: size, height: size).accessibilityHidden(true)
    }
}

/// Une station : son dessin animé, ou la pochette de l'artiste.
struct StationTile: View {
    let station: Station
    @ObservedObject private var launcher = StationLauncher.shared

    var body: some View {
        Button { launcher.start(station) } label: {
            ShelfTile(title: station.title, subtitle: "Station de radio") {
                ZStack {
                    if let cover = station.coverURL {
                        ArtistStationArt(name: station.title, coverURL: cover, hexes: station.hexes)
                    } else {
                        LivingArt(motif: station.motif, colors: station.colors)
                    }
                    ArtMark().padding(11).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topTrailing)
                    if launcher.loadingId == station.id { LoadingVeil() }
                }
            }
        }
        .buttonStyle(.pressable)
        .accessibilityLabel("Station \(station.title)")
    }
}

struct LoadingVeil: View {
    var body: some View {
        ZStack {
            Color.black.opacity(0.4)
            ProgressView().tint(.white)
        }
    }
}

/// La pochette d'un artiste dans un rond, sur ses propres couleurs.
private struct ArtistStationArt: View {
    let name: String
    let coverURL: String
    let hexes: [UInt32]
    @State private var palette: [Color] = ArtworkPalette.fallback

    var body: some View {
        GeometryReader { proxy in
            let side = proxy.size.width
            ZStack {
                LinearGradient(colors: [palette[0], palette[3]], startPoint: .top, endPoint: .bottom)
                Artwork(url: coverURL, cornerRadius: side, symbol: "person.fill")
                    .frame(width: side * 0.68, height: side * 0.68)
                    .shadow(color: .black.opacity(0.35), radius: 14, y: 6)
            }
            .frame(width: side, height: side)
        }
        .task(id: coverURL) { palette = await ArtworkPalette.colors(for: coverURL) }
    }
}

/// Une sélection : sa pochette, chargée quand la vignette apparaît.
struct SelectionTile: View {
    let selection: Selection
    @Binding var path: NavigationPath
    @ObservedObject private var store = DiscoverStore.shared

    var body: some View {
        Button { path.append(selection.route) } label: {
            let album = store.selection(selection.id)
            ShelfTile(title: selection.title, subtitle: album?.trackCount.map { nb($0, "titre") } ?? "Playlist") {
                SelectionArt(title: selection.title, coverURL: album.flatMap(DiscoverCatalog.cover(of:))).zoomSource(selection.route)
            }
        }
        .buttonStyle(.pressable)
        .task { await store.load(selection.id) }
    }
}

/// Le visuel d'une sélection : la pochette d'un de ses titres, son nom posé dessus.
struct SelectionArt: View {
    let title: String
    let coverURL: String?
    var scale: CGFloat = 1

    var body: some View {
        Artwork(url: coverURL, cornerRadius: 0, symbol: "music.note.list")
            .overlay { LinearGradient(colors: [.black.opacity(0.62), .black.opacity(0.1), .black.opacity(0.35)], startPoint: .top, endPoint: .bottom) }
            .overlay(alignment: .topLeading) {
                Text(title).font(.system(size: 19 * scale, weight: .bold)).tracking(-0.4 * scale).foregroundStyle(.white)
                    .lineLimit(3).minimumScaleFactor(0.8).multilineTextAlignment(.leading).padding(11 * scale)
            }
            .overlay(alignment: .bottomTrailing) { ArtMark(size: 16 * scale).padding(11 * scale) }
    }
}

/// La pochette d'un classement, sur sa vignette comme sur sa page : bandes de couleur, son nom, et l'année en très grand
/// (« En ce moment » en petit). `scale` vaut 1 à la taille d'une vignette.
struct ChartArt: View {
    let chart: DiscoverCatalog.Chart
    var scale: CGFloat = 1

    @ViewBuilder
    private var footer: some View {
        if chart.footer.count > 4 {
            Text(chart.footer).font(.system(size: 20 * scale, weight: .medium)).opacity(0.8)
        } else {
            Text(chart.footer).font(.system(size: 50 * scale, weight: .semibold)).tracking(-2 * scale)
        }
    }

    var body: some View {
        ZStack(alignment: .topLeading) {
            LivingArt(motif: .stripes, colors: chart.colors)
            VStack(alignment: .leading, spacing: 0) {
                Text(chart.badge).font(.system(size: 16 * scale, weight: .semibold))
                Spacer(minLength: 0)
                Text(chart.name).font(.system(size: 20 * scale, weight: .bold))
                footer
            }
            .lineLimit(1).minimumScaleFactor(0.6)
            .foregroundStyle(.white)
            .padding(10 * scale)
            ArtMark(size: 16 * scale).padding(11 * scale).frame(maxWidth: .infinity, alignment: .trailing)
        }
    }
}

/// Plein cadre en haut de la page d'un classement ou d'une sélection : les bandes du classement en mouvement, ou les
/// pochettes des titres qui se fondent l'une dans l'autre (la première est celle de la vignette).
struct SelectionBackdrop: View {
    let id: String
    let album: Album

    var body: some View {
        if let chart = DiscoverCatalog.chart(id) {
            LivingArt(motif: .stripes, colors: chart.colors)
        } else {
            CoverSlides(urls: covers).livingImage()
                .overlay { Color.black.opacity(0.18) }
        }
    }

    private var covers: [String] {
        var seen = Set<String>()
        let all = [album.coverURL].compactMap { $0 } + album.tracks.prefix(16).compactMap(\.coverURL)
        return Array(all.filter { seen.insert($0).inserted }.prefix(6))
    }
}

/// Des pochettes en fondu enchaîné, toutes les six secondes. Arrêtées hors de l'écran, en arrière-plan, en économie
/// d'énergie et avec « Réduire les animations ».
struct CoverSlides: View {
    let urls: [String]
    @State private var index = 0
    @State private var previous = 0
    @State private var visible = true
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        ZStack {
            // La suivante est déjà là, transparente : son image arrive avant le fondu.
            ForEach(shown, id: \.self) { rank in
                Artwork(url: urls[rank], cornerRadius: 0)
                    .opacity(rank == index || rank == previous ? 1 : 0)
                    .zIndex(rank == index ? 2 : rank == previous ? 1 : 0)
            }
            if urls.isEmpty { Artwork(url: nil, cornerRadius: 0, symbol: "music.note.list") }
        }
        .onScrollVisibilityChange(threshold: 0.05) { visible = $0 }
        .task(id: urls) {
            guard urls.count > 1, !reduceMotion else { return }
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(4))
                guard !Task.isCancelled else { return }
                guard visible, UIApplication.shared.applicationState == .active, !ArtClock.shared.paused, !ProcessInfo.processInfo.isLowPowerModeEnabled else { continue }
                previous = index
                withAnimation(.easeInOut(duration: 1.6)) { index = (index + 1) % urls.count }
                // Fondu fini : l'ancienne s'efface dessous, sans se voir.
                try? await Task.sleep(for: .seconds(1.8))
                previous = index
            }
        }
        .accessibilityHidden(true)
    }

    private var shown: [Int] {
        guard !urls.isEmpty else { return [] }
        return Array(Set([previous % urls.count, index % urls.count, (index + 1) % urls.count])).sorted()
    }
}

/// Le nom d'un classement écrit en très grand sur ses bandes, à la place d'un titre ordinaire.
struct ChartTitle: View {
    let chart: DiscoverCatalog.Chart

    var body: some View {
        VStack(spacing: 0) {
            Text(chart.badge).font(.system(size: 22, weight: .semibold)).opacity(0.9)
            Text(chart.name).font(.system(size: 60, weight: .heavy)).tracking(-2.4)
            if chart.footer.count > 4 {
                Text(chart.footer).font(.system(size: 26, weight: .medium)).opacity(0.85)
            } else {
                Text(chart.footer).font(.system(size: 100, weight: .black)).tracking(-6).padding(.vertical, -14)
            }
        }
        .lineLimit(1).minimumScaleFactor(0.5)
        .foregroundStyle(.white)
        .shadow(color: .black.opacity(0.28), radius: 16)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
    }
}

/// Un visuel plein cadre sous la barre d'état, comme la pochette d'un album : il s'étire quand on tire vers le bas,
/// défile plus lentement que la page et se fond dans le noir. `title` est posé en bas.
struct ImmersiveHero<Media: View, Title: View>: View {
    @ViewBuilder var media: Media
    @ViewBuilder var title: Title

    var body: some View {
        Color.clear.aspectRatio(1 / 1.22, contentMode: .fit).overlay {
            GeometryReader { proxy in
                let minY = proxy.frame(in: .scrollView).minY
                let shift = minY > 0 ? 0 : -minY * 0.4
                let tall = proxy.size.height + max(0, minY)
                let end = max(0.2, (tall - shift) / tall)
                ZStack(alignment: .bottom) {
                    media
                        .frame(width: proxy.size.width, height: tall)
                        .clipped()
                        .mask {
                            LinearGradient(stops: [.init(color: .black, location: 0), .init(color: .black, location: 0.6 * end), .init(color: .clear, location: end)],
                                           startPoint: .top, endPoint: .bottom)
                        }
                        .overlay(alignment: .top) {
                            LinearGradient(colors: [.black.opacity(0.4), .clear], startPoint: .top, endPoint: .bottom).frame(height: 150)
                        }
                        .opacity(max(0.3, 1 - Double(-minY / (proxy.size.height * 0.9))))
                        .offset(y: minY > 0 ? -minY : shift)
                    title.frame(maxWidth: .infinity).padding(.horizontal, 24).padding(.bottom, 8)
                }
                .clipped()
            }
        }
    }
}

/// Un classement : bandes lumineuses, nom et année en grand.
struct ChartTile: View {
    let chart: DiscoverCatalog.Chart
    @Binding var path: NavigationPath

    var body: some View {
        Button { path.append(chart.selection.route) } label: {
            ShelfTile(title: chart.selection.title, subtitle: chart.badge == "Top 100" ? "Classement" : "Playlist") {
                ChartArt(chart: chart)
                .zoomSource(chart.selection.route)
            }
        }
        .buttonStyle(.pressable)
    }
}

// MARK: - Rangées

/// Un titre de section et sa rangée.
struct ShelfSection<Content: View>: View {
    let title: String
    var more: (() -> Void)?
    @ViewBuilder var content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            SectionHeader(title: title, actionLabel: more == nil ? nil : "Tout voir", action: more).padding(.horizontal, Shelf.margin)
            content
        }
    }
}

/// « Plus de contenu similaire à » : la pochette de départ, puis son nom.
struct SimilarHeader: View {
    let album: Album
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 12) {
                Artwork(url: album.coverURL, cornerRadius: 5).frame(width: 40, height: 40)
                VStack(alignment: .leading, spacing: 0) {
                    Text("Dans le même genre que").font(.system(size: 14)).foregroundStyle(Tone.secondary)
                    HStack(spacing: 5) {
                        Text(album.shownTitle).font(Typo.title).foregroundStyle(Tone.primary).lineLimit(1)
                        Image(systemName: "chevron.right").font(.system(size: 15, weight: .bold)).foregroundStyle(Tone.tertiary)
                    }
                }
                Spacer(minLength: 0)
            }
            .padding(.vertical, 6)
        }
        .buttonStyle(.pressable(scale: 0.98))
        .padding(.vertical, -6)
        .padding(.horizontal, Shelf.margin)
    }
}

/// Une rangée d'albums chargée quand on s'en approche ; elle disparaît si rien ne vient.
struct AlbumShelf<Header: View>: View {
    let id: String
    @Binding var path: NavigationPath
    let load: () async -> [Album]
    @ViewBuilder var header: Header
    @State private var albums: [Album]?

    var body: some View {
        if albums?.isEmpty != true {
            VStack(alignment: .leading, spacing: 12) {
                header
                if let albums {
                    AlbumRow(albums: albums, path: $path).transition(.opacity)
                } else {
                    ShelfSkeleton()
                }
            }
            .task(id: id) {
                guard albums == nil else { return }
                let found = await load()
                guard !Task.isCancelled else { return }
                withAnimation(.easeOut(duration: 0.25)) { albums = found }
            }
        }
    }
}

struct AlbumRow: View {
    let albums: [Album]
    @Binding var path: NavigationPath

    var body: some View {
        Carousel(items: albums) { album in
            AlbumTile(album: album) { path.append(Route.album(source: album.source, id: album.sourceId)) }
        }
    }
}

/// Les cases grises d'une rangée qui arrive.
struct ShelfSkeleton: View {
    var body: some View {
        HStack(spacing: Shelf.gap) {
            ForEach(0..<3, id: \.self) { _ in
                VStack(alignment: .leading, spacing: 7) {
                    RoundedRectangle(cornerRadius: Shelf.radius, style: .continuous).fill(Tone.surface).frame(width: Shelf.tile, height: Shelf.tile)
                    Capsule().fill(Tone.surface).frame(width: 96, height: 10)
                    Capsule().fill(Tone.surface).frame(width: 64, height: 10)
                }
            }
        }
        .padding(.leading, Shelf.margin)
        .frame(maxWidth: .infinity, alignment: .leading)
        .clipped()
        .accessibilityHidden(true)
    }
}

/// Les titres d'une sélection, quatre par quatre, à faire glisser de côté.
struct SongPages: View {
    let tracks: [Track]
    let name: String
    @Binding var path: NavigationPath
    @EnvironmentObject private var player: PlayerManager
    @State private var width: CGFloat = 326

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            LazyHGrid(rows: Array(repeating: GridItem(.fixed(55), spacing: 0), count: 4), spacing: Shelf.gap) {
                ForEach(tracks) { track in
                    TrackRow(
                        track: track,
                        isCurrent: player.current?.id == track.id,
                        isPlaying: player.isPlaying,
                        onOpenArtist: track.artistSourceId.map { id in { path.append(Route.artist(source: track.artistRouteSource, id: id)) } },
                        onOpenAlbum: track.albumSourceId.map { id in { path.append(Route.album(source: track.source, id: id)) } }
                    ) {
                        player.play(track, context: tracks, name: name)
                    }
                    .frame(width: width)
                    .overlay(alignment: .bottom) { Rectangle().fill(Color.white.opacity(0.14)).frame(height: 0.5).padding(.leading, 60) }
                }
            }
            .scrollTargetLayout()
            .padding(.horizontal, Shelf.margin)
        }
        .scrollTargetBehavior(.viewAligned)
        .scrollClipDisabled()
        // Glisser vers la gauche montre les titres suivants : « Lire ensuite » reste dans le menu de la ligne.
        .environment(\.rowSwipes, false)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = max(260, $0 - 67) }
    }
}
