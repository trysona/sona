import SwiftUI
import UniformTypeIdentifiers
import PhotosUI

// MARK: - Pastille

/// « EXCLU · 2019 » / « INÉDIT · 2019 », et « LOSSLESS » quand le meilleur
/// fichier est sans perte : sur les lignes de titres, le lecteur et les fiches.
struct ExclusiveTag: View {
    let track: Track
    var compact = true

    var body: some View {
        if track.isExclusive, !track.isAlbumTrack, track.tag != nil || track.lossless == true {
            HStack(spacing: 4) {
                if let tag = track.tag {
                    pill(([tag.uppercased(), track.year].compactMap { $0 }).joined(separator: " · "),
                         fill: Tone.surfaceStrong, text: Tone.primary)
                }
                if track.lossless == true {
                    pill("LOSSLESS", fill: Color(red: 1, green: 0.78, blue: 0.3).opacity(0.18),
                         text: Color(red: 0.94, green: 0.72, blue: 0.29))
                }
            }
        }
    }

    private func pill(_ text: String, fill: Color, text color: Color) -> some View {
        Text(text)
            .font(.system(size: compact ? 9.5 : 11, weight: .bold))
            .tracking(0.4)
            .foregroundStyle(color)
            .padding(.horizontal, 6)
            .padding(.vertical, 2.5)
            .background(Capsule().fill(fill))
            .fixedSize()
    }
}

// MARK: - Exclus rangés par artiste

/// Les exclus d'un même artiste. Un artiste à identités (FEMTOGO…) s'affiche « FEMTO (archives) » avec le sceau SPK.
struct ExclusiveArtistGroup: Identifiable, Hashable {
    let id: String
    let source: String?
    let artistId: String?
    let name: String
    let isArchive: Bool
    let tracks: [Track]

    var label: String { isArchive ? archiveArtistName : name }
    /// PNL, Ademo et N.O.S partagent une seule carte, et leur page à eux (`PnlView`).
    var isPnl: Bool { id == "pnl" }

    static func groups(from tracks: [Track]) -> [ExclusiveArtistGroup] {
        var order: [String] = []
        var buckets: [String: [Track]] = [:]
        for track in tracks {
            let key: String = Pnl.member(track.artist) != nil ? "pnl" : track.artistSourceId.map { "\(track.artistRouteSource):\($0)" } ?? "n:\(track.artist.folded)"
            if buckets[key] == nil { order.append(key) }
            buckets[key, default: []].append(track)
        }
        return order.compactMap { key in
            guard let list = buckets[key], let first = list.first else { return nil }
            // Le nom le plus fréquent : chez un artiste à identités, chaque titre porte le nom de son identité.
            var counts: [String: Int] = [:]
            for track in list { counts[track.artist, default: 0] += 1 }
            let name = counts.max { $0.value < $1.value }?.key ?? first.artist
            let sorted = list.sorted {
                let left = ($0.persona ?? "", $0.album ?? "", $0.trackNumber ?? 0, $0.title)
                let right = ($1.persona ?? "", $1.album ?? "", $1.trackNumber ?? 0, $1.title)
                return left < right
            }
            return ExclusiveArtistGroup(
                id: key, source: first.artistSourceId == nil ? nil : first.artistRouteSource, artistId: first.artistSourceId,
                name: key == "pnl" ? "PNL" : name, isArchive: key != "pnl" && list.contains { $0.persona != nil }, tracks: sorted
            )
        }
    }
}

extension ExclusiveArtistGroup {
    /// Sa page. Un artiste d'une plateforme (archives comprises) a sa vraie page, celle qu'on ouvre aussi depuis un
    /// titre ; les autres n'existent que dans les exclus et ont la leur.
    var route: Route {
        if !isPnl, let source, let artistId { return .artist(source: source, id: artistId) }
        return .exclusiveArtist(key: id)
    }

    /// Ses singles et albums, dans l'ordre des titres.
    var releases: [(title: String, tracks: [Track])] {
        var order: [String] = []
        var buckets: [String: [Track]] = [:]
        for track in tracks {
            guard let album = track.album, !album.isEmpty else { continue }
            if buckets[album] == nil { order.append(album) }
            buckets[album, default: []].append(track)
        }
        return order.map { ($0, buckets[$0] ?? []) }
    }
}

/// Les exclus déjà lus, rangés une fois pour toutes : la page Exclus, celle d'un artiste et celle d'une sortie
/// s'ouvrent sans tout redemander ni tout retrier.
@MainActor
final class ExclusivesStore: ObservableObject {
    static let shared = ExclusivesStore()

    @Published private(set) var groups: [ExclusiveArtistGroup] = []
    private(set) var tracks: [Track] = []

    func load() async throws {
        let fresh = try await APIClient.shared.exclusives()
        guard fresh != tracks else { return }
        tracks = fresh
        groups = ExclusiveArtistGroup.groups(from: fresh)
    }

