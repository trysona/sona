import AppIntents
import SwiftUI
import UIKit
import WidgetKit

// Les vues des widgets, partagées avec l'app : la page « Widgets » des réglages les montre telles quelles.

// MARK: - Morceaux communs

/// Une pochette reçue de l'app, ou le logo.
struct WidgetCover: View {
    let data: Data?
    var corner: CGFloat = 10

    var body: some View {
        Color.white.opacity(0.1)
            .overlay {
                if let data, let image = UIImage(data: data) {
                    Image(uiImage: image).resizable().widgetAccentedRenderingMode(.fullColor).scaledToFill()
                } else {
                    GeometryReader { box in
                        SonaMark().fill(.white.opacity(0.35)).padding(min(box.size.width, box.size.height) * 0.3)
                    }
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: corner, style: .continuous))
    }
}

/// Fond d'un widget : la couleur de la pochette, assombrie pour que le blanc se lise.
struct WidgetBackdrop: View {
    var tint: [Double]?

    var body: some View {
        if let tint, tint.count == 3 {
            LinearGradient(colors: [shade(tint, 0.62), shade(tint, 0.26)], startPoint: .top, endPoint: .bottom)
        } else {
            LinearGradient(colors: [Color(white: 0.15), Color(white: 0.05)], startPoint: .top, endPoint: .bottom)
        }
    }

    /// Une pochette claire est ramenée à la même obscurité qu'une sombre.
    private func shade(_ rgb: [Double], _ target: Double) -> Color {
        let top = max(rgb.max() ?? 0, 0.01)
        let factor = min(target / top, 1)
        return Color(red: rgb[0] * factor, green: rgb[1] * factor, blue: rgb[2] * factor)
    }
}

private struct PlayerButton: View {
    let icon: String
    let command: String
    let label: String
    var size: CGFloat = 18
    var filled = false
    /// Écran d'accueil teinté ou transparent : tout y devient blanc, une icône noire disparaîtrait dans son rond.
    @Environment(\.widgetRenderingMode) private var mode

    var body: some View {
        Button(intent: WidgetPlayerIntent(command)) {
            Image(systemName: icon)
                .font(.system(size: size, weight: .bold))
                .foregroundStyle(filled && mode == .fullColor ? .black : .white)
                .frame(width: size * 2.1, height: size * 2.1)
                .background { if filled { Circle().fill(.white.opacity(mode == .fullColor ? 1 : 0.25)) } }
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
    }
}

/// La barre avance toute seule tant que le titre joue.
struct WidgetProgress: View {
    let snapshot: WidgetSnapshot

    var body: some View {
        if let duration = snapshot.duration, duration > 0 {
            if snapshot.playing, let start = snapshot.startedAt, start.addingTimeInterval(duration) > .now {
                ProgressView(timerInterval: start...start.addingTimeInterval(duration), countsDown: false) { EmptyView() } currentValueLabel: { EmptyView() }
                    .tint(.white)
            } else {
                ProgressView(value: min(max(snapshot.position / duration, 0), 1)).tint(.white)
            }
        }
    }
}

// MARK: - En lecture

struct NowPlayingWidgetView: View {
    let snapshot: WidgetSnapshot
    let family: WidgetFamily

    private var title: String { snapshot.title ?? "Rien en lecture" }
    private var artist: String { snapshot.artist ?? "Lance ton mix du jour" }
    private var play: some View {
        PlayerButton(icon: snapshot.playing ? "pause.fill" : "play.fill", command: "toggle",
                     label: snapshot.playing ? "Pause" : "Lecture", size: family == .systemSmall ? 16 : 19, filled: true)
    }

    var body: some View {
        switch family {
        case .systemSmall: small
        case .systemLarge: large
        case .accessoryCircular: circular
        case .accessoryRectangular: rectangular
        case .accessoryInline:
            Label(snapshot.title.map { "\($0) · \(artist)" } ?? "Sona", systemImage: snapshot.playing ? "waveform" : "music.note")
        default: medium
        }
    }

