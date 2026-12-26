import SwiftUI
import WidgetKit

/// Les widgets tels qu'ils sortent sur l'écran d'accueil, comment les poser, et ce que Sona montre dans la Dynamic Island.
struct WidgetsGuideView: View {
    /// Captures de la CI : 1 petit, 2 moyen, 3 grand ; 4 et 5, le bas de la page en moyen et en grand.
    private let part: Int
    @State private var size: WidgetFamily
    @ObservedObject private var feed = WidgetFeed.shared
    @AppStorage("encre.lyricsActivity") private var lyrics = false
    @AppStorage(SleepActivity.key) private var sleep = true

    init(part: Int = 1) {
        self.part = part
        _size = State(initialValue: part == 1 ? .systemSmall : part % 2 == 0 ? .systemMedium : .systemLarge)
    }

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
                Picker("Taille", selection: $size) {
                    Text("Petit").tag(WidgetFamily.systemSmall)
                    Text("Moyen").tag(WidgetFamily.systemMedium)
                    Text("Grand").tag(WidgetFamily.systemLarge)
                }
                .pickerStyle(.segmented)
                .padding(.horizontal, 20)
                if size == .systemSmall {
                    LazyVGrid(columns: [GridItem(.flexible(), spacing: 14), GridItem(.flexible(), spacing: 14)], spacing: 22) { samples }.padding(.horizontal, 20)
                } else {
                    VStack(spacing: 22) { samples }.padding(.horizontal, 20)
                }
            }
            .padding(.vertical, 16)
        }
        .defaultScrollAnchor(part > 3 ? .bottom : .top)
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

    @ViewBuilder
    private var samples: some View {
        let shown = feed.snapshot
        sample("En lecture", WidgetBackdrop(tint: shown.tint)) { NowPlayingWidgetView(snapshot: shown, family: size) }
        sample("Épinglés", WidgetBackdrop()) { PinsWidgetView(items: shown.pins, family: size) }
        sample("Écoutés récemment", WidgetBackdrop()) { TilesWidgetView(title: "Écoutés récemment", items: shown.recent, family: size) }
        sample("Faits pour toi", Self.violet) { TilesWidgetView(title: "Faits pour toi", items: shown.mixes, family: size, single: true) }
        sample("Raccourcis", Self.violet) { ShortcutsWidgetView(family: size) }
    }

    /// Aux proportions d'iOS.
    private func sample<Content: View, Fond: View>(_ name: String, _ fond: Fond, @ViewBuilder content: () -> Content) -> some View {
        VStack(spacing: 8) {
            Color.clear
                .aspectRatio(size == .systemSmall ? 1 : size == .systemMedium ? 338 / 158 : 338 / 354, contentMode: .fit)
                .overlay { content().padding(16) }
                .background(fond)
                .clipShape(RoundedRectangle(cornerRadius: 24, style: .continuous))
            Text(name).font(Typo.caption).foregroundStyle(Tone.secondary)
        }
    }
}
