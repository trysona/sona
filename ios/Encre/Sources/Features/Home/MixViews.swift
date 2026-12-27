import SwiftUI

/// Derniers mixes reçus : la fiche d'un mix les relit sans refaire le calcul.
@MainActor
final class MixStore {
    static let shared = MixStore()
    var mixes: [Mix] = []
}

/// Fiche d'un mix : ses couleurs en mouvement plein cadre, comme sur sa vignette, Lecture / Aléatoire, titres.
struct MixDetailView: View {
    let mixId: String
    @Binding var path: NavigationPath
    @EnvironmentObject private var player: PlayerManager
    @State private var mix: Mix?
    @State private var errorMessage: String?

    var body: some View {
        ScrollView {
            if let mix {
                VStack(spacing: 18) {
                    ImmersiveHero {
                        LivingMesh(colors: MixPoster.mesh(mix.id))
                    } title: {
                        VStack(spacing: 6) {
                            Text(mix.title)
                                .font(.system(size: 54, weight: .heavy)).tracking(-2)
                                .foregroundStyle(.white)
                                .multilineTextAlignment(.center).lineLimit(2).minimumScaleFactor(0.5)
                                .shadow(color: .black.opacity(0.28), radius: 16)
                                .padding(.bottom, 14)
                            Text("Sona").font(.system(size: 19, weight: .medium)).foregroundStyle(Tone.primary.opacity(0.85))
                            Text(mix.subtitle)
                                .font(Typo.rowSubtitle)
                                .foregroundStyle(Tone.secondary)
                                .multilineTextAlignment(.center)
                            DownloadStatusLine(tracks: mix.tracks)
                        }
                    }
                    HStack(spacing: 12) {
                        PillButton(title: "Lecture", systemImage: "play.fill") {
                            if let first = mix.tracks.first { player.play(first, context: mix.tracks, name: mix.title) }
                        }
                        PillButton(title: "Aléatoire", systemImage: "shuffle", kind: .secondary) {
                            player.playShuffled(mix.tracks, name: mix.title)
                        }
                    }
                    .padding(.horizontal, 20)

                    LazyVStack(spacing: 2) {
                        ForEach(mix.tracks) { track in
                            TrackRow(
                                track: track,
                                isCurrent: player.current?.id == track.id,
                                isPlaying: player.isPlaying,
                                onOpenArtist: track.artistSourceId.map { id in { path.append(Route.artist(source: track.artistRouteSource, id: id)) } },
                                onOpenAlbum: track.albumSourceId.map { id in { path.append(Route.album(source: track.source, id: id)) } }
                            ) {
                                player.play(track, context: mix.tracks, name: mix.title)
                            }
                        }
                    }
                    .padding(.horizontal, 20)
                }
                .padding(.bottom, 24)
            } else if let errorMessage {
                EmptyState(systemImage: "exclamationmark.triangle", title: "Mix indisponible", message: errorMessage)
                    .padding(.top, 80)
            } else {
                ProgressView().tint(.white).frame(maxWidth: .infinity).padding(.top, 120)
            }
        }
        .scrollIndicators(.hidden)
        .scrollEdgeEffectHidden(true, for: .top)
        .ignoresSafeArea(edges: .top)
        .toolbarBackground(.hidden, for: .navigationBar)
        .pageBackground()
        .listensAhead(mix?.tracks ?? [])
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                if let mix {
                    Menu {
                        DownloadMenuItems(tracks: mix.tracks)
                        Button { player.playNext(mix.tracks); ActionToast.shared.show("Lu juste après", icon: "text.line.first.and.arrowtriangle.forward") } label: {
                            Label("Lire ensuite", systemImage: "text.line.first.and.arrowtriangle.forward")
                        }
                        Button {
                            Task { await saveAsPlaylist(mix) }
                        } label: {
                            Label("Enregistrer comme playlist", systemImage: "text.badge.plus")
                        }
                    } label: {
                        Image(systemName: "ellipsis")
                    }
                }
            }
        }
        .task { await load() }
    }

    private func load() async {
        if let cached = MixStore.shared.mixes.first(where: { $0.id == mixId }) {
            mix = cached
            return
        }
        do {
            let fresh = try await APIClient.shared.mixes()
            MixStore.shared.mixes = fresh
            mix = fresh.first { $0.id == mixId }
            if mix == nil { errorMessage = "Ce mix n'est plus disponible." }
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    /// Fige le mix du jour dans une playlist (il change demain).
    private func saveAsPlaylist(_ mix: Mix) async {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "fr_FR")
        formatter.dateFormat = "d MMMM"
        let name = "\(mix.title) — \(formatter.string(from: Date()))"
        if let playlist = try? await APIClient.shared.createPlaylist(name: name, tracks: mix.tracks) {
            path.append(Route.userPlaylist(id: playlist.id))
        }
    }
}