    private var small: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(alignment: .top) {
                WidgetCover(data: snapshot.cover).frame(width: 68, height: 68)
                Spacer(minLength: 0)
                play
            }
            Spacer(minLength: 6)
            Text(title).font(.system(size: 15, weight: .bold)).lineLimit(2).minimumScaleFactor(0.85)
            Text(artist).font(.system(size: 13, weight: .medium)).foregroundStyle(.white.opacity(0.7)).lineLimit(1)
        }
        .foregroundStyle(.white)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
    }

    private func titles(_ size: CGFloat) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title).font(.system(size: size, weight: .bold)).lineLimit(1)
            Text(artist).font(.system(size: size - 3, weight: .medium)).foregroundStyle(.white.opacity(0.7)).lineLimit(1)
        }
        .foregroundStyle(.white)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var controls: some View {
        HStack(spacing: 0) {
            PlayerButton(icon: "backward.fill", command: "previous", label: "Titre précédent")
            Spacer(minLength: 0)
            play
            Spacer(minLength: 0)
            PlayerButton(icon: "forward.fill", command: "next", label: "Titre suivant")
            Spacer(minLength: 0)
            PlayerButton(icon: snapshot.liked ? "heart.fill" : "heart", command: "like",
                         label: snapshot.liked ? "Retirer des favoris" : "Ajouter aux favoris")
        }
    }

    private var medium: some View {
        HStack(spacing: 14) {
            WidgetCover(data: snapshot.cover, corner: 12).aspectRatio(1, contentMode: .fit)
            VStack(alignment: .leading, spacing: 8) {
                titles(16)
                WidgetProgress(snapshot: snapshot)
                Spacer(minLength: 0)
                controls
            }
        }
    }

    private var large: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 14) {
                WidgetCover(data: snapshot.cover, corner: 12).frame(width: 92, height: 92)
                VStack(alignment: .leading, spacing: 6) {
                    titles(17)
                    WidgetProgress(snapshot: snapshot)
                }
            }
            controls.padding(.horizontal, 8)
            let queue = snapshot.next.isEmpty ? snapshot.recent : snapshot.next
            Text(snapshot.next.isEmpty ? "Écoutés récemment" : "À suivre")
                .font(.system(size: 13, weight: .semibold)).foregroundStyle(.white.opacity(0.6))
            VStack(spacing: 7) {
                ForEach(queue.prefix(3)) { WidgetRow(item: $0) }
            }
            Spacer(minLength: 0)
        }
    }

    private var circular: some View {
        Button(intent: WidgetPlayerIntent("toggle")) {
            ZStack {
                AccessoryWidgetBackground()
                if snapshot.playing, let start = snapshot.startedAt, let duration = snapshot.duration, duration > 0,
                   start.addingTimeInterval(duration) > .now {
                    ProgressView(timerInterval: start...start.addingTimeInterval(duration), countsDown: false) { EmptyView() } currentValueLabel: { EmptyView() }
                        .progressViewStyle(.circular)
                }
                Image(systemName: snapshot.playing ? "pause.fill" : "play.fill").font(.system(size: 20, weight: .bold))
            }
        }
        .buttonStyle(.plain)
        .accessibilityLabel(snapshot.playing ? "Pause" : "Lecture")
    }

    private var rectangular: some View {
        HStack(spacing: 8) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.system(size: 15, weight: .bold)).lineLimit(1).widgetAccentable()
                Text(artist).font(.system(size: 13)).opacity(0.8).lineLimit(1)
                WidgetProgress(snapshot: snapshot)
            }
            Button(intent: WidgetPlayerIntent("next")) {
                Image(systemName: "forward.fill").font(.system(size: 17, weight: .bold)).frame(width: 30, height: 40)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Titre suivant")
        }
    }
}

private struct WidgetRow: View {
    let item: WidgetSnapshot.Item

