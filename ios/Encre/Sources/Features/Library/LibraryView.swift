import SwiftUI

/// La bibliothèque, à la manière d'Apple Music : tes épinglés en haut, les rubriques en liste, puis les ajouts
/// récents. Chaque rubrique s'ouvre dans sa propre page (`LibraryListView`).
struct LibraryView: View {
    @StateObject private var model = LibraryHomeModel()
    @ObservedObject private var pins = PinStore.shared
    @Binding var path: NavigationPath
    @State private var showingNewPlaylist = false
    @State private var showingImport = false

    private let sections: [(title: String, icon: String, route: Route)] = [
        ("Playlists", "music.note.list", .libraryList(kind: LibraryKind.playlists.rawValue)),
        ("Artistes", "music.mic", .libraryList(kind: LibraryKind.artists.rawValue)),
        ("Albums", "square.stack", .libraryList(kind: LibraryKind.albums.rawValue)),
        ("Morceaux", "music.note", .libraryList(kind: LibraryKind.tracks.rawValue)),
        ("Clips", "play.rectangle", .clips),
        ("Téléchargements", "arrow.down.circle", .downloads),
    ]

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 26) {
                if !pins.pins.isEmpty { pinnedGrid }
                sectionList
                if !model.recent.isEmpty { recentGrid }
                if let message = model.errorMessage {
                    Text(message).font(Typo.rowSubtitle).foregroundStyle(Tone.danger).padding(.horizontal, 20)
                }
            }
            .padding(.top, 8)
            .padding(.bottom, 24)
            .animation(Motion.smooth, value: pins.pins)
            .animation(Motion.smooth, value: model.recent.count)
        }
        .scrollIndicators(.hidden)
        .pageBackground()
        .navigationTitle("Bibliothèque")
        .navigationBarTitleDisplayMode(.large)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Menu {
                    Button { showingNewPlaylist = true } label: { Label("Nouvelle playlist", systemImage: "plus") }
                    Button { showingImport = true } label: { Label("Importer une playlist", systemImage: "square.and.arrow.down") }
                } label: {
                    Image(systemName: "ellipsis")
                }
                .accessibilityLabel("Plus")
            }
            ToolbarItem(placement: .topBarTrailing) { AccountButton(size: 32) }.sharedBackgroundVisibility(.hidden)
        }
        .task { await model.load() }
        .refreshable { await model.load() }
        .sheet(isPresented: $showingNewPlaylist) {
            NewPlaylistSheet { playlist in
                model.insert(playlist)
                path.append(Route.userPlaylist(id: playlist.id))
            }
        }
        .sheet(isPresented: $showingImport) {
            ImportPlaylistSheet { playlist in
                model.insert(playlist)
                path.append(Route.userPlaylist(id: playlist.id))
            }
        }
    }

    // MARK: - Épinglés

    private var pinnedGrid: some View {
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 14), count: 3), spacing: 18) {
            ForEach(pins.pins) { pin in
                Button { path.append(pin.route) } label: {
                    VStack(spacing: 8) {
                        pinCover(pin)
                            .aspectRatio(1, contentMode: .fit)
                        Text(pin.title)
                            .font(Typo.tileTitle)
                            .foregroundStyle(Tone.primary)
                            .lineLimit(1)
                    }
                }
                .buttonStyle(.pressable)
                .contextMenu { PinButton(pin: pin) }
            }
        }
        .padding(.horizontal, 20)
    }

    @ViewBuilder
    private func pinCover(_ pin: Pin) -> some View {
        if pin.kind == "playlist", let playlist = model.playlists.first(where: { String($0.id) == pin.itemId }) {
            PlaylistCover(playlist: playlist)
        } else if pin.kind == "artist" {
            Artwork(url: pin.cover, cornerRadius: 200, symbol: "person.fill")
        } else {
            Artwork(url: pin.cover, cornerRadius: 10, symbol: pin.kind == "playlist" ? "music.note.list" : "square.stack")
        }
    }

    // MARK: - Rubriques

    private var sectionList: some View {
        VStack(spacing: 0) {
            ForEach(Array(sections.enumerated()), id: \.offset) { index, section in
                Button { path.append(section.route) } label: {
                    HStack(spacing: 16) {
                        Image(systemName: section.icon)
                            .font(.system(size: 22, weight: .regular))
                            .foregroundStyle(Tone.primary)
                            .frame(width: 30)
                        Text(section.title).font(.system(size: 20)).foregroundStyle(Tone.primary)
                        Spacer()
                        Image(systemName: "chevron.right")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(Tone.tertiary)
                    }
                    .padding(.vertical, 14)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.pressable(scale: 0.98))
                if index < sections.count - 1 {
                    Divider().overlay(Color.white.opacity(0.12)).padding(.leading, 46)
                }
            }
        }
        .padding(.horizontal, 20)
    }

    // MARK: - Ajouts récents

    private var recentGrid: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Ajouts récents").font(Typo.title).foregroundStyle(Tone.primary)
                .padding(.horizontal, 20)
            LazyVGrid(columns: [GridItem(.flexible(), spacing: 16), GridItem(.flexible(), spacing: 16)], spacing: 22) {
                ForEach(model.recent) { tile in
                    Button { path.append(tile.pin.route) } label: {
                        VStack(alignment: .leading, spacing: 8) {
                            Group {
                                if let playlist = tile.playlist {
                                    PlaylistCover(playlist: playlist)
                                } else {
                                    Artwork(url: tile.pin.cover, cornerRadius: 10, symbol: "square.stack")
                                }
                            }
                            .aspectRatio(1, contentMode: .fit)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(tile.pin.title).font(Typo.rowTitle).foregroundStyle(Tone.primary).lineLimit(1)
                                if let subtitle = tile.pin.subtitle {
                                    Text(subtitle).font(Typo.rowSubtitle).foregroundStyle(Tone.secondary).lineLimit(1)
                                }
                            }
                        }
                    }
                    .buttonStyle(.pressable)
                    .contextMenu { PinButton(pin: tile.pin) }
                }
            }
            .padding(.horizontal, 20)
        }
    }
}

