import ActivityKit
import AppIntents
import SwiftUI
import WidgetKit

/// Widgets de Sona : titre en cours, épinglés, dernières écoutes, mixes du jour, raccourcis (accueil et écran verrouillé), Live
/// Activities de l'écoute ensemble, des paroles, du minuteur et du compte à rebours d'une sortie.
///
/// Sans compte développeur, pas de données partagées avec l'app (« App Group ») : le widget les lui demande (`WidgetWire`).
/// Les vues sont dans `Sources/Shared/WidgetViews.swift`.
@main
struct SonaWidgetBundle: WidgetBundle {
    var body: some Widget {
        NowPlayingWidget()
        PinsWidget()
        RecentWidget()
        MixesWidget()
        ShortcutsWidget()
        RemotePCWidget()
        LockScreenWidget()
        LikeControl()
        RemoteToggleControl()
        RemoteNextControl()
        PartyLiveActivity()
        LyricsLiveActivity()
        SleepLiveActivity()
        ReleaseLiveActivity()
    }
}

// MARK: - Logo

/// Le logo de Sona (le même « S » que l'icône).
struct LogoShape: Shape {
    func path(in rect: CGRect) -> Path { SonaMark().path(in: rect) }
}

// MARK: - Raccourcis

private struct StaticEntry: TimelineEntry {
    let date: Date
}

private struct StaticProvider: TimelineProvider {
    func placeholder(in context: Context) -> StaticEntry { StaticEntry(date: .now) }
    func getSnapshot(in context: Context, completion: @escaping (StaticEntry) -> Void) { completion(StaticEntry(date: .now)) }
    func getTimeline(in context: Context, completion: @escaping (Timeline<StaticEntry>) -> Void) {
        // Rafraîchi à minuit.
        let midnight = Calendar.current.startOfDay(for: .now.addingTimeInterval(86_400))
        completion(Timeline(entries: [StaticEntry(date: .now)], policy: .after(midnight)))
    }
}

private let sonaGradient = LinearGradient(
    colors: [Color(red: 0.45, green: 0.2, blue: 0.95), Color(red: 0.12, green: 0.05, blue: 0.3)],
    startPoint: .topLeading, endPoint: .bottomTrailing
)

struct ShortcutsWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "sona.shortcuts", provider: StaticProvider()) { _ in
            WidgetFamilyReader { ShortcutsWidgetView(family: $0) }
                .containerBackground(for: .widget) { sonaGradient }
        }
        .configurationDisplayName("Raccourcis")
        .description("Recherche, exclus, reconnaissance, mode voiture… en un geste.")
        .supportedFamilies([.systemSmall, .systemMedium, .systemLarge])
    }
}

/// Donne sa taille à une vue partagée avec l'app (qui, elle, la choisit).
private struct WidgetFamilyReader<Content: View>: View {
    @Environment(\.widgetFamily) private var family
    @ViewBuilder let content: (WidgetFamily) -> Content

    var body: some View { content(family) }
}

// MARK: - Titre en cours, dernières écoutes, mixes

private struct SnapshotEntry: TimelineEntry {
    let date: Date
    let snapshot: WidgetSnapshot
}

private struct SnapshotProvider: TimelineProvider {
    func placeholder(in context: Context) -> SnapshotEntry { SnapshotEntry(date: .now, snapshot: WidgetSnapshot()) }

    func getSnapshot(in context: Context, completion: @escaping (SnapshotEntry) -> Void) {
        Task { completion(SnapshotEntry(date: .now, snapshot: await WidgetWire.load())) }
    }

    func getTimeline(in context: Context, completion: @escaping (Timeline<SnapshotEntry>) -> Void) {
        Task {
            let snapshot = await WidgetWire.load()
            var entries = [SnapshotEntry(date: .now, snapshot: snapshot)]
            // L'app prévient à chaque changement ; sans nouvelle après la fin du titre, c'est qu'elle a été fermée.
            if snapshot.playing, let start = snapshot.startedAt, let duration = snapshot.duration {
                let end = start.addingTimeInterval(duration + 10)
                if end > .now { entries.append(SnapshotEntry(date: end, snapshot: snapshot.stopped)) }
            }
            completion(Timeline(entries: entries, policy: .after(.now.addingTimeInterval(3_600))))
        }
    }
}