    var body: some View {
        Button(intent: WidgetPlayIntent(item.id)) {
            HStack(spacing: 10) {
                WidgetCover(data: item.cover, corner: 7).frame(width: 40, height: 40)
                VStack(alignment: .leading, spacing: 1) {
                    Text(item.title).font(.system(size: 14, weight: .semibold)).lineLimit(1)
                    Text(item.subtitle).font(.system(size: 12)).foregroundStyle(.white.opacity(0.6)).lineLimit(1)
                }
                Spacer(minLength: 0)
                Image(systemName: "play.fill").font(.system(size: 12)).foregroundStyle(.white.opacity(0.6))
            }
            .foregroundStyle(.white)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}

// MARK: - Pochettes à lancer (dernières écoutes, mixes)

struct TilesWidgetView: View {
    let title: String
    let items: [WidgetSnapshot.Item]
    let family: WidgetFamily
    /// Une seule grande pochette dans le petit format (un mix), au lieu de quatre.
    var single = false

    var body: some View {
        Group {
            if items.isEmpty {
                VStack(spacing: 8) {
                    SonaMark().fill(.white.opacity(0.8)).frame(width: 30, height: 30)
                    Text("Ouvre Sona une fois pour remplir ce widget").font(.system(size: 13, weight: .medium)).multilineTextAlignment(.center)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if family == .systemSmall {
                if single, let item = items.first { hero(item) } else { grid(Array(items.prefix(4)), columns: 2, titled: false) }
            } else {
                VStack(alignment: .leading, spacing: 9) {
                    HStack {
                        Text(title).font(.system(size: 15, weight: .bold))
                        Spacer(minLength: 0)
                        SonaMark().fill(.white.opacity(0.8)).frame(width: 15, height: 15)
                    }
                    if family == .systemLarge {
                        if single { grid(Array(items.prefix(4)), columns: 2, titled: true) } else { grid(Array(items.prefix(9)), columns: 3, titled: false) }
                    } else {
                        grid(Array(items.prefix(4)), columns: 4, titled: true)
                    }
                }
            }
        }
        .foregroundStyle(.white)
    }

    private func hero(_ item: WidgetSnapshot.Item) -> some View {
        Button(intent: WidgetPlayIntent(item.id)) {
            VStack(alignment: .leading, spacing: 0) {
                HStack(alignment: .top) {
                    WidgetCover(data: item.cover).frame(width: 74, height: 74)
                    Spacer(minLength: 0)
                    Image(systemName: "play.fill").font(.system(size: 15, weight: .bold))
                        .frame(width: 34, height: 34).background(Circle().fill(.white.opacity(0.22)))
                }
                Spacer(minLength: 6)
                Text(item.title).font(.system(size: 16, weight: .bold)).lineLimit(1).minimumScaleFactor(0.8)
                Text(item.subtitle).font(.system(size: 12, weight: .medium)).foregroundStyle(.white.opacity(0.7)).lineLimit(1)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    /// Des lignes égales : les pochettes prennent la place qui reste, quel que soit l'iPhone.
    private func grid(_ shown: [WidgetSnapshot.Item], columns: Int, titled: Bool) -> some View {
        let rows = stride(from: 0, to: shown.count, by: columns).map { Array(shown[$0..<min($0 + columns, shown.count)]) }
        return VStack(spacing: 8) {
            ForEach(rows, id: \.first?.id) { row in
                HStack(alignment: .top, spacing: 8) {
                    ForEach(row) { tile($0, titled: titled) }
                    ForEach(0..<(columns - row.count), id: \.self) { _ in Color.clear.frame(maxWidth: .infinity) }
                }
            }
        }
        .frame(maxHeight: .infinity, alignment: .top)
    }

    private func tile(_ item: WidgetSnapshot.Item, titled: Bool) -> some View {
        Button(intent: WidgetPlayIntent(item.id)) {
            VStack(alignment: .leading, spacing: 4) {
                WidgetCover(data: item.cover).aspectRatio(1, contentMode: .fit)
                if titled { Text(item.title).font(.system(size: 11, weight: .semibold)).lineLimit(1) }
            }
            .frame(maxWidth: .infinity)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Écouter \(item.title)")
    }
}

// MARK: - Épinglés

/// Quatre épinglés, comme dans Musique : la pochette ouvre la page, son bouton lance l'écoute. Dans le petit format, iOS
/// n'accepte pas de lien par pochette : la toucher lance l'écoute.
struct PinsWidgetView: View {
    let items: [WidgetSnapshot.Item]
    let family: WidgetFamily

    var body: some View {
        Group {
            if items.isEmpty {
                VStack(spacing: 8) {
                    Image(systemName: "pin.fill").font(.system(size: 24, weight: .semibold)).foregroundStyle(.white.opacity(0.8))
                    Text(family == .systemSmall ? "Épingle tes favoris dans la bibliothèque" : "Dans ta bibliothèque, garde le doigt sur une playlist, un album ou un artiste, puis touche Épingler")
                        .font(.system(size: 13, weight: .medium)).multilineTextAlignment(.center)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                switch family {
                case .systemSmall: grid(columns: 2, spacing: 8) { cover($0, button: nil) }
                case .systemLarge: titled { grid(columns: 2, spacing: 12) { tile($0, button: 34, text: 14) } }
                default: titled { grid(columns: 4, spacing: 10) { tile($0, button: 24, text: 11) } }
                }
            }
        }
        .foregroundStyle(.white)
    }

    private func titled<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 9) {
            HStack(spacing: 6) {
                Image(systemName: "pin.fill").font(.system(size: 12, weight: .bold)).foregroundStyle(.white.opacity(0.7))
                Text("Épinglés").font(.system(size: 15, weight: .bold))
                Spacer(minLength: 0)
                SonaMark().fill(.white.opacity(0.8)).frame(width: 15, height: 15)
            }
            content()
        }
    }

    /// Les places vides restent vides : un seul épinglé garde la taille des autres.
    private func grid<Cell: View>(columns: Int, spacing: CGFloat, @ViewBuilder cell: @escaping (WidgetSnapshot.Item) -> Cell) -> some View {
        let shown = Array(items.prefix(4))
        return VStack(spacing: spacing) {
            ForEach(Array(stride(from: 0, to: 4, by: columns)), id: \.self) { row in
                HStack(alignment: .top, spacing: spacing) {
                    ForEach(row..<(row + columns), id: \.self) { at in
                        Group { if at < shown.count { cell(shown[at]) } else { Color.clear } }
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                    }
                }
            }
        }
    }

    private func tile(_ item: WidgetSnapshot.Item, button: CGFloat, text: CGFloat) -> some View {
        VStack(alignment: item.round == true ? .center : .leading, spacing: 5) {
            cover(item, button: button)
            Text(item.title).font(.system(size: text, weight: .semibold)).lineLimit(1)
                .frame(maxWidth: .infinity, alignment: item.round == true ? .center : .leading)
        }
    }

    @ViewBuilder
    private func cover(_ item: WidgetSnapshot.Item, button: CGFloat?) -> some View {
        let art = WidgetCover(data: item.cover, corner: item.round == true ? 200 : 10).aspectRatio(1, contentMode: .fit)
        if let button, let link = item.link.flatMap(URL.init(string:)) {
            Link(destination: link) { art }
                .accessibilityLabel("Ouvrir \(item.title)")
                .overlay(alignment: .bottomTrailing) {
                    Button(intent: WidgetPlayIntent(item.id)) {
                        Image(systemName: "play.fill").font(.system(size: button * 0.42, weight: .bold))
                            .frame(width: button, height: button)
                            .background(Circle().fill(.black.opacity(0.55)))
                            .padding(5)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Écouter \(item.title)")
                }
        } else {
            Button(intent: WidgetPlayIntent(item.id)) { art }.buttonStyle(.plain).accessibilityLabel("Écouter \(item.title)")
        }
    }
}

// MARK: - Raccourcis

struct ShortcutsWidgetView: View {
    let family: WidgetFamily

    private struct Shortcut: Identifiable {
        let title: String
        let icon: String
        let id: String
    }

    private static let all = [
        Shortcut(title: "Rechercher", icon: "magnifyingglass", id: "encre://search"),
        Shortcut(title: "Exclus", icon: "sparkles", id: "encre://exclusives"),
        Shortcut(title: "Reconnaître", icon: "waveform", id: "encre://shazam"),
        Shortcut(title: "Voiture", icon: "car.fill", id: "encre://car?play=1"),
        Shortcut(title: "Ensemble", icon: "person.2.wave.2.fill", id: "encre://party"),
        Shortcut(title: "Récap", icon: "chart.bar.fill", id: "encre://recap"),
        Shortcut(title: "Appareils", icon: "laptopcomputer", id: "encre://devices"),
        Shortcut(title: "Lecteur", icon: "play.circle.fill", id: "encre://player"),
    ]

    var body: some View {
        if family == .systemSmall {
            VStack(alignment: .leading, spacing: 6) {
                SonaMark().fill(.white).frame(width: 34, height: 34)
                Spacer(minLength: 0)
                Text("Écoute ensemble").font(.system(size: 15, weight: .bold)).foregroundStyle(.white)
                Text("Le même son, au même moment")
                    .font(.system(size: 11, weight: .medium)).foregroundStyle(.white.opacity(0.75)).lineLimit(2)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .widgetURL(URL(string: "encre://party"))
        } else {
            let columns = family == .systemLarge ? 2 : 4
            let shown = family == .systemLarge ? Self.all : Array(Self.all.prefix(4))
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 8) {
                    SonaMark().fill(.white).frame(width: 20, height: 20)
                    Text("Sona").font(.system(size: 16, weight: .heavy)).foregroundStyle(.white)
                }
                VStack(spacing: 8) {
                    ForEach(Array(stride(from: 0, to: shown.count, by: columns)), id: \.self) { at in
                        HStack(spacing: 8) {
                            ForEach(shown[at..<min(at + columns, shown.count)]) { shortcut($0.title, $0.icon, $0.id) }
                        }
                    }
                }
            }
        }
    }

    private func shortcut(_ title: String, _ icon: String, _ url: String) -> some View {
        Link(destination: URL(string: url)!) {
            VStack(spacing: 6) {
                Image(systemName: icon).font(.system(size: 20, weight: .semibold))
                Text(title).font(.system(size: 11, weight: .semibold)).lineLimit(1).minimumScaleFactor(0.7)
            }
            .foregroundStyle(.white)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(RoundedRectangle(cornerRadius: 14, style: .continuous).fill(.white.opacity(0.15)))
        }
    }
}
