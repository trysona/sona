import SwiftUI

/// Nouveautés : les playlists mises à jour, les classements, et ce qui vient de sortir.
struct NewView: View {
    @Binding var path: NavigationPath
    @ObservedObject private var store = DiscoverStore.shared
    @State private var releases: [Album] = []
    @State private var width: CGFloat = 353

    private struct Feature: Identifiable {
        let selection: Selection
        let overline: String
        let subtitle: String
        var id: String { selection.id }
    }

    private static let features = [
        Feature(selection: DiscoverCatalog.friday, overline: "Playlist mise à jour", subtitle: "Toutes les sorties, chaque vendredi"),
        Feature(selection: DiscoverCatalog.actuRap, overline: "Playlist mise à jour", subtitle: "Le rap français du moment"),
        Feature(selection: Selection(id: "3272614282", title: "Rapstars"), overline: "En ce moment", subtitle: "Les têtes d'affiche du rap"),
        Feature(selection: Selection(id: "1189520191", title: "Bleu Blanc Hits"), overline: "En ce moment", subtitle: "Les hits français"),
    ]

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: Shelf.spacing) {
                VStack(alignment: .leading, spacing: 14) {
                    PageHeader(title: "Nouveautés")
                    features
                }
                ShelfSection(title: "Les meilleurs titres") {
                    Carousel(items: DiscoverCatalog.charts) { ChartTile(chart: $0, path: $path) }
                }
                if let top = store.selection(DiscoverCatalog.topFrance.id) {
                    ShelfSection(title: "Titres du moment", more: { path.append(DiscoverCatalog.topFrance.route) }) {
                        SongPages(tracks: Array(top.tracks.prefix(24)), name: "Titres du moment", path: $path)
                    }
                }
                if let friday = store.selection(DiscoverCatalog.friday.id) {
                    ShelfSection(title: "Nouveautés de la semaine", more: { path.append(DiscoverCatalog.friday.route) }) {
                        AlbumRow(albums: friday.tracks.albums(limit: 24, onePerArtist: true), path: $path)
                    }
                }
                if !releases.isEmpty {
                    ShelfSection(title: "Chez tes artistes") { AlbumRow(albums: releases, path: $path) }
                }
                if let rap = store.selection(DiscoverCatalog.actuRap.id) {
                    ShelfSection(title: "Sorties récentes en rap", more: { path.append(DiscoverCatalog.actuRap.route) }) {
                        AlbumRow(albums: rap.tracks.albums(limit: 24, onePerArtist: true), path: $path)
                    }
                }
                ShelfSection(title: "Parcourir par genre") { GenreGrid(path: $path) }
            }
            .padding(.top, 4)
            .padding(.bottom, 32)
        }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = max(260, $0 - 2 * Shelf.margin) }
        .rootPage("Nouveautés")
        .task { await load() }
        .refreshable { await load(force: true) }
    }

    private var features: some View {
        Carousel(items: Self.features) { feature in
            let album = store.selection(feature.selection.id)
            WideCard(
                overline: feature.overline, title: feature.selection.title, subtitle: feature.subtitle,
                caption: Self.names(album), coverURL: album?.tracks.first?.coverURL ?? album?.coverURL, width: width
            ) { path.append(feature.selection.route) }
        }
    }

    private static func names(_ album: Album?) -> String {
        var seen = Set<String>()
        let names = (album?.tracks ?? []).map(\.artist).filter { seen.insert($0).inserted }.prefix(4)
        return names.isEmpty ? "" : "Avec " + names.joined(separator: ", ") + "…"
    }

    private func load(force: Bool = false) async {
        await withTaskGroup(of: Void.self) { group in
            for id in [DiscoverCatalog.topFrance.id] + Self.features.map({ $0.id }) {
                group.addTask { await DiscoverStore.shared.load(id, force: force) }
            }
        }
        if let fresh = try? await APIClient.shared.releases() { releases = fresh.map(\.asAlbum) }
    }
}