    /// Les exclus qui correspondent à une saisie : tous ses mots, dans le titre, l'artiste, l'album ou l'identité.
    /// La recherche du catalogue ne les connaît pas.
    func matches(_ text: String) async -> [Track] {
        let words = text.folded.split { !$0.isLetter && !$0.isNumber }
        guard !words.isEmpty else { return [] }
        if tracks.isEmpty { try? await load() }
        return tracks.filter { track in
            let line = [track.title, track.artist, track.album ?? "", track.persona ?? ""].joined(separator: " ")
                .folded.split { !$0.isLetter && !$0.isNumber }
            return words.allSatisfy { word in line.contains { $0.hasPrefix(word) } }
        }
    }

    /// Le groupe de cette clé, ou celui qui porte cet artiste (« exclusive:zecki » rangé ailleurs, PNL par exemple).
    func group(_ key: String) -> ExclusiveArtistGroup? {
        groups.first { $0.id == key } ?? groups.first { group in
            group.tracks.contains { track in track.artistSourceId.map { "\(track.artistRouteSource):\($0)" } == key }
        }
    }
}

/// Un artiste des exclus : sa photo, son nom, son nombre d'exclus.
struct ExclusiveArtistCard: View {
    let group: ExclusiveArtistGroup

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ZStack {
                if group.isArchive {
                    SPKSeal().aspectRatio(1, contentMode: .fit)
                } else if group.isPnl {
                    Artwork(url: Pnl.cover(Pnl.art, size: 500), cornerRadius: 12)
                        .aspectRatio(1, contentMode: .fit)
                } else {
                    Artwork(url: ExclusiveArtistView.photos[group.id] ?? group.tracks.first?.coverURL, cornerRadius: 12, symbol: "person.fill")
                        .aspectRatio(1, contentMode: .fit)
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
            .zoomSource(group.route)
            VStack(alignment: .leading, spacing: 1) {
                Text(group.label).font(Typo.rowTitle).foregroundStyle(Tone.primary).lineLimit(1)
                if group.isArchive {
                    Text("(archives)").font(Typo.rowSubtitle).foregroundStyle(Tone.secondary)
                }
                Text("\(group.tracks.count) exclu\(group.tracks.count > 1 ? "s" : "")")
                    .font(Typo.rowSubtitle).foregroundStyle(Tone.tertiary)
            }
        }
    }
}

/// Les exclus dans l'onglet Écouter : une grande affiche (tout lire, tout voir), les artistes, puis les derniers arrivés.
struct ExclusivesShowcase: View {
    @Binding var path: NavigationPath
    @ObservedObject private var store = ExclusivesStore.shared
    @ObservedObject private var player = PlayerManager.shared

    /// Les artistes qui ont le plus d'exclus d'abord.
    private var artists: [ExclusiveArtistGroup] { Array(store.groups.sorted { $0.tracks.count > $1.tracks.count }.prefix(12)) }

    private var covers: [String] {
        var seen = Set<String>()
        return Array(store.tracks.compactMap(\.coverURL).filter { seen.insert($0).inserted }.prefix(8))
    }

    var body: some View {
        if !store.tracks.isEmpty {
            VStack(alignment: .leading, spacing: 18) {
                poster.padding(.horizontal, 20)
                Carousel(items: artists) { group in
                    Button { path.append(group.route) } label: { ExclusiveArtistCard(group: group).frame(width: 128) }
                        .buttonStyle(.pressable)
                }
                VStack(alignment: .leading, spacing: 14) {
                    SectionHeader(title: "Derniers exclus", actionLabel: "Tout voir") { path.append(Route.exclusives) }.padding(.horizontal, 20)
                    Carousel(items: Array(store.tracks.prefix(20))) { track in
                        VStack(alignment: .leading, spacing: 6) {
                            TrackTile(track: track) { player.play(track, context: store.tracks, name: "Exclus") }
                            ExclusiveTag(track: track).padding(.leading, 1)
                        }
                    }
                }
            }
        }
    }