struct NowPlayingWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "sona.nowplaying", provider: SnapshotProvider()) { entry in
            WidgetFamilyReader { NowPlayingWidgetView(snapshot: entry.snapshot, family: $0) }
                .containerBackground(for: .widget) { WidgetBackdrop(tint: entry.snapshot.tint) }
                .widgetURL(URL(string: "encre://player"))
        }
        .configurationDisplayName("En lecture")
        .description("Le titre en cours, ses commandes et la suite.")
        .supportedFamilies([.systemSmall, .systemMedium, .systemLarge, .accessoryCircular, .accessoryRectangular, .accessoryInline])
    }
}

struct PinsWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "sona.pins", provider: SnapshotProvider()) { entry in
            WidgetFamilyReader { PinsWidgetView(items: entry.snapshot.pins, family: $0) }
                .containerBackground(for: .widget) { WidgetBackdrop() }
                .widgetURL(URL(string: "encre://library"))
        }
        .configurationDisplayName("Épinglés")
        .description("Tes quatre premiers épinglés : ouvre-les ou lance-les.")
        .supportedFamilies([.systemSmall, .systemMedium, .systemLarge])
    }
}

struct RecentWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "sona.recent", provider: SnapshotProvider()) { entry in
            WidgetFamilyReader { TilesWidgetView(title: "Écoutés récemment", items: entry.snapshot.recent, family: $0) }
                .containerBackground(for: .widget) { WidgetBackdrop() }
        }
        .configurationDisplayName("Écoutés récemment")
        .description("Touche une pochette pour la relancer.")
        .supportedFamilies([.systemSmall, .systemMedium, .systemLarge])
    }
}

struct MixesWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "sona.mixes", provider: SnapshotProvider()) { entry in
            WidgetFamilyReader { TilesWidgetView(title: "Faits pour toi", items: entry.snapshot.mixes, family: $0, single: true) }
                .containerBackground(for: .widget) { sonaGradient }
        }
        .configurationDisplayName("Faits pour toi")
        .description("Tes mixes du jour, à lancer d'un doigt.")
        .supportedFamilies([.systemSmall, .systemMedium, .systemLarge])
    }
}

// MARK: - Mon PC (Sona Connect)

/// Lecture/pause, précédent et suivant sur le PC piloté, sans ouvrir l'app.
/// Le widget ne connaît pas le titre en cours (voir plus haut) : juste les
/// commandes, exécutées par l'app.
struct RemotePCWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "sona.remote", provider: StaticProvider()) { _ in
            RemotePCView()
                .containerBackground(for: .widget) { sonaGradient }
        }
        .configurationDisplayName("Mon PC")
        .description("Lecture, pause, suivant et précédent sur le PC piloté dans « Appareils ».")
        .supportedFamilies([.systemSmall, .systemMedium])
    }
}

private struct RemotePCView: View {
    @Environment(\.widgetFamily) private var family

    var body: some View {
        VStack(alignment: .leading, spacing: family == .systemSmall ? 8 : 12) {
            HStack(spacing: 8) {
                Image(systemName: "laptopcomputer").font(.system(size: 15, weight: .semibold))
                Text("Mon PC").font(.system(size: 15, weight: .heavy))
                Spacer(minLength: 0)
                LogoShape().fill(.white.opacity(0.8)).frame(width: 16, height: 16)
            }
            .foregroundStyle(.white)
            Spacer(minLength: 0)
            HStack(spacing: family == .systemSmall ? 6 : 10) {
                button("backward.fill", "previous", size: 17)
                button("playpause.fill", "toggle", size: 22)
                button("forward.fill", "next", size: 17)
            }
        }
        .widgetURL(URL(string: "encre://devices"))
    }

