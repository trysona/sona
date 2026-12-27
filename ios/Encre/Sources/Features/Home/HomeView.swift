import SwiftUI

/// Accueil : les grandes cartes « Pour toi », puis les rangées tirées de tes écoutes.
struct HomeView: View {
    @StateObject private var viewModel = HomeViewModel()
    @EnvironmentObject private var player: PlayerManager
    @Binding var path: NavigationPath
    @State private var releases: [Album] = []
    @State private var soon: [Album] = []
    @State private var clips: [ClipItem] = []
    @State private var clipLaunch: ClipLaunch?
    @State private var year: SonadumpInfo?
    @State private var recap: RecapLaunch?
    @State private var mood = DiscoverCatalog.mood(at: Date())

    /// Tes deux artistes du moment (la radio d'artiste vient de Deezer).
    private var fans: [ArtistSummary] { Array(viewModel.artists.filter { $0.source == "deezer" }.prefix(3)) }

    private var yourStations: [Station] {
        var list: [Station] = [DiscoverCatalog.mine, DiscoverCatalog.discovery]
        for artist in viewModel.artists.prefix(8) where artist.source == "deezer" { list.append(Station(artist: artist)) }
        return list
    }

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: Shelf.spacing) {
                VStack(alignment: .leading, spacing: 14) {
                    PageHeader(title: "Accueil")
                    ConnectResumeBanner()
                    forYou
                }
                if let message = viewModel.errorMessage {
                    Text(message).font(Typo.rowSubtitle).foregroundStyle(Tone.danger).padding(.horizontal, Shelf.margin)
                }
                yours
                stations
                more
            }
            .padding(.top, 4)
            .padding(.bottom, 32)
        }
        .rootPage("Accueil")
        .task { await viewModel.load() }
        .task { await loadExtras() }
        .onAppear { mood = DiscoverCatalog.mood(at: Date()) }
        .fullScreenCover(item: $clipLaunch) { launch in ClipPlayerView(tracks: launch.tracks, index: launch.index) }
        .fullScreenCover(item: $recap) { launch in RecapView(period: launch.period, offset: launch.offset) }
        .refreshable {
            await viewModel.load()
            await loadExtras()
        }
    }

    // MARK: - Pour toi

    private var forYou: some View {
        VStack(alignment: .leading, spacing: 12) {
            SectionHeader(title: "Pour toi").padding(.horizontal, Shelf.margin)
            PosterShelf {
                if let album = viewModel.recentAlbums.first { AlbumPoster(overline: "Écouter à nouveau", album: album, path: $path) }
                StationPoster(station: DiscoverCatalog.discovery)
                StationPoster(overline: "Humeur du moment", station: mood)
                if let release = releases.first { AlbumPoster(overline: "Nouveauté", album: release, path: $path) }
                StationPoster(station: DiscoverCatalog.mine)
                if viewModel.recentAlbums.count > 1 { AlbumPoster(overline: "Écouter à nouveau", album: viewModel.recentAlbums[1], path: $path) }
            }
        }
    }

    // MARK: - Tes écoutes

    @ViewBuilder
    private var yours: some View {
        if !viewModel.recentAlbums.isEmpty {
            ShelfSection(title: "Écoutés récemment", more: { path.append(Route.recentPlays) }) {
                AlbumRow(albums: viewModel.recentAlbums, path: $path)
            }
        }
        if !releases.isEmpty {
            ShelfSection(title: "Nouveautés de tes artistes") { AlbumRow(albums: releases, path: $path) }
        }
        ExclusivesShowcase(path: $path)
        AlbumShelf(id: "forgotten", path: $path) {
            ((try? await APIClient.shared.smartPlaylist("forgotten")) ?? []).albums()
        } header: {
            SectionHeader(title: "À réécouter", actionLabel: "Tes titres oubliés") { path.append(Route.smart(id: "forgotten", title: "Oubliés")) }
                .padding(.horizontal, Shelf.margin)
        }
        if let artist = fans.first { fanShelf(artist) }
    }

    /// Les albums que passe la radio de l'artiste, sans les siens.
    private func fanShelf(_ artist: ArtistSummary) -> some View {
        AlbumShelf(id: "fans-\(artist.id)", path: $path) {
            let tracks = (try? await APIClient.shared.artistRadio(source: artist.source, id: artist.artistSourceId)) ?? []
            return tracks.filter { $0.artistSourceId != artist.artistSourceId }.albums()
        } header: {
            SectionHeader(title: "Les fans de \(artist.name) écoutent", actionLabel: "Voir l'artiste") {
                path.append(Route.artist(source: artist.source, id: artist.artistSourceId))
            }
            .padding(.horizontal, Shelf.margin)
        }
        .id(artist.id)
    }

    // MARK: - Stations et sur mesure

    @ViewBuilder
    private var stations: some View {
        ShelfSection(title: "Tes stations") {
            Carousel(items: yourStations) { station in StationTile(station: station) }
        }
        if let album = viewModel.recentAlbums.first, let seed = viewModel.seed(for: album) {
            AlbumShelf(id: "similar-\(album.id)", path: $path) {
                let tracks = (try? await APIClient.shared.djRadio(seed: seed, exclude: [seed.sourceId])) ?? []
                return tracks.albums(without: [album.id])
            } header: {
                SimilarHeader(album: album) { path.append(Route.album(source: album.source, id: album.sourceId)) }
            }
            .id(album.id)
        }
        ShelfSection(title: "Selon ton humeur") {
            Carousel(items: DiscoverCatalog.moods) { StationTile(station: $0) }
        }
        if !viewModel.mixes.isEmpty {
            ShelfSection(title: "Tes playlists sur mesure") {
                Carousel(items: viewModel.mixes) { mix in
                    MixPoster(mix: mix) { path.append(Route.mix(id: mix.id)) }.zoomSource(.mix(id: mix.id))
                }
            }
        }
        if !viewModel.playlists.isEmpty {
            ShelfSection(title: "Tes playlists", more: { path.append(Route.libraryList(kind: LibraryKind.playlists.rawValue)) }) {
                Carousel(items: viewModel.playlists) { playlist in
                    let route = Route.userPlaylist(id: playlist.id)
                    Button { path.append(route) } label: {
                        ShelfTile(title: playlist.name, subtitle: playlist.trackCountLabel) { PlaylistCover(playlist: playlist).zoomSource(route) }
                    }
                    .buttonStyle(.pressable)
                }
            }
        }
        yearCard
    }

    @ViewBuilder
    private var yearCard: some View {
        if let year, year.available {
            YearCard(heading: "Ton année", year: String(year.year), caption: "Tes titres, tes artistes et tes minutes : ton bilan est prêt.") {
                recap = RecapLaunch(period: "year", offset: year.offset)
            }
        } else {
            YearCard(heading: "Le meilleur de l'année", year: DiscoverCatalog.bestOfYear.year, caption: DiscoverCatalog.bestOfYear.selection.title) {
                path.append(DiscoverCatalog.bestOfYear.selection.route)
            }
        }
    }

    // MARK: - La suite

    @ViewBuilder
    private var more: some View {
        if fans.count > 1 { fanShelf(fans[1]) }
        if !clips.isEmpty {
            ShelfSection(title: "Clips", more: { path.append(Route.clips) }) {
                Carousel(items: clips) { item in
                    ClipTile(item: item) { clipLaunch = ClipLaunch(tracks: clips.map(\.track), index: clips.firstIndex(of: item) ?? 0) }
                }
            }
        }
        if !soon.isEmpty {
            ShelfSection(title: "Bientôt") {
                Carousel(items: soon) { album in
                    if let moment = album.releaseMoment {
                        UpcomingAlbumTile(album: album, moment: moment) { path.append(Route.album(source: album.source, id: album.sourceId)) }
                    }
                }
            }
        }
        genreShelf("rapfr")
        if fans.count > 2 { fanShelf(fans[2]) }
        genreShelf("sport", title: "S'entraîner")
        genreShelf("fete", title: "Faire la fête")
        if !viewModel.artists.isEmpty {
            ShelfSection(title: "Tes artistes", more: { path.append(Route.libraryList(kind: LibraryKind.artists.rawValue)) }) {
                Carousel(items: viewModel.artists, spacing: 18) { artist in
                    let route = Route.artist(source: artist.source, id: artist.artistSourceId)
                    ArtistBubble(name: artist.name, pictureURL: artist.coverURL, route: route) { path.append(route) }
                }
            }
        }
        if !viewModel.libraryTracks.isEmpty {
            ShelfSection(title: "Tes titres", more: { path.append(Route.libraryList(kind: LibraryKind.tracks.rawValue)) }) {
                SongPages(tracks: viewModel.libraryTracks, name: "Bibliothèque", path: $path)
            }
        }
    }

    @ViewBuilder
    private func genreShelf(_ id: String, title: String? = nil) -> some View {
        if let genre = DiscoverCatalog.genre(id) {
            ShelfSection(title: title ?? genre.title, more: { path.append(Route.genre(id: id)) }) {
                Carousel(items: genre.selections) { SelectionTile(selection: $0, path: $path) }
            }
        }
    }

    private func loadExtras() async {
        async let fresh = try? APIClient.shared.releases()
        async let ahead = try? APIClient.shared.upcomingReleases()
        async let special: Void? = try? ExclusivesStore.shared.load()
        async let clipsHome = try? APIClient.shared.clipsHome()
        async let dump = try? APIClient.shared.sonadumpInfo()
        if let fresh = await fresh { releases = fresh.map(\.asAlbum) }
        soon = await ahead ?? soon
        _ = await special
        // Tes titres en clip d'abord, puis les nouvelles sorties, puis ce qui tourne sur Sona.
        if let home = await clipsHome {
            for id in ["yours", "new", "trending"] {
                if let section = home.sections.first(where: { $0.id == id }), !section.items.isEmpty {
                    clips = Array(section.items.prefix(12))
                    break
                }
            }
        }
        year = await dump ?? year
    }
}