    private var poster: some View {
        VStack(alignment: .leading, spacing: 0) {
            Label("Seulement sur Sona", systemImage: "sparkles")
                .font(.system(size: 12, weight: .bold)).foregroundStyle(.white.opacity(0.75))
            Spacer(minLength: 0)
            Text("Exclus").font(Bricolage.font(46, .extrabold)).tracking(-1.5).foregroundStyle(.white)
            Text("\(store.tracks.count) titre\(store.tracks.count > 1 ? "s" : "") inédit\(store.tracks.count > 1 ? "s" : ""), introuvable\(store.tracks.count > 1 ? "s" : "") ailleurs")
                .font(Typo.rowSubtitle).foregroundStyle(.white.opacity(0.8)).lineLimit(1).minimumScaleFactor(0.8)
            HStack(spacing: 10) {
                V3Button(title: "Tout lire", systemImage: "play.fill", solid: true) {
                    if let first = store.tracks.first { player.play(first, context: store.tracks, name: "Exclus") }
                }
                V3Button(title: "Tout voir") { path.append(Route.exclusives) }
            }
            .padding(.top, 14)
        }
        .padding(18)
        .frame(maxWidth: .infinity, minHeight: 236, alignment: .leading)
        .background { wall }
        .clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous))
        .contentShape(RoundedRectangle(cornerRadius: 20, style: .continuous))
        .onTapGesture { path.append(Route.exclusives) }
    }

    /// Un mur de pochettes en biais, assombri sous le texte.
    private var wall: some View {
        GeometryReader { geo in
            let side = geo.size.width / 3
            let covers = self.covers
            LazyVGrid(columns: Array(repeating: GridItem(.fixed(side), spacing: 8), count: 4), spacing: 8) {
                ForEach(0..<12, id: \.self) { index in
                    Artwork(url: covers.isEmpty ? nil : covers[(index + index / 4) % covers.count], cornerRadius: 10).frame(width: side, height: side)
                }
            }
            .rotationEffect(.degrees(-9))
            .position(x: geo.size.width / 2, y: geo.size.height / 2)
            .allowsHitTesting(false)
        }
        .overlay(LinearGradient(colors: [.black.opacity(0.25), .black.opacity(0.9)], startPoint: .top, endPoint: .bottom))
    }
}

// MARK: - Page Exclus

struct ExclusivesView: View {
    @Binding var path: NavigationPath
    @ObservedObject private var store = ExclusivesStore.shared
    @State private var status: ExclusiveStatusDTO?
    @State private var isLoading = true
    @State private var errorMessage: String?
    @State private var editor: ExclusiveEditorRequest?
    @State private var query = ""
    @State private var sortByCount = false

    private var tracks: [Track] { store.tracks }

    private var artists: [ExclusiveArtistGroup] {
        let needle = query.trimmingCharacters(in: .whitespaces).folded
        let shown = store.groups.filter {
            needle.isEmpty || $0.name.folded.contains(needle) || $0.label.folded.contains(needle)
                || (($0.isPnl || $0.isArchive) && $0.tracks.contains { $0.artist.folded.contains(needle) })
        }
        return shown.sorted {
            if sortByCount, $0.tracks.count != $1.tracks.count { return $0.tracks.count > $1.tracks.count }
            return $0.label.localizedCaseInsensitiveCompare($1.label) == .orderedAscending
        }
    }

