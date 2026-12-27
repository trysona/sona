import SwiftUI

/// Radio : tes stations, celles des humeurs et des genres, tes artistes, et les radios en direct à plusieurs.
struct RadioView: View {
    @Binding var path: NavigationPath
    @ObservedObject private var launcher = StationLauncher.shared
    @State private var groups: [RadioGroup] = []
    @State private var showingLive = false

    private var artists: [Station] {
        let known: [ArtistSummary] = launcher.artists.filter { $0.source == "deezer" }
        return known.prefix(12).map { Station(artist: $0) }
    }

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: Shelf.spacing) {
                VStack(alignment: .leading, spacing: 14) {
                    PageHeader(title: "Radio")
                    PosterShelf {
                        StationPoster(overline: "Rien que pour toi", station: DiscoverCatalog.mine)
                        StationPoster(station: DiscoverCatalog.discovery)
                        ForEach(DiscoverCatalog.moods.prefix(4)) { StationPoster(station: $0) }
                    }
                }
                liveCard
                if !artists.isEmpty {
                    ShelfSection(title: "Les stations de tes artistes") { Carousel(items: artists) { StationTile(station: $0) } }
                }
                ShelfSection(title: "Selon ton humeur") { Carousel(items: DiscoverCatalog.moods) { StationTile(station: $0) } }
                ShelfSection(title: "Par genre") { Carousel(items: DiscoverCatalog.genres.map(\.station)) { StationTile(station: $0) } }
                ForEach(Array(groups.enumerated()), id: \.offset) { _, group in
                    ShelfSection(title: group.title) {
                        Carousel(items: group.radios) { radio in
                            let station = Station(id: "radio-\(radio.id)", title: radio.title, source: .radio(radio.id))
                            RadioTile(radio: radio, isLoading: launcher.loadingId == station.id) { launcher.start(station) }
                        }
                    }
                }
            }
            .padding(.top, 4)
            .padding(.bottom, 32)
        }
        .rootPage("Radio")
        .task { if groups.isEmpty { groups = (try? await APIClient.shared.radioGroups()) ?? [] } }
        .sheet(isPresented: $showingLive) { PartyView(live: true).environmentObject(PlayerManager.shared) }
    }

    /// Les radios où l'on écoute tous la même chose, avec votes et discussion.
    private var liveCard: some View {
        Button { showingLive = true } label: {
            HStack(spacing: 14) {
                EqualizerBars(isAnimating: true).frame(width: 22, height: 20)
                    .frame(width: 48, height: 48)
                    .background(Circle().fill(Tone.accent))
                VStack(alignment: .leading, spacing: 1) {
                    Text("En direct, à plusieurs").font(Typo.headline).foregroundStyle(Tone.primary)
                    Text("Le même son au même moment, et on vote pour la suite.").font(Typo.rowSubtitle).foregroundStyle(Tone.secondary).lineLimit(2)
                }
                .multilineTextAlignment(.leading)
                Spacer(minLength: 0)
                Image(systemName: "chevron.right").font(.system(size: 14, weight: .semibold)).foregroundStyle(Tone.tertiary)
            }
            .padding(14)
            .background(RoundedRectangle(cornerRadius: Shelf.posterRadius, style: .continuous).fill(Tone.surface))
        }
        .buttonStyle(.pressable(scale: 0.98))
        .padding(.horizontal, Shelf.margin)
    }
}