    private func button(_ icon: String, _ command: String, size: CGFloat) -> some View {
        Button(intent: PCRemoteButtonIntent(command)) {
            Image(systemName: icon)
                .font(.system(size: size, weight: .bold))
                .foregroundStyle(.white)
                .frame(maxWidth: .infinity, minHeight: family == .systemSmall ? 46 : 56)
                .background(RoundedRectangle(cornerRadius: 14, style: .continuous).fill(.white.opacity(0.16)))
        }
        .buttonStyle(.plain)
    }
}

/// Écran verrouillé (à la place de la lampe ou de l'appareil photo), Centre de contrôle, bouton Action : le titre en cours
/// rejoint les favoris.
struct LikeControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: "sona.control.like") {
            ControlWidgetButton(action: LikeCurrentIntent()) {
                Label("Favori", systemImage: "heart.fill")
            }
        }
        .displayName("Ajouter aux favoris")
        .description("Le titre que joue Sona.")
    }
}

/// Centre de contrôle (et bouton Action) : lecture/pause sur le PC piloté.
struct RemoteToggleControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: "sona.control.pc.toggle") {
            ControlWidgetButton(action: PCRemoteButtonIntent("toggle")) {
                Label("Lecture/pause sur mon PC", systemImage: "playpause.fill")
            }
        }
        .displayName("Lecture/pause sur mon PC")
        .description("Sona Connect : le PC choisi dans « Appareils ».")
    }
}

/// Centre de contrôle : titre suivant sur le PC piloté.
struct RemoteNextControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: "sona.control.pc.next") {
            ControlWidgetButton(action: PCRemoteButtonIntent("next")) {
                Label("Suivant sur mon PC", systemImage: "forward.fill")
            }
        }
        .displayName("Suivant sur mon PC")
        .description("Sona Connect : le PC choisi dans « Appareils ».")
    }
}

// MARK: - Écran verrouillé

struct LockScreenWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "sona.lockscreen", provider: StaticProvider()) { _ in
            LockScreenView()
                .containerBackground(for: .widget) { Color.clear }
        }
        .configurationDisplayName("Sona")
        .description("Ouvre Sona ou l'écoute ensemble depuis l'écran verrouillé.")
        .supportedFamilies([.accessoryCircular, .accessoryRectangular])
    }
}

private struct LockScreenView: View {
    @Environment(\.widgetFamily) private var family

    var body: some View {
        if family == .accessoryCircular {
            ZStack {
                AccessoryWidgetBackground()
                LogoShape().fill(.white).padding(10)
            }
            .widgetURL(URL(string: "encre://player"))
        } else {
            HStack(spacing: 8) {
                LogoShape().fill(.white).frame(width: 26, height: 26)
                VStack(alignment: .leading, spacing: 1) {
                    Text("Écoute ensemble").font(.system(size: 14, weight: .bold))
                    Text("Sona").font(.system(size: 12)).opacity(0.8)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .widgetURL(URL(string: "encre://party"))
        }
    }
}

// MARK: - Live Activity : écoute ensemble

struct PartyLiveActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: PartyActivityAttributes.self) { context in
            PartyLockScreenView(context: context)
                .activityBackgroundTint(Color(red: 0.12, green: 0.05, blue: 0.3))
                .activitySystemActionForegroundColor(.white)
                .widgetURL(URL(string: "encre://party"))
        } dynamicIsland: { context in
            DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    Label("\(context.state.listeners)", systemImage: "person.2.fill")
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundStyle(.white)
                }
                DynamicIslandExpandedRegion(.trailing) {
                    Text(context.attributes.code)
                        .font(.system(size: 14, weight: .heavy, design: .rounded))
                        .foregroundStyle(.white.opacity(0.8))
                }
                DynamicIslandExpandedRegion(.center) {
                    VStack(spacing: 2) {
                        Text(context.state.title ?? "En attente d'un titre").font(.system(size: 15, weight: .bold)).lineLimit(1)
                        if let artist = context.state.artist {
                            Text(artist).font(.system(size: 13)).foregroundStyle(.secondary).lineLimit(1)
                        }
                    }
                }
                DynamicIslandExpandedRegion(.bottom) {
                    PartyProgress(state: context.state)
                }
            } compactLeading: {
                Image(systemName: context.state.paused ? "pause.fill" : "person.2.wave.2.fill")
                    .foregroundStyle(Color(red: 0.7, green: 0.55, blue: 1))
            } compactTrailing: {
                if let reaction = context.state.lastReaction {
                    Text(reaction)
                } else {
                    Text("\(context.state.listeners)").font(.system(size: 14, weight: .bold))
                }
            } minimal: {
                Image(systemName: "person.2.wave.2.fill").foregroundStyle(Color(red: 0.7, green: 0.55, blue: 1))
            }
            .widgetURL(URL(string: "encre://party"))
        }
    }
}