    var body: some View {
        let artists = self.artists
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 18) {
                Text("Des titres inédits, introuvables ailleurs : choisis un artiste pour voir ses exclus.")
                    .font(Typo.rowSubtitle)
                    .foregroundStyle(Tone.secondary)
                    .padding(.horizontal, 20)

                HStack(spacing: 12) {
                    PillButton(title: "Tout lire", systemImage: "play.fill") {
                        if let first = tracks.first { PlayerManager.shared.play(first, context: tracks, name: "Exclus") }
                    }
                    .disabled(tracks.isEmpty)
                    if status?.canAdd == true {
                        PillButton(title: "Ajouter", systemImage: "plus", kind: .secondary) {
                            editor = ExclusiveEditorRequest(existing: nil)
                        }
                    }
                }
                .padding(.horizontal, 20)

                if let errorMessage {
                    Text(errorMessage).font(Typo.rowSubtitle).foregroundStyle(Tone.danger).padding(.horizontal, 20)
                }

                if tracks.isEmpty && !isLoading {
                    EmptyState(
                        systemImage: "sparkles", title: "Aucun exclu pour le moment",
                        message: status?.canAdd == true
                            ? "Ajoute ton premier titre inédit avec le bouton « Ajouter »."
                            : "Les titres inédits ajoutés par l'admin apparaîtront ici."
                    )
                    .padding(.top, 40)
                } else if !tracks.isEmpty {
                    HStack {
                        Text("\(artists.count) artiste\(artists.count > 1 ? "s" : "")")
                            .font(Typo.rowSubtitle).foregroundStyle(Tone.tertiary)
                        Spacer()
                        Picker("Tri", selection: $sortByCount) {
                            Text("A–Z").tag(false)
                            Text("Plus d'exclus").tag(true)
                        }
                        .pickerStyle(.segmented)
                        .frame(maxWidth: 210)
                    }
                    .padding(.horizontal, 20)

                    if artists.isEmpty {
                        EmptyState(systemImage: "magnifyingglass", title: "Aucun artiste", message: "Aucun artiste ne correspond à cette recherche.")
                    } else {
                        LazyVGrid(columns: [GridItem(.flexible(), spacing: 16), GridItem(.flexible(), spacing: 16)], spacing: 20) {
                            ForEach(artists) { group in
                                Button { path.append(group.route) } label: { ExclusiveArtistCard(group: group) }
                                    .buttonStyle(.pressable)
                            }
                        }
                        .padding(.horizontal, 20)
                    }
                }
            }
            .padding(.top, 8)
            .padding(.bottom, 24)
        }
        .scrollIndicators(.hidden)
        .pageBackground()
        .navigationTitle("Exclus")
        .navigationBarTitleDisplayMode(.large)
        .searchable(text: $query, prompt: "Chercher un artiste")
        .overlay { if isLoading && tracks.isEmpty { ProgressView().tint(.white) } }
        .sheet(item: $editor) { request in
            ExclusiveEditorView(existing: request.existing) { Task { await load() } }
        }
        .task { await load() }
        .refreshable { await load() }
    }

    private func load() async {
        isLoading = true
        defer { isLoading = false }
        do {
            async let state = APIClient.shared.exclusivesStatus()
            try await store.load()
            status = try? await state
            errorMessage = nil
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}

// MARK: - Exclus d'un artiste

/// La page d'un artiste qui n'existe que dans les exclus, ouverte par sa clé : depuis la page Exclus, un titre, le lecteur…
struct ExclusiveArtistPage: View {
    let key: String
    @Binding var path: NavigationPath
    @ObservedObject private var store = ExclusivesStore.shared
    @State private var errorMessage: String?
    @State private var loaded = false

    var body: some View {
        Group {
            if let group = store.group(key) {
                if group.isPnl {
                    PnlView(group: group, path: $path)
                } else {
                    ExclusiveArtistView(group: group, path: $path)
                }
            } else if loaded {
                EmptyState(
                    systemImage: "sparkles", title: "Page indisponible",
                    message: errorMessage ?? "Cet artiste n'a pas d'exclu (ou plus)."
                )
                .frame(maxHeight: .infinity)
                .pageBackground()
            } else {
                ProgressView().tint(.white).frame(maxWidth: .infinity, maxHeight: .infinity).pageBackground()
            }
        }
        .task {
            do { try await store.load() } catch { errorMessage = error.localizedDescription }
            loaded = true
        }
    }
}

/// Les exclus d'un artiste, triés (identité, album, numéro) et filtrables.
struct ExclusiveArtistView: View {
    let group: ExclusiveArtistGroup
    @Binding var path: NavigationPath
    @ObservedObject private var player = PlayerManager.shared
    @State private var query = ""

    private struct ReleaseSection: Identifiable {
        let id: String
        let title: String
        let tracks: [Track]
    }

    private var filtered: [Track] {
        let needle = query.trimmingCharacters(in: .whitespaces).folded
        guard !needle.isEmpty else { return group.tracks }
        return group.tracks.filter {
            "\($0.title) \($0.album ?? "") \($0.persona ?? "") \($0.artist)".folded.contains(needle)
        }
    }

    /// Mêmes photos que le web (`ARTIST_IMAGE` dans web/app.js).
    static let photos = [
        "exclusive:zecki": "https://trysona.fr/img/zecki.jpg", "exclusive:strano": "https://trysona.fr/img/strano.jpg",
        "deezer:252768072": "https://trysona.fr/img/saif.jpg", "deezer:270946182": "https://trysona.fr/img/pato.jpg",
        "deezer:348116081": "https://trysona.fr/img/chems.jpg",
        "deezer:9197980": "https://trysona.fr/img/damso.jpg", "deezer:162070292": "https://trysona.fr/img/kerchak.jpg",
        "deezer:5542343": "https://trysona.fr/img/ninho.jpg", "deezer:121672292": "https://trysona.fr/img/werenoi.jpg",
        "exclusive:enk2": "https://trysona.fr/img/enk2.jpg", "deezer:7668530": "https://trysona.fr/img/ziak.jpg",
        "deezer:2957": "https://trysona.fr/img/zed.jpg", "deezer:135429392": "https://trysona.fr/img/blk140.jpg",
    ]

    private var sections: [ReleaseSection] {
        // Hors archives, comme une page d'artiste : une seule liste, les sorties sont plus bas.
        if !group.isArchive {
            return filtered.isEmpty ? [] : [ReleaseSection(id: "titres", title: "Titres", tracks: filtered)]
        }
        var order: [String] = []
        var buckets: [String: [Track]] = [:]
        for track in filtered {
            let key = "\(track.persona ?? "")\u{1F}\(track.album ?? "")"
            if buckets[key] == nil { order.append(key) }
            buckets[key, default: []].append(track)
        }
        return order.map { key in
            let list = buckets[key] ?? []
            let title = [list.first?.persona, list.first?.album.map { FeatSplit.split($0).title }]
                .compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
            return ReleaseSection(id: key, title: title.isEmpty ? "Titres" : title, tracks: list)
        }
    }

    var body: some View {
        let sections = self.sections
        let releases = group.isArchive || !query.isEmpty ? [] : group.releases
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 22) {
                VStack(alignment: .leading, spacing: 14) {
                    if group.isArchive {
                        HStack(spacing: 16) {
                            SPKSeal(size: 84)
                            VStack(alignment: .leading, spacing: 3) {
                                Text("EXCLUS · ARCHIVES").font(Typo.caption).tracking(0.6).foregroundStyle(Tone.tertiary)
                                Text(group.label).font(Typo.largeTitle).foregroundStyle(Tone.primary).themeTitle(size: 32)
                                Text("(archives)").font(Typo.rowSubtitle).foregroundStyle(Tone.secondary)
                            }
                        }
                    } else {
                        VStack(spacing: 12) {
                            Artwork(url: Self.photos[group.id] ?? group.tracks.first?.coverURL, cornerRadius: 90, symbol: "person.fill")
                                .frame(width: 180, height: 180)
                            Text(group.label).font(Typo.largeTitle).foregroundStyle(Tone.primary)
                            if group.id == "exclusive:zecki" {
                                Text("Exclu spécial Sona · Prod, écriture : tout fait en solo")
                                    .font(Typo.rowSubtitle).foregroundStyle(Tone.secondary).multilineTextAlignment(.center)
                            }
                        }
                        .frame(maxWidth: .infinity)
                    }
                    Text("\(group.tracks.count) \(group.isArchive ? "exclu" : "titre")\(group.tracks.count > 1 ? "s" : "")")
                        .font(Typo.rowSubtitle).foregroundStyle(Tone.secondary)
                    HStack(spacing: 12) {
                        PillButton(title: "Lecture", systemImage: "play.fill") {
                            if let first = group.tracks.first { player.play(first, context: group.tracks, name: group.label) }
                        }
                        PillButton(title: "Aléatoire", systemImage: "shuffle", kind: .secondary) {
                            player.playShuffled(group.tracks, name: group.label)
                        }
                    }
                }
                .padding(.horizontal, 20)

                if sections.isEmpty {
                    Text("Aucun exclu ne correspond à « \(query) ».")
                        .font(Typo.rowSubtitle).foregroundStyle(Tone.secondary).padding(.horizontal, 20)
                }
                ForEach(sections) { section in
                    VStack(alignment: .leading, spacing: 8) {
                        HStack(alignment: .firstTextBaseline) {
                            Text(section.title).font(Typo.headline).foregroundStyle(Tone.primary).lineLimit(1)
                            Spacer()
                            Text("\(section.tracks.count) titre\(section.tracks.count > 1 ? "s" : "")")
                                .font(Typo.rowSubtitle).foregroundStyle(Tone.tertiary)
                        }
                        LazyVStack(spacing: 2) {
                            ForEach(section.tracks) { track in
                                TrackRow(
                                    track: track,
                                    isCurrent: player.current?.id == track.id,
                                    isPlaying: player.isPlaying
                                ) {
                                    player.play(track, context: group.tracks, name: group.label)
                                }
                            }
                        }
                    }
                    .padding(.horizontal, 20)
                }

                if !releases.isEmpty { discography(releases) }
            }
            .padding(.top, 8)
            .padding(.bottom, 24)
        }
        .scrollIndicators(.hidden)
        .pageBackground()
        .navigationTitle(group.isArchive ? "" : group.label)
        .navigationBarTitleDisplayMode(.inline)
        .searchable(text: $query, prompt: "Chercher un titre, un album…")
    }

    private func discography(_ releases: [(title: String, tracks: [Track])]) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Discographie").font(Typo.headline).foregroundStyle(Tone.primary).padding(.horizontal, 20)
            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(alignment: .top, spacing: 14) {
                    ForEach(releases, id: \.title) { release in
                        Button { path.append(Route.exclusiveRelease(key: group.id, album: release.title)) } label: {
                            VStack(alignment: .leading, spacing: 6) {
                                Artwork(url: release.tracks.first?.coverURL, cornerRadius: 10)
                                    .frame(width: 150, height: 150)
                                Text(release.title).font(Typo.rowSubtitle).foregroundStyle(Tone.primary).lineLimit(1)
                                Text(release.tracks.count > 1 ? "Album" : "Single").font(Typo.caption).foregroundStyle(Tone.tertiary)
                            }
                            .frame(width: 150)
                        }
                        .buttonStyle(.pressable)
                    }
                }
                .padding(.horizontal, 20)
            }
        }
    }
}

