import SwiftUI

/// Les exclus de PNL, comme `viewPnl` du site : « Deux frères » en tête, les titres à deux,
/// puis N.O.S et Ademo en solo, puis leurs albums.
struct PnlView: View {
    let group: ExclusiveArtistGroup
    @Binding var path: NavigationPath
    @ObservedObject private var player = PlayerManager.shared

    var body: some View {
        ScrollView {
            VStack(spacing: 20) {
                header
                ForEach(["PNL", "N.O.S", "Ademo"], id: \.self) { section($0) }
                panel("Les albums") { albums }
            }
            .padding(.horizontal, 16)
            .padding(.top, 8)
            .padding(.bottom, 24)
        }
        .scrollIndicators(.hidden)
        .pageBackground()
        .pnlPage("exclusives:pnl", active: true)
        .navigationBarTitleDisplayMode(.inline)
    }

    private var header: some View {
        VStack(spacing: 12) {
            Artwork(url: Pnl.cover(Pnl.art), cornerRadius: 36)
                .aspectRatio(1, contentMode: .fit)
                .frame(maxWidth: 340)
                .accessibilityLabel("Pochette de Deux frères")
            Text("PNL").font(PnlFont.title(60)).foregroundStyle(Tone.primary)
            Text("\(group.tracks.count) exclu\(group.tracks.count > 1 ? "s" : "")")
                .font(Typo.rowSubtitle).foregroundStyle(Tone.secondary)
            HStack(spacing: 12) {
                PillButton(title: "Lecture", systemImage: "play.fill") {
                    if let first = group.tracks.first { player.play(first, context: group.tracks, name: "PNL") }
                }
                PillButton(title: "Aléatoire", systemImage: "shuffle", kind: .secondary) {
                    player.playShuffled(group.tracks, name: "PNL")
                }
            }
        }
    }

    private func section(_ name: String) -> some View {
        let list = group.tracks.filter { Pnl.member($0.artist) == name }
        return panel(name, detail: "\(list.count) titre\(list.count > 1 ? "s" : "")") {
            if list.isEmpty {
                Text("Rien ici pour le moment.").font(Typo.rowSubtitle).foregroundStyle(Tone.secondary)
            } else {
                LazyVStack(spacing: 2) {
                    ForEach(list) { track in
                        TrackRow(track: track, isCurrent: player.current?.id == track.id, isPlaying: player.isPlaying) {
                            player.play(track, context: list, name: name)
                        }
                    }
                }
            }
        }
    }

    private var albums: some View {
        LazyVGrid(columns: [GridItem(.flexible(), spacing: 14), GridItem(.flexible(), spacing: 14)], spacing: 18) {
            ForEach(Pnl.releases) { release in
                NavigationLink {
                    AlbumDetailView(source: "deezer", id: release.id, path: $path)
                } label: {
                    VStack(alignment: .leading, spacing: 4) {
                        Artwork(url: Pnl.cover(release.hash, size: 500), cornerRadius: 22)
                            .aspectRatio(1, contentMode: .fit)
                        Text(release.title).font(Typo.rowTitle).foregroundStyle(Tone.primary).lineLimit(1)
                        Text(release.year).font(Typo.rowSubtitle).foregroundStyle(Tone.tertiary)
                    }
                }
                .buttonStyle(.pressable)
            }
        }
    }

    /// Panneau arrondi à peine éclairci, avec son titre.
    private func panel<Content: View>(_ title: String, detail: String? = nil, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline) {
                Text(title).font(PnlFont.title(24)).foregroundStyle(Tone.primary)
                Spacer()
                if let detail { Text(detail).font(Typo.rowSubtitle).foregroundStyle(Tone.tertiary) }
            }
            content()
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.white.opacity(0.06), in: RoundedRectangle(cornerRadius: 28, style: .continuous))
    }
}