private struct PartyLockScreenView: View {
    let context: ActivityViewContext<PartyActivityAttributes>

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                LogoShape().fill(.white).frame(width: 20, height: 20)
                Text(context.attributes.isHost ? "Ta session d'écoute" : "Avec \(context.attributes.hostName)")
                    .font(.system(size: 13, weight: .semibold)).foregroundStyle(.white.opacity(0.8))
                Spacer()
                Label("\(context.state.listeners)", systemImage: "person.2.fill")
                    .font(.system(size: 13, weight: .semibold)).foregroundStyle(.white.opacity(0.8))
                if let reaction = context.state.lastReaction {
                    Text(reaction).font(.system(size: 18))
                }
            }
            VStack(alignment: .leading, spacing: 2) {
                Text(context.state.title ?? "En attente d'un titre")
                    .font(.system(size: 17, weight: .bold)).foregroundStyle(.white).lineLimit(1)
                if let artist = context.state.artist {
                    Text(artist).font(.system(size: 14)).foregroundStyle(.white.opacity(0.75)).lineLimit(1)
                }
            }
            PartyProgress(state: context.state)
        }
        .padding(16)
    }
}

private struct PartyProgress: View {
    let state: PartyActivityAttributes.ContentState

    var body: some View {
        if let start = state.startedAt, let duration = state.duration, duration > 0, !state.paused,
           start.addingTimeInterval(duration) > .now {
            ProgressView(timerInterval: start...start.addingTimeInterval(duration), countsDown: false) {
                EmptyView()
            } currentValueLabel: {
                EmptyView()
            }
            .tint(.white)
        } else if state.paused {
            Label("En pause", systemImage: "pause.fill").font(.system(size: 12, weight: .semibold)).foregroundStyle(.white.opacity(0.7))
        }
    }
}

// MARK: - Live Activity : paroles

private let lyricsAccent = Color(red: 0.7, green: 0.55, blue: 1)