/// Un single ou un album d'un artiste qui n'a que des exclus.
struct ArtistExclusiveReleaseView: View {
    let key: String
    let album: String
    @ObservedObject private var store = ExclusivesStore.shared
    @ObservedObject private var player = PlayerManager.shared

    var body: some View {
        let group = store.group(key)
        let artist = group?.label ?? ""
        let title = album
        let tracks = group?.tracks.filter { $0.album == album } ?? []
        ScrollView {
            LazyVStack(spacing: 14) {
                Artwork(url: tracks.first?.coverURL, cornerRadius: 14)
                    .frame(width: 240, height: 240)
                Text(title).font(Typo.largeTitle).foregroundStyle(Tone.primary).multilineTextAlignment(.center)
                Text("\(tracks.count > 1 ? "Album" : "Single") · \(artist)").font(Typo.rowSubtitle).foregroundStyle(Tone.secondary)
                HStack(spacing: 12) {
                    PillButton(title: "Lecture", systemImage: "play.fill") {
                        if let first = tracks.first { player.play(first, context: tracks, name: title) }
                    }
                    PillButton(title: "Aléatoire", systemImage: "shuffle", kind: .secondary) {
                        player.playShuffled(tracks, name: title)
                    }
                }
                LazyVStack(spacing: 2) {
                    ForEach(tracks) { track in
                        TrackRow(track: track, isCurrent: player.current?.id == track.id, isPlaying: player.isPlaying) {
                            player.play(track, context: tracks, name: title)
                        }
                    }
                }
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 8)
        }
        .scrollIndicators(.hidden)
        .pageBackground()
        .navigationBarTitleDisplayMode(.inline)
        .task { try? await store.load() }
    }
}

