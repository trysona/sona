import SwiftUI

/// La vignette d'un clip : la pochette du titre, avec un « lecture » dessus.
struct ClipTile: View {
    let item: ClipItem
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 8) {
                Artwork(url: item.track.coverURL, cornerRadius: 10)
                    .frame(width: 220, height: 124)
                    .clipped()
                    .overlay {
                        Image(systemName: "play.fill")
                            .font(.system(size: 18, weight: .bold))
                            .foregroundStyle(.white)
                            .frame(width: 44, height: 44)
                            .background(.ultraThinMaterial, in: Circle())
                    }
                    .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                Text(item.track.shownTitle).font(Typo.rowTitle).foregroundStyle(Tone.primary).lineLimit(1)
                Text(item.track.artistLine()).font(Typo.rowSubtitle).foregroundStyle(Tone.secondary).lineLimit(1)
            }
            .frame(width: 220, alignment: .leading)
        }
        .buttonStyle(.pressable)
    }
}

/// La page Clips : tes titres, ce qui tourne sur Sona, les nouvelles sorties de tes artistes.
struct ClipsView: View {
    @State private var home: ClipsHome?
    @State private var errorMessage: String?
    @State private var launch: ClipLaunch?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 30) {
                Text("Clips").font(Typo.page).padding(.horizontal, 20)
                if let home {
                    let sections = home.sections.filter { !$0.items.isEmpty }
                    ForEach(sections) { section in
                        VStack(alignment: .leading, spacing: 14) {
                            SectionHeader(title: section.title).padding(.horizontal, 20)
                            Carousel(items: section.items) { item in
                                ClipTile(item: item) {
                                    let tracks = section.items.map(\.track)
                                    launch = ClipLaunch(tracks: tracks, index: section.items.firstIndex(of: item) ?? 0)
                                }
                            }
                        }
                    }
                    if sections.isEmpty {
                        EmptyState(
                            systemImage: "play.rectangle",
                            title: home.pending > 0 ? "On cherche les clips…" : "Pas encore de clips",
                            message: home.pending > 0
                                ? "Les premiers arrivent dans un instant."
                                : "Écoute quelques titres : leurs clips apparaîtront ici."
                        )
                    } else if home.pending > 0 {
                        Text("D'autres clips arrivent…").font(Typo.rowSubtitle).foregroundStyle(Tone.secondary)
                            .padding(.horizontal, 20)
                    }
                } else if let errorMessage {
                    EmptyState(systemImage: "exclamationmark.triangle", title: "Clips indisponibles", message: errorMessage)
                } else {
                    ProgressView().tint(.white).frame(maxWidth: .infinity).padding(.top, 60)
                }
            }
            .padding(.top, 8)
            .padding(.bottom, 24)
        }
        .scrollIndicators(.hidden)
        .pageBackground()
        .navigationBarTitleDisplayMode(.inline)
        .refreshable { await load() }
        .task {
            await load()
            // Le serveur cherche les clips manquants en arrière-plan : on redemande quelques fois.
            var tries = 0
            while (home?.pending ?? 0) > 0, tries < 6 {
                try? await Task.sleep(for: .seconds(5))
                guard !Task.isCancelled else { return }
                await load()
                tries += 1
            }
        }
        .fullScreenCover(item: $launch) { launch in
            ClipPlayerView(tracks: launch.tracks, index: launch.index)
        }
    }

    private func load() async {
        do {
            home = try await APIClient.shared.clipsHome()
            errorMessage = nil
        } catch {
            if home == nil { errorMessage = error.localizedDescription }
        }
    }
}

/// « Clips » d'un album ou d'un artiste : une rangée de vignettes. La page ne l'affiche que s'il y a des clips.
struct ClipShelf: View {
    let items: [ClipItem]
    @State private var launch: ClipLaunch?

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            SectionHeader(title: "Clips").padding(.horizontal, 20)
            Carousel(items: items) { item in
                ClipTile(item: item) {
                    launch = ClipLaunch(tracks: items.map(\.track), index: items.firstIndex(of: item) ?? 0)
                }
            }
        }
        .fullScreenCover(item: $launch) { launch in
            ClipPlayerView(tracks: launch.tracks, index: launch.index)
        }
    }
}

extension View {
    /// Va chercher les clips d'un album ou d'un artiste ; le serveur cherche en arrière-plan, on redemande
    /// quelques fois tant qu'il en reste.
    func loadClips(artist: Bool, source: String, id: String, into items: Binding<[ClipItem]>) -> some View {
        task(id: "\(source):\(id)") {
            var tries = 0
            while !Task.isCancelled, tries < 4 {
                let gallery: ClipGallery?
                if artist {
                    gallery = try? await APIClient.shared.artistClips(source: source, id: id)
                } else {
                    gallery = try? await APIClient.shared.albumClips(source: source, id: id)
                }
                if let gallery { items.wrappedValue = gallery.items }
                guard (gallery?.pending ?? 0) > 0 else { return }
                try? await Task.sleep(for: .seconds(6))
                tries += 1
            }
        }
    }
}