struct LyricsLiveActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: LyricsActivityAttributes.self) { context in
            LyricsLockScreenView(state: context.state)
                .activityBackgroundTint(Color(red: 0.08, green: 0.04, blue: 0.2))
                .activitySystemActionForegroundColor(.white)
                .widgetURL(URL(string: "encre://player"))
        } dynamicIsland: { context in
            DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    LogoShape().fill(lyricsAccent).frame(width: 22, height: 22).padding(.leading, 4)
                }
                DynamicIslandExpandedRegion(.trailing) {
                    Image(systemName: context.state.paused ? "pause.fill" : "quote.bubble.fill")
                        .foregroundStyle(lyricsAccent).padding(.trailing, 4)
                }
                DynamicIslandExpandedRegion(.center) {
                    Text("\(context.state.title) · \(context.state.artist)")
                        .font(.system(size: 12, weight: .semibold)).foregroundStyle(.secondary).lineLimit(1)
                }
                DynamicIslandExpandedRegion(.bottom) {
                    VStack(spacing: 4) {
                        Text(context.state.line ?? context.state.title)
                            .font(.system(size: 17, weight: .bold)).foregroundStyle(.white)
                            .multilineTextAlignment(.center).lineLimit(2).minimumScaleFactor(0.8)
                        if let next = context.state.nextLine {
                            Text(next).font(.system(size: 13, weight: .medium)).foregroundStyle(.white.opacity(0.45)).lineLimit(1)
                        }
                        ActivityControls(paused: context.state.paused, liked: context.state.liked)
                    }
                    .frame(maxWidth: .infinity)
                    .contentTransition(.opacity)
                }
            } compactLeading: {
                TrackRing(state: context.state)
            } compactTrailing: {
                Text(context.state.line ?? context.state.title)
                    .font(.system(size: 12, weight: .semibold)).lineLimit(1)
                    .frame(maxWidth: 110)
            } minimal: {
                TrackRing(state: context.state)
            }
            .widgetURL(URL(string: "encre://player"))
        }
    }
}

/// L'avancée du titre en anneau, autour du logo : lisible dans la plus petite forme de la Dynamic Island.
private struct TrackRing: View {
    let state: LyricsActivityAttributes.ContentState

    var body: some View {
        ZStack {
            if let start = state.startedAt, let duration = state.duration, duration > 0, !state.paused,
               start.addingTimeInterval(duration) > .now {
                ProgressView(timerInterval: start...start.addingTimeInterval(duration), countsDown: false) { EmptyView() } currentValueLabel: { EmptyView() }
                    .progressViewStyle(.circular).tint(lyricsAccent)
                LogoShape().fill(lyricsAccent).frame(width: 9, height: 9)
            } else {
                Image(systemName: "pause.fill").foregroundStyle(lyricsAccent)
            }
        }
        .frame(width: 22, height: 22)
    }
}

/// Précédent, lecture, suivant, favori : sans ouvrir l'app.
private struct ActivityControls: View {
    let paused: Bool
    let liked: Bool

    var body: some View {
        HStack(spacing: 26) {
            button("backward.fill", "previous", "Titre précédent")
            button(paused ? "play.fill" : "pause.fill", "toggle", paused ? "Lecture" : "Pause", size: 21)
            button("forward.fill", "next", "Titre suivant")
            button(liked ? "heart.fill" : "heart", "like", liked ? "Retirer des favoris" : "Ajouter aux favoris")
        }
        .frame(maxWidth: .infinity)
    }

    private func button(_ icon: String, _ command: String, _ label: String, size: CGFloat = 17) -> some View {
        Button(intent: WidgetPlayerIntent(command)) {
            Image(systemName: icon).font(.system(size: size, weight: .bold)).foregroundStyle(.white).frame(width: 36, height: 30)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
    }
}

private struct LyricsLockScreenView: View {
    let state: LyricsActivityAttributes.ContentState

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                LogoShape().fill(.white).frame(width: 18, height: 18)
                Text("\(state.title) · \(state.artist)")
                    .font(.system(size: 13, weight: .semibold)).foregroundStyle(.white.opacity(0.75)).lineLimit(1)
                Spacer()
                if state.paused {
                    Image(systemName: "pause.fill").font(.system(size: 12)).foregroundStyle(.white.opacity(0.7))
                }
            }
            VStack(alignment: .leading, spacing: 4) {
                Text(state.line ?? "Paroles indisponibles pour ce titre")
                    .font(.system(size: state.line == nil ? 15 : 21, weight: .heavy))
                    .foregroundStyle(state.line == nil ? .white.opacity(0.6) : .white)
                    .lineLimit(2).minimumScaleFactor(0.75)
                if let next = state.nextLine {
                    Text(next).font(.system(size: 15, weight: .semibold)).foregroundStyle(.white.opacity(0.4)).lineLimit(1)
                }
            }
            .contentTransition(.opacity)
            if let start = state.startedAt, let duration = state.duration, duration > 0, !state.paused,
               start.addingTimeInterval(duration) > .now {
                ProgressView(timerInterval: start...start.addingTimeInterval(duration), countsDown: false) {
                    EmptyView()
                } currentValueLabel: {
                    EmptyView()
                }
                .tint(.white)
            }
            ActivityControls(paused: state.paused, liked: state.liked)
        }
        .padding(16)
    }
}


