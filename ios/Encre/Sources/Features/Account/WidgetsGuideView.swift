import SwiftUI
import WidgetKit

/// Les widgets tels qu'ils sortent sur l'écran d'accueil, comment les poser, et ce que Sona montre dans la Dynamic Island.
struct WidgetsGuideView: View {
    /// Captures de la CI : 2 pour le bas de la page, 3 pour les grands formats.
    var part = 1
    @ObservedObject private var feed = WidgetFeed.shared
    @AppStorage("encre.lyricsActivity") private var lyrics = false
    @AppStorage(SleepActivity.key) private var sleep = true

    /// Encoche ou Dynamic Island : seule la seconde descend la zone sûre d'au moins 59 points.
    private var hasIsland: Bool {
        let window = UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }.first
        return (window?.safeAreaInsets.top ?? 0) >= 59
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 28) {
                Text("Appui long sur l'écran d'accueil, puis Modifier › Ajouter un widget › Sona. Sur l'écran verrouillé : appui long, Personnaliser, puis touche la zone des widgets.")
                    .font(Typo.rowSubtitle).foregroundStyle(Tone.secondary).padding(.horizontal, 20)
                live
                section("En lecture") {
                    sample(.systemSmall, WidgetBackdrop(tint: feed.snapshot.tint)) { NowPlayingWidgetView(snapshot: feed.snapshot, family: $0) }
                    sample(.systemMedium, WidgetBackdrop(tint: feed.snapshot.tint)) { NowPlayingWidgetView(snapshot: feed.snapshot, family: $0) }
                    sample(.systemLarge, WidgetBackdrop(tint: feed.snapshot.tint)) { NowPlayingWidgetView(snapshot: feed.snapshot, family: $0) }
                }
                section("Écoutés récemment") {
                    ForEach([WidgetFamily.systemSmall, .systemMedium, .systemLarge], id: \.self) { family in
                        sample(family, WidgetBackdrop()) { TilesWidgetView(title: "Écoutés récemment", items: feed.snapshot.recent, family: $0) }
                    }
                }
                section("Faits pour toi") {
                    ForEach([WidgetFamily.systemSmall, .systemMedium, .systemLarge], id: \.self) { family in
                        sample(family, Self.violet) { TilesWidgetView(title: "Faits pour toi", items: feed.snapshot.mixes, family: $0, single: true) }
                    }
                }
                section("Raccourcis") {
                    ForEach([WidgetFamily.systemSmall, .systemMedium, .systemLarge], id: \.self) { family in
                        sample(family, Self.violet) { ShortcutsWidgetView(family: $0) }
                    }
                }
            }
            .padding(.vertical, 16)
        }
        .defaultScrollAnchor(part == 2 ? .bottom : .top)
        .background(Tone.background.ignoresSafeArea())
        .navigationTitle("Widgets")
        .navigationBarTitleDisplayMode(.inline)
        .onAppear { feed.changed() }
    }

    private var live: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(hasIsland ? "Dynamic Island" : "En direct sur l'écran verrouillé").font(Typo.title).foregroundStyle(Tone.primary)
            Toggle(isOn: $lyrics) {
                label("Paroles et commandes", "La ligne chantée, l'avancée du titre, et de quoi changer de titre ou l'aimer.", "quote.bubble.fill")
            }
            .onChange(of: lyrics) { _, _ in LyricsActivity.shared.settingChanged() }
            Toggle(isOn: $sleep) {
                label("Minuteur de sommeil", "Le temps qui reste, avec « +15 min » et « Annuler ».", "moon.zzz.fill")
            }
            .onChange(of: sleep) { _, _ in SleepActivity.shared.refresh() }
            if hasIsland {
                Text("Appui long sur l'île pour l'ouvrir en grand.").font(Typo.caption).foregroundStyle(Tone.tertiary)
            }
        }
        .padding(16)
        .background(RoundedRectangle(cornerRadius: 22, style: .continuous).fill(Tone.surface))
        .padding(.horizontal, 20)
    }

    private func label(_ title: String, _ detail: String, _ icon: String) -> some View {
        HStack(spacing: 12) {
            Image(systemName: icon).font(.system(size: 18)).foregroundStyle(Tone.primary).frame(width: 26)
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(Typo.rowTitle).foregroundStyle(Tone.primary)
                Text(detail).font(Typo.caption).foregroundStyle(Tone.secondary)
            }
        }
    }

    private static let violet = LinearGradient(
        colors: [Color(red: 0.45, green: 0.2, blue: 0.95), Color(red: 0.12, green: 0.05, blue: 0.3)],
        startPoint: .topLeading, endPoint: .bottomTrailing
    )

    private func section<Content: View>(_ title: String, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(title).font(Typo.title).foregroundStyle(Tone.primary).padding(.horizontal, 20)
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(alignment: .top, spacing: 14) { content() }.padding(.horizontal, 20)
            }
            .defaultScrollAnchor(part == 1 ? .leading : .trailing)
        }
    }

    /// Aux dimensions d'iOS (iPhone de 6,1 pouces), un peu réduites pour tenir dans la page.
    private func sample<Content: View, Fond: View>(_ family: WidgetFamily, _ fond: Fond, @ViewBuilder content: (WidgetFamily) -> Content) -> some View {
        let size = family == .systemSmall ? CGSize(width: 158, height: 158) : CGSize(width: 338, height: family == .systemLarge ? 354 : 158)
        return content(family)
            .padding(16)
            .frame(width: size.width, height: size.height)
            .background(fond)
            .clipShape(RoundedRectangle(cornerRadius: 24, style: .continuous))
    }
}