/// Les genres en tuiles de couleur (Nouveautés et Recherche).
struct GenreGrid: View {
    @Binding var path: NavigationPath
    private let columns = [GridItem(.flexible(), spacing: Shelf.gap), GridItem(.flexible(), spacing: Shelf.gap)]

    var body: some View {
        LazyVGrid(columns: columns, spacing: Shelf.gap) {
            ForEach(DiscoverCatalog.genres) { genre in
                Button { path.append(Route.genre(id: genre.id)) } label: {
                    // Figées : douze dessins animés à la fois videraient la batterie pour rien.
                    LivingArt(motif: genre.motif, colors: genre.colors, moves: false)
                        .overlay { LinearGradient(colors: [.clear, .black.opacity(0.35)], startPoint: .center, endPoint: .bottom) }
                        .overlay(alignment: .bottomLeading) {
                            Text(genre.title).font(.system(size: 16, weight: .semibold)).foregroundStyle(.white).lineLimit(1).padding(12)
                        }
                        .frame(height: 112)
                        .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                }
                .buttonStyle(.pressable)
                .accessibilityLabel(genre.title)
            }
        }
        .padding(.horizontal, Shelf.margin)
    }
}

/// Un genre : sa station, ses playlists, ses titres et ses albums du moment.
struct GenreView: View {
    let genre: DiscoverCatalog.Genre
    @Binding var path: NavigationPath
    @ObservedObject private var store = DiscoverStore.shared
    @ObservedObject private var launcher = StationLauncher.shared

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: Shelf.spacing) {
                stationCard
                ShelfSection(title: "Playlists") {
                    Carousel(items: genre.selections) { SelectionTile(selection: $0, path: $path) }
                }
                if let main = store.selection(genre.selections[0].id) {
                    ShelfSection(title: "Titres du moment", more: { path.append(genre.selections[0].route) }) {
                        SongPages(tracks: Array(main.tracks.prefix(24)), name: genre.title, path: $path)
                    }
                    ShelfSection(title: "Albums et singles") { AlbumRow(albums: main.tracks.albums(limit: 24, onePerArtist: true), path: $path) }
                }
            }
            .padding(.top, 8)
            .padding(.bottom, 32)
        }
        .scrollIndicators(.hidden)
        .pageBackground()
        .navigationTitle(genre.title)
        .navigationBarTitleDisplayMode(.large)
        .task { await store.load(genre.selections[0].id) }
    }

    private var stationCard: some View {
        Button { launcher.start(genre.station) } label: {
            LivingArt(motif: genre.motif, colors: genre.colors)
                .frame(height: 210)
                .overlay { LinearGradient(colors: [.clear, .black.opacity(0.45)], startPoint: .center, endPoint: .bottom) }
                .overlay(alignment: .bottomLeading) {
                    HStack(alignment: .bottom) {
                        VStack(alignment: .leading, spacing: 1) {
                            Text("Station de radio").font(.system(size: 14)).foregroundStyle(.white.opacity(0.85))
                            Text(genre.title).font(.system(size: 20, weight: .bold)).foregroundStyle(.white)
                        }
                        Spacer()
                        Image(systemName: "play.fill").font(.system(size: 17, weight: .bold)).foregroundStyle(.black)
                            .frame(width: 44, height: 44).background(Circle().fill(.white))
                    }
                    .padding(16)
                }
                .overlay(alignment: .topTrailing) { ArtMark(size: 20).padding(14) }
                .overlay { if launcher.loadingId == genre.station.id { LoadingVeil() } }
                .clipShape(RoundedRectangle(cornerRadius: Shelf.posterRadius, style: .continuous))
        }
        .buttonStyle(.pressable(scale: 0.98))
        .padding(.horizontal, Shelf.margin)
        .accessibilityLabel("Lancer la station \(genre.title)")
    }
}