// MARK: - Live Activity : minuteur de sommeil

private let sleepAccent = Color(red: 0.55, green: 0.62, blue: 1)

/// Le temps qui reste, dessiné par le système : il avance seul.
private struct SleepTime: View {
    let state: SleepActivityAttributes.ContentState

    var body: some View {
        if let deadline = state.deadline, deadline > .now {
            Text(timerInterval: Date.now...deadline, countsDown: true).monospacedDigit()
        } else {
            Text(state.label)
        }
    }
}

private struct SleepButtons: View {
    let extendable: Bool

    var body: some View {
        HStack(spacing: 10) {
            if extendable { button("+15 min", "plus", "sleep-more") }
            button("Annuler", "xmark", "sleep-stop")
        }
    }

    private func button(_ title: String, _ icon: String, _ command: String) -> some View {
        Button(intent: WidgetPlayerIntent(command)) {
            Label(title, systemImage: icon).font(.system(size: 14, weight: .semibold)).foregroundStyle(.white)
                .frame(maxWidth: .infinity, minHeight: 36)
                .background(Capsule().fill(.white.opacity(0.16)))
        }
        .buttonStyle(.plain)
    }
}

struct SleepLiveActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: SleepActivityAttributes.self) { context in
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 8) {
                    Image(systemName: "moon.zzz.fill").foregroundStyle(sleepAccent)
                    Text("La musique s'arrête").font(.system(size: 13, weight: .semibold)).foregroundStyle(.white.opacity(0.75))
                    Spacer()
                    LogoShape().fill(.white.opacity(0.8)).frame(width: 16, height: 16)
                }
                SleepTime(state: context.state)
                    .font(.system(size: context.state.deadline == nil ? 22 : 38, weight: .heavy, design: .rounded)).foregroundStyle(.white)
                    .frame(maxWidth: .infinity, alignment: .leading)
                SleepButtons(extendable: context.state.deadline != nil)
            }
            .padding(16)
            .activityBackgroundTint(Color(red: 0.05, green: 0.06, blue: 0.16))
            .activitySystemActionForegroundColor(.white)
            .widgetURL(URL(string: "encre://player"))
        } dynamicIsland: { context in
            DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    Image(systemName: "moon.zzz.fill").font(.system(size: 20)).foregroundStyle(sleepAccent).padding(.leading, 4)
                }
                DynamicIslandExpandedRegion(.trailing) {
                    SleepTime(state: context.state).font(.system(size: 22, weight: .heavy, design: .rounded))
                        .multilineTextAlignment(.trailing).lineLimit(1).minimumScaleFactor(0.5).padding(.trailing, 4)
                }
                DynamicIslandExpandedRegion(.center) {
                    Text(context.state.title ?? "Minuteur de sommeil").font(.system(size: 13, weight: .semibold)).foregroundStyle(.secondary).lineLimit(1)
                }
                DynamicIslandExpandedRegion(.bottom) { SleepButtons(extendable: context.state.deadline != nil) }
            } compactLeading: {
                Image(systemName: "moon.zzz.fill").foregroundStyle(sleepAccent)
            } compactTrailing: {
                if context.state.deadline != nil {
                    SleepTime(state: context.state).font(.system(size: 13, weight: .bold)).multilineTextAlignment(.trailing).frame(width: 48)
                } else {
                    Text("Fin").font(.system(size: 13, weight: .bold))
                }
            } minimal: {
                Image(systemName: "moon.zzz.fill").foregroundStyle(sleepAccent)
            }
            .widgetURL(URL(string: "encre://player"))
        }
    }
}

