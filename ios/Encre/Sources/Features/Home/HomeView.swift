import SwiftUI

struct HomeView: View {
    @StateObject private var viewModel = HomeViewModel()
    @EnvironmentObject private var player: PlayerManager
    @EnvironmentObject private var auth: AuthManager
    @Binding var path: NavigationPath
    @State private var startingRadioId: String?
    @State private var radioError: String?
    @State private var releases: [Release] = []
    @State private var soon: [Album] = []
    @State private var exclusives: [Track] = []
    @State private var clips: [ClipItem] = []
    @State private var clipLaunch: ClipLaunch?

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 34) {
                header.reveal(0)

                ConnectResumeBanner()

                if let hero = viewModel.heroTrack {
                    heroCard(hero).padding(.horizontal, 20).reveal(0)
                }

                if !viewModel.mixes.isEmpty {
                    section("Faits pour toi", index: 1) {
                        Carousel(items: viewModel.mixes) { mix in
                            MixTile(mix: mix) {
                                path.append(Route.mix(id: mix.id))
                            } onPlay: {
                                if let first = mix.tracks.first { player.play(first, context: mix.tracks, name: mix.title) }
                            }
                            .zoomSource(.mix(id: mix.id))
                        }
                    }
                }

                if !exclusives.isEmpty {
                    VStack(alignment: .leading, spacing: 14) {
                        SectionHeader(title: "Exclus", actionLabel: "Tout voir") { path.append(Route.exclusives) }
                            .padding(.horizontal, 20)
                        Carousel(items: exclusives) { track in
                            VStack(alignment: .leading, spacing: 6) {
                                TrackTile(track: track) { player.play(track, context: exclusives, name: "Exclus") }
                                ExclusiveTag(track: track).padding(.leading, 1)
                            }
                        }
                    }
                    .reveal(1)
                }

                if !clips.isEmpty {
                    VStack(alignment: .leading, spacing: 14) {
                        SectionHeader(title: "Clips", actionLabel: "Tout voir") { path.append(Route.clips) }
                            .padding(.horizontal, 20)
                        Carousel(items: clips) { item in
                            ClipTile(item: item) {
                                clipLaunch = ClipLaunch(tracks: clips.map(\.track), index: clips.firstIndex(of: item) ?? 0)
                            }
                        }
                    }
                    .reveal(1)
                }

                if !soon.isEmpty {
                    section("Bientôt", index: 1) {
                        Carousel(items: soon) { album in
                            if let moment = album.releaseMoment {
                                UpcomingAlbumTile(album: album, moment: moment) {
                                    path.append(Route.album(source: album.source, id: album.sourceId))
                                }
                            }
                        }
                    }
                }

                if !releases.isEmpty {
                    section("Nouvelles sorties", index: 1) {
                        ReleasesSection(releases: releases) { release in
                            path.append(Route.album(source: release.source, id: release.sourceId))
                        }
                    }
                }

                if !viewModel.playlists.isEmpty {
                    section("Tes playlists", index: 1) {
                        Carousel(items: viewModel.playlists) { playlist in
                            let route = Route.userPlaylist(id: playlist.id)
                            Button { path.append(route) } label: {
                                VStack(alignment: .leading, spacing: 8) {
                                    PlaylistCover(playlist: playlist)
                                        .frame(width: 150, height: 150)
                                        .zoomSource(route)
                                    Text(playlist.name).font(Typo.rowTitle).foregroundStyle(Tone.primary).lineLimit(1)
                                    Text(playlist.trackCountLabel).font(Typo.rowSubtitle).foregroundStyle(Tone.secondary).lineLimit(1)
                                }
                                .frame(width: 150, alignment: .leading)
                            }
                            .buttonStyle(.pressable)
                        }
                    }
                }

                if !viewModel.recentTracks.isEmpty {
                    section("Écouté récemment", index: 1) {
                        Carousel(items: viewModel.recentTracks) { track in
                            TrackTile(track: track) { player.play(track, context: viewModel.recentTracks, name: "Écoutés récemment") }
                        }
                    }
                }

                if !viewModel.radios.isEmpty {
                    section("Radios", index: 2) {
                        Carousel(items: viewModel.radios) { radio in
                            RadioTile(radio: radio, isLoading: startingRadioId == radio.id) { startRadio(radio) }
                        }
                    }
                }

                if let radioError {
                    Text(radioError).font(Typo.rowSubtitle).foregroundStyle(Tone.danger).padding(.horizontal, 20)
                }

                if !viewModel.artists.isEmpty {
                    section("Vos artistes", index: 3) {
                        Carousel(items: viewModel.artists, spacing: 18) { artist in
                            let route = Route.artist(source: artist.source, id: artist.artistSourceId)
                            ArtistBubble(name: artist.name, pictureURL: artist.coverURL, route: route) {
                                path.append(route)
                            }
                        }
                    }
                }

                if !viewModel.libraryTracks.isEmpty {
                    section("Vos titres", index: 4) {
                        LazyVStack(spacing: 2) {
                            ForEach(viewModel.libraryTracks) { track in
                                TrackRow(
                                    track: track,
                                    isCurrent: player.current?.id == track.id,
                                    isPlaying: player.isPlaying,
                                    onOpenArtist: track.artistSourceId.map { id in { path.append(Route.artist(source: track.artistRouteSource, id: id)) } },
                                    onOpenAlbum: track.albumSourceId.map { id in { path.append(Route.album(source: track.source, id: id)) } }
                                ) {
                                    player.play(track, context: viewModel.libraryTracks, name: "Bibliothèque")
                                }
                            }
                        }
                        .padding(.horizontal, 20)
                    }
                }

                if viewModel.recentTracks.isEmpty && viewModel.libraryTracks.isEmpty && !viewModel.isLoading {
                    EmptyState(
                        systemImage: "music.note",
                        title: "Rien à afficher pour l'instant",
                        message: "Lance une radio ou cherche un titre : ton historique et ta bibliothèque apparaîtront ici."
                    )
                }

                if let message = viewModel.errorMessage {
                    Text(message).font(Typo.rowSubtitle).foregroundStyle(Tone.danger).padding(.horizontal, 20)
                }
            }
            .padding(.top, 8)
            .padding(.bottom, 24)
        }
        .scrollIndicators(.hidden)
        .pageBackground()
        .navigationTitle("Écouter")
        .navigationBarTitleDisplayMode(.inline)
        .overlay {
            if viewModel.isLoading && viewModel.recentTracks.isEmpty && viewModel.libraryTracks.isEmpty {
                ProgressView().tint(.white)
            }
        }
        .task { await viewModel.load() }
        .task { await loadExtras() }
        .fullScreenCover(item: $clipLaunch) { launch in
            ClipPlayerView(tracks: launch.tracks, index: launch.index)
        }
        .refreshable {
            await viewModel.load()
            await loadExtras()
        }
    }

    private func loadExtras() async {
        async let fresh = try? APIClient.shared.releases()
        async let ahead = try? APIClient.shared.upcomingReleases()
        async let special = try? APIClient.shared.exclusives()
        async let clipsHome = try? APIClient.shared.clipsHome()
        releases = await fresh ?? releases
        soon = await ahead ?? soon
        exclusives = await special ?? exclusives
        // Tes titres en clip d'abord, puis les nouvelles sorties, puis ce qui tourne sur Sona.
        if let home = await clipsHome {
            for id in ["yours", "new", "trending"] {
                if let section = home.sections.first(where: { $0.id == id }), !section.items.isEmpty {
                    clips = Array(section.items.prefix(12))
                    break
                }
            }
        }
    }

    /// L'en-tête v3 de l'accueil (comme `accueilV3` sur Windows) : salut, grand titre selon l'heure, et les trois actions.
    private var header: some View {
        let hour = Calendar.current.component(.hour, from: Date())
        let title = hour >= 5 && hour < 12 ? "Ce matin." : hour >= 12 && hour < 18 ? "Cet après-midi." : "Ce soir."
        let name = auth.account.map { $0.displayName ?? $0.username }
        let hello = hour >= 5 && hour < 18 ? "Bonjour" : "Bonsoir"
        return VStack(alignment: .leading, spacing: 6) {
            Text(name.map { "\(hello), \($0)" } ?? hello)
                .font(Typo.rowSubtitle)
                .foregroundStyle(Tone.secondary)
            Text(title).v3Title(72)
                .padding(.bottom, 10)
            VStack(spacing: 10) {
                if let mix = viewModel.mixes.first, let first = mix.tracks.first {
                    V3Button(title: "Lecture", systemImage: "play.fill", solid: true) {
                        player.play(first, context: mix.tracks, name: mix.title)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                HStack(spacing: 10) {
                    V3Button(title: "Sessions", systemImage: "headphones", fills: true) { open("encre://party") }
                    V3Button(title: "Reconnaître", systemImage: "shazam.logo.fill", fills: true) { open("encre://shazam") }
                }
                V3Button(title: "Mode voiture", systemImage: "car.fill", fills: true) { open("encre://car") }
            }
        }
        .padding(.horizontal, 20)
    }

    private func open(_ link: String) {
        if let url = URL(string: link) { UIApplication.shared.open(url) }
    }

    private func section<Content: View>(_ title: String, index: Int, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            SectionHeader(title: title).padding(.horizontal, 20)
            content()
        }
        .reveal(index)
    }

    /// « Reprendre l'écoute » : la pochette en grand, fondue dans un voile
    /// sombre, titre et bouton lecture posés dessus.
    private func heroCard(_ track: Track) -> some View {
        Button {
            player.play(track, context: viewModel.recentTracks, name: "Écoutés récemment")
        } label: {
            ZStack(alignment: .bottomLeading) {
                Artwork(url: track.coverURL, cornerRadius: 10)
                    .frame(height: 300)
                LinearGradient(colors: [.clear, .black.opacity(0.85)], startPoint: .center, endPoint: .bottom)
                    .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                HStack(alignment: .bottom) {
                    VStack(alignment: .leading, spacing: 4) {
                        Text("REPRENDRE")
                            .font(Typo.caption)
                            .tracking(1.5)
                            .foregroundStyle(Tone.secondary)
                        Text(track.title)
                            .font(Typo.largeTitle)
                            .foregroundStyle(Tone.primary).themeTitle(size: 32)
                            .lineLimit(2)
                        Text(track.artist)
                            .font(Typo.body)
                            .foregroundStyle(Tone.secondary)
                            .lineLimit(1)
                    }
                    Spacer(minLength: 12)
                    Image(systemName: player.current?.id == track.id && player.isPlaying ? "pause.fill" : "play.fill")
                        .font(.system(size: 20, weight: .bold))
                        .foregroundStyle(.black)
                        .frame(width: 54, height: 54)
                        .background(Circle().fill(.white))
                        .contentTransition(.symbolEffect(.replace))
                }
                .padding(20)
            }
        }
        .buttonStyle(.pressable(scale: 0.97))
    }

    private func startRadio(_ radio: RadioStation) {
        guard startingRadioId == nil else { return }
        startingRadioId = radio.id
        radioError = nil
        let radioId = radio.id
        Task {
            do {
                try await player.playStation(name: radio.title) { try await APIClient.shared.radioTracks(id: radioId) }
            } catch {
                radioError = "« \(radio.title) » : \(error.localizedDescription)"
            }
            startingRadioId = nil
        }
    }
}