// MARK: - Menu Qualité

/// Choix du fichier d'un exclu (MP3, FLAC…) : « Automatique » suit le réglage
/// Qualité audio, sinon la version choisie est lue à la place.
struct ExclusiveQualitySheet: View {
    let track: Track
    @Environment(\.dismiss) private var dismiss
    @State private var versions: [ExclusiveVersionDTO] = []
    @State private var chosen: String?
    @State private var errorMessage: String?

    var body: some View {
        NavigationStack {
            List {
                Section {
                    row(title: "Automatique", detail: "Selon Réglages › Qualité audio (\(PlaybackQuality.label))", selected: chosen == nil) {
                        select(nil)
                    }
                    ForEach(versions) { version in
                        row(
                            title: version.label,
                            detail: (version.lossless ? "Sans perte · " : "") + version.sizeLabel,
                            selected: chosen == version.id
                        ) { select(version.id) }
                    }
                } footer: {
                    if let errorMessage { Text(errorMessage).foregroundStyle(Tone.danger) }
                }
            }
            .navigationTitle("Qualité")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("OK") { dismiss() } } }
            .task {
                chosen = ExclusiveVersionChoice.shared.version(source: track.source, id: track.sourceId)
                do { versions = try await APIClient.shared.exclusiveVersions(id: track.sourceId) }
                catch { errorMessage = error.localizedDescription }
            }
        }
        .presentationDetents([.medium])
    }

    private func row(title: String, detail: String, selected: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).foregroundStyle(Tone.primary)
                    Text(detail).font(Typo.rowSubtitle).foregroundStyle(Tone.secondary)
                }
                Spacer()
                if selected { Image(systemName: "checkmark").foregroundStyle(Tone.primary) }
            }
        }
    }

    private func select(_ version: String?) {
        chosen = version
        ExclusiveVersionChoice.shared.set(version, for: track.sourceId)
        // Le titre en cours repart à la même seconde avec le nouveau fichier.
        if PlayerManager.shared.current?.id == track.id { PlayerManager.shared.restartCurrent() }
    }
}

// MARK: - Ajout et modification (admin)

struct ExclusiveEditorRequest: Identifiable {
    let id = UUID()
    let existing: Track?
}

struct ExclusiveEditorView: View {
    let existing: Track?
    var onDone: () -> Void
    @Environment(\.dismiss) private var dismiss

    @State private var title = ""
    @State private var artist = ""
    @State private var artistSource: String?
    @State private var artistSourceId: String?
    @State private var year = String(Calendar.current.component(.year, from: Date()))
    @State private var kind = "exclu"
    @State private var initialKind = "exclu"
    @State private var persona = ""
    @State private var album = ""
    @State private var albumKind = "album"
    @State private var trackNumber = ""
    @State private var releaseOrder = ""
    /// Place d'origine dans la discographie : on ne renvoie la sortie au serveur que si elle a changé.
    @State private var initialRelease = ExclusiveReleaseInfo()
    @State private var audioFile: URL?
    @State private var coverItem: PhotosPickerItem?
    @State private var coverData: Data?
    @State private var coverMime = "image/jpeg"
    @State private var results: [Artist] = []
    @State private var searchTask: Task<Void, Never>?
    @State private var showsFileImporter = false
    @State private var showsVersionImporter = false
    @State private var versions: [ExclusiveVersionDTO] = []
    @State private var isWorking = false
    @State private var progressText: String?
    @State private var errorMessage: String?