// MARK: - Live Activity : sortie d'un album

private let releaseAccent = Color(red: 1, green: 0.62, blue: 0.35)

private func releaseURL(_ attributes: ReleaseActivityAttributes) -> URL? {
    URL(string: "encre://album?source=\(attributes.source)&id=\(attributes.albumID)")
}

/// Décompte dessiné par le système : il avance seul, app fermée.
private struct ReleaseTimer: View {
    let end: Date

    var body: some View {
        Text(timerInterval: Date.now...max(Date.now, end), countsDown: true, showsHours: true)
            .monospacedDigit()
    }
}

struct ReleaseLiveActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: ReleaseActivityAttributes.self) { context in
            ReleaseLockScreenView(attributes: context.attributes, released: context.isStale)
                .activityBackgroundTint(Color(red: 0.16, green: 0.06, blue: 0.04))
                .activitySystemActionForegroundColor(.white)
                .widgetURL(releaseURL(context.attributes))
        } dynamicIsland: { context in
            DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    LogoShape().fill(releaseAccent).frame(width: 22, height: 22).padding(.leading, 4)
                }
                DynamicIslandExpandedRegion(.trailing) {
                    Image(systemName: context.isStale ? "flame.fill" : "clock.fill")
                        .foregroundStyle(releaseAccent).padding(.trailing, 4)
                }
                DynamicIslandExpandedRegion(.center) {
                    Text("\(context.attributes.title) · \(context.attributes.artist)")
                        .font(.system(size: 12, weight: .semibold)).foregroundStyle(.secondary).lineLimit(1)
                }
                DynamicIslandExpandedRegion(.bottom) {
                    Group {
                        if context.isStale {
                            Text("Il est sorti 🔥").font(.system(size: 22, weight: .heavy))
                        } else {
                            ReleaseTimer(end: context.attributes.releaseAt)
                                .font(.system(size: 34, weight: .heavy, design: .rounded))
                        }
                    }
                    .foregroundStyle(.white)
                    .frame(maxWidth: .infinity)
                }
            } compactLeading: {
                Image(systemName: context.isStale ? "flame.fill" : "clock.fill").foregroundStyle(releaseAccent)
            } compactTrailing: {
                if context.isStale {
                    Text("Sorti").font(.system(size: 12, weight: .bold))
                } else {
                    ReleaseTimer(end: context.attributes.releaseAt)
                        .font(.system(size: 12, weight: .bold))
                        .frame(width: 56)
                }
            } minimal: {
                Image(systemName: context.isStale ? "flame.fill" : "clock.fill").foregroundStyle(releaseAccent)
            }
            .widgetURL(releaseURL(context.attributes))
        }
    }
}

private struct ReleaseLockScreenView: View {
    let attributes: ReleaseActivityAttributes
    let released: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                LogoShape().fill(.white).frame(width: 18, height: 18)
                Text(released ? "Vient de sortir" : "Sortie dans")
                    .font(.system(size: 13, weight: .semibold)).foregroundStyle(.white.opacity(0.75))
                Spacer()
                Image(systemName: released ? "flame.fill" : "clock.fill").font(.system(size: 13)).foregroundStyle(releaseAccent)
            }
            if released {
                Text("« \(attributes.title) » est sorti 🔥")
                    .font(.system(size: 22, weight: .heavy)).foregroundStyle(.white).lineLimit(2).minimumScaleFactor(0.75)
                Text("Touche pour l'écouter").font(.system(size: 14, weight: .semibold)).foregroundStyle(.white.opacity(0.6))
            } else {
                ReleaseTimer(end: attributes.releaseAt)
                    .font(.system(size: 44, weight: .heavy, design: .rounded))
                    .foregroundStyle(.white)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Text("\(attributes.title) · \(attributes.artist)")
                    .font(.system(size: 15, weight: .semibold)).foregroundStyle(.white.opacity(0.7)).lineLimit(1)
            }
        }
        .padding(16)
    }
}