/// Ce que montre la page d'accueil de la bibliothèque : playlists et albums, du plus récent au plus ancien.
@MainActor
final class LibraryHomeModel: ObservableObject {
    struct Tile: Identifiable {
        let pin: Pin
        let playlist: UserPlaylist?
        let date: String
        var id: String { pin.id }
    }

    @Published private(set) var playlists: [UserPlaylist] = []
    @Published private(set) var albums: [LibraryItem] = []
    @Published var errorMessage: String?

    /// Dates ISO du serveur : l'ordre alphabétique est l'ordre chronologique.
    var recent: [Tile] {
        let fromPlaylists = playlists.map { Tile(pin: Pin(playlist: $0), playlist: $0, date: $0.updatedAt) }
        let fromAlbums = albums.filter { $0.kind == "album" }.map { Tile(pin: Pin(item: $0), playlist: nil, date: $0.addedAt) }
        return Array((fromPlaylists + fromAlbums).sorted { $0.date > $1.date }.prefix(12))
    }

    func load() async {
        async let fetchedPlaylists = try? await APIClient.shared.playlists()
        async let fetchedAlbums = try? await APIClient.shared.library(kind: LibraryKind.albums.rawValue, limit: 30)
        let loadedPlaylists = await fetchedPlaylists
        let loadedAlbums = await fetchedAlbums
        if let loadedPlaylists { playlists = loadedPlaylists }
        if let loadedAlbums { albums = loadedAlbums.items }
        errorMessage = loadedPlaylists == nil && loadedAlbums == nil && playlists.isEmpty && albums.isEmpty
            ? "Impossible de charger la bibliothèque." : nil
    }

    func insert(_ playlist: UserPlaylist) {
        playlists.removeAll { $0.id == playlist.id }
        playlists.insert(playlist, at: 0)
    }
}