    var body: some View {
        NavigationStack {
            Form {
                if existing == nil {
                    Section("Fichier audio") {
                        Button {
                            showsFileImporter = true
                        } label: {
                            Label(audioFile?.lastPathComponent ?? "Choisir un fichier (MP3, FLAC, M4A…)", systemImage: "waveform")
                        }
                    }
                }
                Section {
                    TextField("Titre", text: $title)
                    TextField("Artiste", text: $artist)
                        .onChange(of: artist) { _, value in searchArtists(value) }
                    ForEach(results) { found in
                        Button {
                            artist = found.name
                            artistSource = found.source
                            artistSourceId = found.sourceId
                            results = []
                        } label: {
                            HStack(spacing: 10) {
                                Artwork(url: found.pictureURL, cornerRadius: 16, symbol: "person.fill").frame(width: 32, height: 32)
                                Text(found.name).foregroundStyle(Tone.primary)
                            }
                        }
                    }
                } header: {
                    Text("Titre")
                } footer: {
                    Text(artistSourceId == nil
                         ? "Choisis l'artiste dans la liste pour afficher l'exclu sur sa page."
                         : "✓ Rattaché à la fiche de l'artiste : l'exclu s'affichera sur sa page.")
                }
                Section {
                    TextField("Année", text: $year).keyboardType(.numberPad)
                    Picker("Type", selection: $kind) {
                        Text("Exclu").tag("exclu")
                        Text("Inédit (jamais sorti)").tag("inedit")
                        Text("Titre d'album (sans étiquette)").tag("titre")
                    }
                    PhotosPicker(selection: $coverItem, matching: .images) {
                        Label(coverData == nil ? "Pochette (facultatif)" : "Pochette choisie ✓", systemImage: "photo")
                    }
                    .onChange(of: coverItem) { _, item in loadCover(item) }
                }
                Section {
                    TextField("Identité (ex. baby hayabusa)", text: $persona)
                    TextField("Album, EP ou single", text: $album)
                    Picker("Sortie", selection: $albumKind) {
                        Text("Album").tag("album")
                        Text("EP").tag("ep")
                        Text("Single").tag("single")
                    }
                    TextField("Numéro de piste", text: $trackNumber).keyboardType(.numberPad)
                    TextField("Rang de la sortie", text: $releaseOrder).keyboardType(.numberPad)
                } header: {
                    Text("Discographie (facultatif)")
                } footer: {
                    Text("Pour un artiste à identités : l'identité et l'album rangent le titre dans sa page d'artiste.")
                }
                if let existing {
                    Section {
                        ForEach(versions) { version in
                            HStack {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(version.label)
                                    Text(version.sizeLabel + (version.main ? " · fichier d'origine" : ""))
                                        .font(Typo.rowSubtitle).foregroundStyle(Tone.secondary)
                                }
                                Spacer()
                                if !version.main {
                                    Button("Retirer", role: .destructive) { removeVersion(existing, version) }
                                        .font(Typo.rowSubtitle)
                                }
                            }
                        }
                        Button { showsVersionImporter = true } label: {
                            Label("Ajouter une version (ex. le FLAC)", systemImage: "plus")
                        }
                    } header: {
                        Text("Qualités disponibles")
                    }
                }
                if let progressText {
                    Section { HStack(spacing: 10) { ProgressView(); Text(progressText) } }
                }
                if let errorMessage {
                    Section { Text(errorMessage).foregroundStyle(Tone.danger) }
                }
            }
            .navigationTitle(existing == nil ? "Ajouter un exclu" : "Modifier l'exclu")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Annuler") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button(existing == nil ? "Ajouter" : "Enregistrer") { save() }.disabled(isWorking)
                }
            }
            .fileImporter(isPresented: $showsFileImporter, allowedContentTypes: [.audio], allowsMultipleSelection: false) { result in
                if case .success(let urls) = result, let url = urls.first {
                    audioFile = url
                    if title.isEmpty { title = url.deletingPathExtension().lastPathComponent }
                }
            }
            .fileImporter(isPresented: $showsVersionImporter, allowedContentTypes: [.audio], allowsMultipleSelection: false) { result in
                if case .success(let urls) = result, let url = urls.first, let existing { addVersion(existing, url) }
            }
            .task {
                guard let existing else { return }
                title = existing.title
                artist = existing.artist
                artistSource = existing.artistSource
                artistSourceId = existing.artistSourceId
                year = existing.year ?? year
                kind = existing.isAlbumTrack ? "titre" : existing.tag == "Inédit" ? "inedit" : "exclu"
                initialKind = kind
                persona = existing.persona ?? ""
                album = existing.persona == nil && !existing.isAlbumTrack ? "" : (existing.album ?? "")
                trackNumber = existing.trackNumber.map(String.init) ?? ""
                initialRelease = currentRelease
                await loadVersions(existing)
                await loadReleaseDetails(existing)
            }
        }
        .interactiveDismissDisabled(isWorking)
    }

    private func searchArtists(_ text: String) {
        artistSource = nil
        artistSourceId = nil
        searchTask?.cancel()
        let query = text.trimmingCharacters(in: .whitespaces)
        guard query.count >= 2 else { results = []; return }
        searchTask = Task {
            try? await Task.sleep(for: .milliseconds(300))
            guard !Task.isCancelled else { return }
            let found = (try? await APIClient.shared.searchArtists(query: query, limit: 5)) ?? []
            if !Task.isCancelled { results = found }
        }
    }

    private func loadCover(_ item: PhotosPickerItem?) {
        guard let item else { return }
        Task {
            if let data = try? await item.loadTransferable(type: Data.self) {
                coverData = data
                coverMime = item.supportedContentTypes.first?.preferredMIMEType ?? "image/jpeg"
            }
        }
    }

    private var currentRelease: ExclusiveReleaseInfo {
        ExclusiveReleaseInfo(
            persona: persona.trimmingCharacters(in: .whitespaces),
            album: album.trimmingCharacters(in: .whitespaces),
            albumKind: albumKind,
            trackNumber: Int(trackNumber.trimmingCharacters(in: .whitespaces)),
            releaseOrder: Int(releaseOrder.trimmingCharacters(in: .whitespaces))
        )
    }

    /// Le type et le rang de la sortie ne figurent pas sur le titre : on les relit dans la discographie.
    private func loadReleaseDetails(_ track: Track) async {
        guard track.persona != nil, let id = track.artistSourceId,
              let disco = try? await APIClient.shared.artistDiscography(source: track.artistRouteSource, id: id),
              let release = disco.releases.first(where: { $0.persona == track.persona && $0.album == track.album })
        else { return }
        albumKind = release.kind
        releaseOrder = release.order > 0 ? String(release.order) : ""
        initialRelease = currentRelease
    }

    private func loadVersions(_ track: Track) async {
        versions = (try? await APIClient.shared.exclusiveVersions(id: track.sourceId)) ?? []
    }

    private func save() {
        let trimmedTitle = title.trimmingCharacters(in: .whitespaces)
        let trimmedArtist = artist.trimmingCharacters(in: .whitespaces)
        guard !trimmedTitle.isEmpty, !trimmedArtist.isEmpty else { errorMessage = "Titre et artiste obligatoires."; return }
        if existing == nil && audioFile == nil { errorMessage = "Choisis un fichier audio."; return }
        if kind == "titre", artistSourceId == nil || currentRelease.album.isEmpty || currentRelease.trackNumber == nil {
            errorMessage = "Un titre d'album demande l'artiste (choisi dans la liste), l'album et le numéro de piste."
            return
        }
        isWorking = true
        errorMessage = nil
        Task {
            defer { isWorking = false; progressText = nil }
            do {
                var id = existing?.sourceId
                if let existing {
                    progressText = "Enregistrement…"
                    try await APIClient.shared.updateExclusive(
                        id: existing.sourceId, title: trimmedTitle, artist: trimmedArtist,
                        artistSource: artistSource, artistSourceId: artistSourceId, year: year, kind: kind == initialKind ? nil : kind,
                        release: currentRelease == initialRelease ? nil : currentRelease
                    )
                } else if let audioFile {
                    progressText = "Envoi vers Drivecord…"
                    let scoped = audioFile.startAccessingSecurityScopedResource()
                    defer { if scoped { audioFile.stopAccessingSecurityScopedResource() } }
                    let made = try await APIClient.shared.addExclusive(
                        file: audioFile, title: trimmedTitle, artist: trimmedArtist,
                        artistSource: artistSource, artistSourceId: artistSourceId, year: year, kind: kind,
                        release: currentRelease
                    )
                    id = made.sourceId
                }
                if let coverData, let id {
                    try await APIClient.shared.setExclusiveCover(id: id, image: coverData, mime: coverMime)
                }
                onDone()
                dismiss()
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }

    private func addVersion(_ track: Track, _ file: URL) {
        isWorking = true
        errorMessage = nil
        progressText = "Envoi de \(file.lastPathComponent) vers Drivecord…"
        Task {
            defer { isWorking = false; progressText = nil }
            let scoped = file.startAccessingSecurityScopedResource()
            defer { if scoped { file.stopAccessingSecurityScopedResource() } }
            do {
                _ = try await APIClient.shared.addExclusiveVersion(id: track.sourceId, file: file)
                await loadVersions(track)
                onDone()
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }

    private func removeVersion(_ track: Track, _ version: ExclusiveVersionDTO) {
        Task {
            do {
                try await APIClient.shared.deleteExclusiveVersion(id: track.sourceId, version: version.id)
                ExclusiveVersionChoice.shared.set(nil, for: track.sourceId)
                await loadVersions(track)
                onDone()
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }
}
