import SwiftUI
import UIKit

/// Sonadump : le récap de l'année en story (noir, blanc, gris). `RecapView` garde la navigation ; ici, les écrans.
/// Une nouvelle édition : ajouter un cas dans `SonadumpTheme.theme(for:)`, la logique ne change pas.
struct SonadumpTheme {
    let name: String
    let badge: String
    let marquee: String
    let tagline: String

    static let white = Color(red: 245 / 255, green: 245 / 255, blue: 247 / 255)
    static let silver = Color(red: 210 / 255, green: 209 / 255, blue: 216 / 255)
    static let light = Color(red: 171 / 255, green: 171 / 255, blue: 178 / 255)
    static let grey = Color(red: 142 / 255, green: 142 / 255, blue: 147 / 255)
    static let dark = Color(red: 72 / 255, green: 72 / 255, blue: 77 / 255)
    static let ink = Color(red: 17 / 255, green: 17 / 255, blue: 17 / 255)

    static func theme(for year: Int) -> SonadumpTheme {
        switch year {
        default:
            SonadumpTheme(name: "Sonadump26", badge: "26", marquee: "SONADUMP26", tagline: "Ton année musicale, sans filtre.")
        }
    }

    static func title(_ size: CGFloat) -> Font { .custom("FamiljenGrotesk-Bold", size: size) }
    static func mono(_ size: CGFloat) -> Font { .system(size: size, weight: .medium, design: .monospaced) }
}

enum SonadumpScreen: Hashable {
    case intro, minutes, artist, tracks, hour, streak, pioneer, discoveries, sosie, sonotype, months, friends, share

    static let seconds: Double = 6.5

    /// Les écrans dans l'ordre ; ceux sans données sont sautés.
    static func all(_ recap: Recap, _ sd: Sonadump) -> [SonadumpScreen] {
        var screens: [SonadumpScreen] = [.intro, .minutes]
        if !recap.topArtists.isEmpty { screens.append(.artist) }
        if !recap.topTracks.isEmpty { screens.append(.tracks) }
        if sd.topHour != nil { screens.append(.hour) }
        if sd.streak.days >= 3 { screens.append(.streak) }
        if sd.pioneer != nil { screens.append(.pioneer) } else if sd.discoveredCount > 0 { screens.append(.discoveries) }
        if sd.sosieStatus != "unavailable" { screens.append(.sosie) }
        if sd.sonotype != nil { screens.append(.sonotype) }
        if !sd.monthlyTracks.isEmpty { screens.append(.months) }
        if recap.friendsRank != nil { screens.append(.friends) }
        screens.append(.share)
        return screens
    }

    /// Durée de l'écran : celui des minutes dure le temps de son échelle.
    @MainActor
    func duration(_ sd: Sonadump) -> Double {
        guard self == .minutes, !UIAccessibility.isReduceMotionEnabled else { return Self.seconds }
        let count = sd.minutesLadder.count
        return (0..<count).reduce(2.5) { $0 + SonadumpLadder.climb($1, of: count) + 0.8 }
    }
}

private let sdMonths = ["janvier", "février", "mars", "avril", "mai", "juin",
                        "juillet", "août", "septembre", "octobre", "novembre", "décembre"]
private let sdLocale = Locale(identifier: "fr_FR")

private func sdNumber(_ value: Int) -> String { value.formatted(.number.locale(sdLocale)) }

private func sdSpan(_ minutes: Int) -> String {
    if minutes < 60 { return "\(minutes) min" }
    let rest = minutes % 60
    return rest == 0 ? "\(minutes / 60) h" : "\(minutes / 60) h \(String(format: "%02d", rest))"
}

private func sdDay(_ iso: String?) -> String {
    let parts = (iso ?? "").split(separator: "-").compactMap { Int($0) }
    guard parts.count == 3, (1...12).contains(parts[1]) else { return "" }
    return "\(parts[2] == 1 ? "1er" : "\(parts[2])") \(sdMonths[parts[1] - 1])"
}

private func sdPlural(_ count: Int, _ word: String) -> String { "\(sdNumber(count)) \(word)\(count > 1 ? "s" : "")" }

// MARK: - Briques

/// Carte à ombre franche (aucun flou).
private struct SdCard: ViewModifier {
    var fill = SonadumpTheme.white
    var shadow = SonadumpTheme.silver

    func body(content: Content) -> some View {
        content
            .foregroundStyle(.black)
            .background {
                ZStack {
                    RoundedRectangle(cornerRadius: 14).fill(shadow).offset(x: 4, y: 4)
                    RoundedRectangle(cornerRadius: 14).fill(fill)
                }
            }
    }
}

private struct SdSticker: View {
    let text: String
    var tilt: Double = -3

    var body: some View {
        Text(text.uppercased())
            .font(SonadumpTheme.title(15))
            .padding(.horizontal, 14).padding(.vertical, 8)
            .modifier(SdCard(fill: SonadumpTheme.silver, shadow: SonadumpTheme.light))
            .rotationEffect(.degrees(tilt))
    }
}

private struct SdButtonLabel: View {
    let text: String
    var ghost = false

    var body: some View {
        if ghost {
            Text(text.uppercased()).font(SonadumpTheme.title(16)).foregroundStyle(SonadumpTheme.white)
                .padding(.horizontal, 22).frame(minHeight: 48)
                .overlay(RoundedRectangle(cornerRadius: 14).stroke(SonadumpTheme.white, lineWidth: 2))
        } else {
            Text(text.uppercased()).font(SonadumpTheme.title(16))
                .padding(.horizontal, 22).frame(minHeight: 48)
                .modifier(SdCard())
        }
    }
}

private func sdTitle(_ text: String, size: CGFloat = 44, color: Color = SonadumpTheme.white) -> some View {
    Text(text.uppercased())
        .font(.custom("FamiljenGrotesk-Bold", fixedSize: size))
        .foregroundStyle(color)
        .multilineTextAlignment(.center)
        .lineLimit(5)
        .minimumScaleFactor(0.4)
        .accessibilityAddTraits(.isHeader)
}

private func sdLead(_ text: String) -> some View {
    Text(text).font(SonadumpTheme.title(20)).foregroundStyle(SonadumpTheme.white).multilineTextAlignment(.center)
}

private func sdNote(_ text: String) -> some View {
    Text(text).font(.system(size: 14, weight: .medium)).foregroundStyle(SonadumpTheme.light).multilineTextAlignment(.center)
}

private func sdLabel(_ text: String) -> some View {
    Text(text.uppercased()).font(SonadumpTheme.mono(13)).tracking(1.5).foregroundStyle(SonadumpTheme.light)
        .multilineTextAlignment(.center)
}

// MARK: - L'échelle des minutes

struct SonadumpLadder: View {
    let steps: [Sonadump.Step]
    let perDay: Int
    let percentile: Int?

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var shown = 0
    @State private var step: Sonadump.Step?
    @State private var done = false
    @State private var flash: Double = 0
    @State private var shake: CGFloat = 0

    /// Montées de 0,5 s (première) à 1,3 s (dernière).
    static func climb(_ index: Int, of count: Int) -> Double {
        count > 1 ? 0.5 + 0.8 * Double(index) / Double(count - 1) : 1.3
    }

    var body: some View {
        let intensity = step?.intensity ?? 0
        VStack(spacing: 14) {
            Spacer()
            sdLabel("Ton temps d’écoute")
            Text(sdNumber(shown))
                .font(.custom("FamiljenGrotesk-Bold", fixedSize: 82))
                .monospacedDigit()
                .lineLimit(1).minimumScaleFactor(0.5)
                .foregroundStyle(Color(white: 0.56 + 0.44 * intensity))
                .shadow(color: .white.opacity(0.7 * intensity), radius: 24 * intensity)
            sdLabel("minutes")
            Text(step?.phrase ?? " ")
                .font(.custom("FamiljenGrotesk-Bold", fixedSize: 20 + 14 * intensity))
                .foregroundStyle(SonadumpTheme.white)
                .multilineTextAlignment(.center)
            if done {
                VStack(spacing: 4) {
                    Text("Ça fait \(sdSpan(perDay)) par jour.").font(SonadumpTheme.title(17))
                    if let percentile {
                        Text("Plus que \(percentile) % des auditeurs Sona.").font(.system(size: 14, weight: .medium))
                    }
                }
                .padding(14)
                .modifier(SdCard())
            } else {
                sdLabel("ça continue…")
            }
            Spacer()
        }
        .frame(maxWidth: .infinity)
        .offset(x: shake)
        .overlay(Color.white.opacity(flash).ignoresSafeArea().allowsHitTesting(false).accessibilityHidden(true))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(sdNumber(steps.last?.minutes ?? 0)) minutes. \(steps.last?.phrase ?? "")")
        .task { await run() }
    }

    private func run() async {
        if reduceMotion {
            step = steps.last
            shown = steps.last?.minutes ?? 0
            done = true
            return
        }
        var from = 0
        for (index, next) in steps.enumerated() {
            let frames = max(1, Int(Self.climb(index, of: steps.count) * 30))
            for frame in 1...frames {
                try? await Task.sleep(for: .milliseconds(33))
                if Task.isCancelled { return }
                let x = Double(frame) / Double(frames)
                shown = from + Int(Double(next.minutes - from) * (1 - pow(1 - x, 3)))
            }
            arrive(next, last: index == steps.count - 1)
            from = next.minutes
            try? await Task.sleep(for: .milliseconds(800))
            if Task.isCancelled { return }
        }
    }

    private func arrive(_ next: Sonadump.Step, last: Bool) {
        let intensity = next.intensity
        step = next
        shown = next.minutes
        done = last
        UIImpactFeedbackGenerator(style: intensity >= 0.85 ? .heavy : intensity >= 0.5 ? .medium : .light)
            .impactOccurred(intensity: max(0.3, intensity))
        flash = last ? 0.9 : 0.08 + 0.4 * intensity * intensity
        withAnimation(.easeOut(duration: last ? 0.7 : 0.32)) { flash = 0 }
        if intensity >= 0.6 {
            shake = intensity >= 0.85 ? 9 : 4
            withAnimation(.interpolatingSpring(stiffness: 900, damping: 8)) { shake = 0 }
        }
    }
}

// MARK: - Les écrans

struct SonadumpScreenView: View {
    let screen: SonadumpScreen
    let recap: Recap
    let sd: Sonadump
    let shareImage: UIImage?
    /// La file d'écoute reprend la main : la bande-son se tait pour de bon.
    let handOver: () -> Void
    let next: () -> Void

    @State private var helloState: String?
    @State private var helloError: String?
    @State private var showShared = false
    @State private var activated = false

    private var theme: SonadumpTheme { SonadumpTheme.theme(for: sd.year) }

    var body: some View {
        switch screen {
        case .minutes:
            SonadumpLadder(steps: sd.minutesLadder, perDay: sd.minutesPerDay, percentile: sd.listenersPercentile)
        default:
            VStack(spacing: 18) {
                Spacer(minLength: 0)
                content
                Spacer(minLength: 0)
            }
            .frame(maxWidth: .infinity)
        }
    }

    @ViewBuilder
    private var content: some View {
        switch screen {
        case .intro: intro
        case .minutes: EmptyView()
        case .artist: artist
        case .tracks: tracks
        case .hour: hour
        case .streak: streak
        case .pioneer: pioneer
        case .discoveries: discoveries
        case .sosie: sosie
        case .sonotype: sonotype
        case .months: months
        case .friends: friends
        case .share: share
        }
    }

    @ViewBuilder
    private var intro: some View {
        sdLabel(theme.marquee)
        VStack(spacing: 4) {
            sdTitle("Sona", size: 92)
            Text("DUMP").font(.custom("FamiljenGrotesk-Bold", fixedSize: 92))
                .lineLimit(1).minimumScaleFactor(0.5)
                .padding(.horizontal, 12)
                .modifier(SdCard(fill: SonadumpTheme.silver, shadow: SonadumpTheme.light))
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Sonadump")
        Text(theme.badge).font(SonadumpTheme.title(34)).foregroundStyle(.black)
            .frame(width: 78, height: 78).background(Circle().fill(SonadumpTheme.white))
            .accessibilityHidden(true)
        sdLead(theme.tagline)
        Button(action: next) { SdButtonLabel(text: "Touche pour lancer →") }
    }

    @ViewBuilder
    private var artist: some View {
        if let art = recap.topArtists.first {
            SdSticker(text: "Ton n°1", tilt: -5)
            sdTitle(art.name, color: SonadumpTheme.silver)
            ArtistPicture(source: art.source, id: art.sourceId, fallback: art.coverURL, picture: art.pictureURL)
                .frame(width: 210, height: 210)
                .clipShape(Circle())
                .grayscale(1)
                .overlay(Circle().stroke(SonadumpTheme.dark, lineWidth: 14))
                .accessibilityHidden(true)
            Text("\(sdPlural(art.plays, "écoute")) · \(art.minutes >= 60 ? "\(Int((Double(art.minutes) / 60).rounded())) h" : "\(art.minutes) min") ensemble")
                .font(SonadumpTheme.title(17))
                .padding(14)
                .modifier(SdCard())
        }
    }

    @ViewBuilder
    private var tracks: some View {
        sdTitle("Tes 5 titres", size: 38)
        ForEach(Array(recap.topTracks.prefix(5).enumerated()), id: \.offset) { index, track in
            HStack(spacing: 12) {
                Text("\(index + 1)").font(SonadumpTheme.title(22)).frame(width: 26)
                VStack(alignment: .leading, spacing: 2) {
                    Text(track.name).font(SonadumpTheme.title(17)).lineLimit(1)
                    Text(track.subtitle ?? "").font(.system(size: 13, weight: .medium)).lineLimit(1)
                }
                Spacer(minLength: 6)
                Text(sdPlural(track.plays, "écoute")).font(SonadumpTheme.mono(11))
            }
            .padding(.horizontal, 14).padding(.vertical, 11)
            .modifier(SdCard(fill: index == 0 ? SonadumpTheme.silver : SonadumpTheme.white,
                             shadow: index == 0 ? SonadumpTheme.light : SonadumpTheme.silver))
            .accessibilityElement(children: .combine)
        }
        if let favourite = recap.favouriteTrack, !favourite.sourceId.isEmpty {
            Button {
                handOver()
                PlayerManager.shared.play(favourite, context: [favourite], name: theme.name)
            } label: { SdButtonLabel(text: "Écouter ton titre préféré") }
        }
    }

    @ViewBuilder
    private var hour: some View {
        let peak = sd.topHour ?? 0
        let highest = max(1, sd.hourHistogram.max() ?? 1)
        sdTitle(hourTitle(peak), size: 38, color: SonadumpTheme.light)
        SdSticker(text: "Pic : \(peak) h", tilt: 4)
        HStack(alignment: .bottom, spacing: 3) {
            ForEach(Array(sd.hourHistogram.enumerated()), id: \.offset) { index, minutes in
                Capsule().fill(index == peak ? SonadumpTheme.white : SonadumpTheme.dark)
                    .frame(maxWidth: .infinity)
                    .frame(height: max(5, 160 * CGFloat(minutes) / CGFloat(highest)))
            }
        }
        .frame(height: 160, alignment: .bottom)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Tes minutes d’écoute selon l’heure, avec un pic à \(peak) heures")
        HStack {
            ForEach(["0 h", "6 h", "12 h", "18 h", "23 h"], id: \.self) { mark in
                sdLabel(mark)
                if mark != "23 h" { Spacer() }
            }
        }
        .accessibilityHidden(true)
        if let session = sd.longestSession {
            sdLead("Ton record : \(sdSpan(session.minutes)) d’affilée le \(sdDay(session.date)).")
        }
    }

    private func hourTitle(_ hour: Int) -> String {
        if hour >= 22 || hour < 5 { return "T’es un oiseau de nuit" }
        if hour < 12 { return "T’es un oiseau du matin" }
        if hour < 18 { return "T’es un oiseau de l’après-midi" }
        return "T’es un oiseau du soir"
    }

    @ViewBuilder
    private var streak: some View {
        sdTitle("\(sd.streak.days)", size: 130, color: SonadumpTheme.silver)
        sdTitle("jours d’affilée", size: 36, color: SonadumpTheme.silver)
        sdLabel("du \(sdDay(sd.streak.start)) au \(sdDay(sd.streak.end))")
        calendar
    }

    /// Les 15 dernières semaines, en colonnes de 7 jours.
    private var calendar: some View {
        let days = Array(sd.dailyMinutes.suffix(105))
        let played = sd.dailyMinutes.map(\.minutes).filter { $0 > 0 }.sorted()
        let top = max(1, played.isEmpty ? 1 : played[Int(Double(played.count - 1) * 0.9)])
        return LazyHGrid(rows: Array(repeating: GridItem(.fixed(14), spacing: 4), count: 7), spacing: 4) {
            ForEach(Array(days.enumerated()), id: \.offset) { _, day in
                let level = day.minutes == 0 ? 0 : min(4, Int((Double(day.minutes) / Double(top) * 4).rounded(.up)))
                RoundedRectangle(cornerRadius: 3)
                    .fill(level == 0 ? SonadumpTheme.dark : Color(white: 0.5 + 0.115 * Double(level)))
                    .frame(width: 14, height: 14)
            }
        }
        .frame(height: 122)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Calendrier de tes écoutes des 15 dernières semaines")
    }

    @ViewBuilder
    private var pioneer: some View {
        if let found = sd.pioneer {
            sdTitle("T’étais là avant tout le monde.", size: 38)
            HStack(alignment: .bottom, spacing: 10) {
                ForEach(Array([0.18, 0.26, 0.38, 0.55, 0.76, 1].enumerated()), id: \.offset) { index, value in
                    RoundedRectangle(cornerRadius: 8)
                        .fill(index == 5 ? SonadumpTheme.white : SonadumpTheme.silver)
                        .frame(width: 34, height: 140 * value)
                }
            }
            .accessibilityHidden(true)
            sdLead("Tu écoutais \(found.artist) bien avant que \(sdNumber(found.listenersNow)) personnes l’écoutent sur Sona.")
            sdLabel("\(sdPlural(sd.discoveredCount, "découverte")) cette année")
            if let percentile = sd.pioneerPercentile {
                SdSticker(text: "Top \(percentile) % des découvreurs", tilt: 3)
            }
        }
    }

    @ViewBuilder
    private var discoveries: some View {
        SdSticker(text: "Découvertes")
        sdTitle("\(sd.discoveredCount)", size: 130, color: SonadumpTheme.light)
        sdLead("nouveaux artistes cette année")
        ForEach(Array(recap.discoveries.prefix(4).enumerated()), id: \.offset) { _, item in
            Text(item.name).font(SonadumpTheme.title(17)).lineLimit(1)
                .padding(.horizontal, 16).padding(.vertical, 9)
                .modifier(SdCard())
        }
    }

    @ViewBuilder
    private var sosie: some View {
        SdSticker(text: "Ton sosie musical", tilt: -4)
        if sd.sosieStatus == "disabled" {
            sdTitle("Active le sosie musical pour trouver quelqu’un qui écoute comme toi", size: 30, color: SonadumpTheme.silver)
            sdNote("Désactivé tant que tu ne le choisis pas. Jamais d’adresse, jamais ton pseudo sans ton accord.")
            sdNote("Ton pourcentage de goûts en commun est comparé à d’autres utilisateurs qui ont aussi activé l’option. Ta ville approximative n’est montrée qu’à ton sosie, et seulement s’il a activé l’option lui aussi.")
            if activated {
                sdLead("C’est activé. Reviens un peu plus tard.")
            } else {
                Button { Task { await activate() } } label: { SdButtonLabel(text: "Activer") }
            }
        } else if let twin = sd.sosie, sd.sosieStatus == "ready" {
            ZStack {
                Circle().fill(SonadumpTheme.silver).frame(width: 110, height: 110).offset(x: -36)
                Circle().fill(SonadumpTheme.grey.opacity(0.9)).frame(width: 110, height: 110).offset(x: 36)
            }
            .accessibilityHidden(true)
            sdTitle("\(twin.percent) %", size: 76, color: SonadumpTheme.silver)
            sdLead("de goûts en commun")
            sdNote("Quelqu’un, quelque part, écoute comme toi.")
            if let place = place(twin) {
                VStack(spacing: 2) {
                    Label(place, systemImage: "mappin.circle.fill").font(SonadumpTheme.title(16))
                    Text("Position floue, jamais d’adresse.").font(SonadumpTheme.mono(11))
                }
                .padding(12)
                .modifier(SdCard())
            }
            if (helloState ?? twin.state) == "friends" {
                sdLead("Vous êtes amis : \(twin.displayName ?? "")")
            } else {
                let canSay = helloState == nil && twin.canSayHello
                Button { Task { await sayHello() } } label: { SdButtonLabel(text: canSay ? "Lui dire coucou" : "Coucou envoyé") }
                    .disabled(!canSay)
            }
            Button { showShared.toggle() } label: { SdButtonLabel(text: "Ses titres", ghost: true) }
            if showShared {
                sdNote("Vous écoutez tous les deux : \(twin.sharedArtists.joined(separator: ", "))")
            }
            if let helloError { sdNote(helloError) }
        } else if sd.sosieStatus == "not_enough_people" {
            sdLead(sd.sosieMessage ?? "")
        } else if sd.sosieStatus == "computing" {
            sdLead("On cherche ton sosie. Reviens un peu plus tard.")
        } else {
            sdLead("Personne n’écoute assez comme toi pour l’instant.")
        }
    }

    private func place(_ twin: Sonadump.Twin) -> String? {
        if let area = twin.area { return area }
        return twin.country.flatMap { sdLocale.localizedString(forRegionCode: $0) }
    }

    private func activate() async {
        do {
            _ = try await APIClient.shared.updateSettings(sosieEnabled: true)
            activated = true
        } catch {
            helloError = error.localizedDescription
        }
    }

    private func sayHello() async {
        do {
            helloState = try await APIClient.shared.sosieHello()
        } catch {
            helloError = error.localizedDescription
        }
    }

    @ViewBuilder
    private var sonotype: some View {
        if let type = sd.sonotype {
            SdSticker(text: "Ton Sonotype", tilt: 4)
            Image(systemName: "moon.stars.fill").font(.system(size: 88)).foregroundStyle(SonadumpTheme.silver)
                .accessibilityHidden(true)
            sdTitle(type.name, size: 40)
            sdLead(type.description)
            HStack(spacing: 10) {
                ForEach(type.tags, id: \.self) { tag in
                    Text(tag).font(SonadumpTheme.title(14)).lineLimit(1).minimumScaleFactor(0.6)
                        .padding(.horizontal, 12).padding(.vertical, 9)
                        .modifier(SdCard())
                }
            }
        }
    }

    @ViewBuilder
    private var months: some View {
        sdTitle("Un titre par mois.", size: 36, color: SonadumpTheme.light)
        LazyVGrid(columns: [GridItem(.flexible(), spacing: 10), GridItem(.flexible())], spacing: 10) {
            ForEach(sd.monthlyTracks, id: \.month) { item in
                VStack(alignment: .leading, spacing: 2) {
                    Text(sdMonths[max(0, min(11, item.month - 1))].uppercased()).font(SonadumpTheme.mono(10))
                    Text(item.title).font(SonadumpTheme.title(14)).lineLimit(1)
                    Text(item.artist).font(.system(size: 12, weight: .medium)).lineLimit(1)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(10)
                .modifier(SdCard())
                .accessibilityElement(children: .combine)
            }
        }
    }

    @ViewBuilder
    private var friends: some View {
        if let rank = recap.friendsRank {
            SdSticker(text: "Parmi tes amis")
            Text("\(rank.rank)\(rank.rank == 1 ? "er" : "e")")
                .font(.custom("FamiljenGrotesk-Bold", fixedSize: 120)).foregroundStyle(SonadumpTheme.silver)
            sdLead("sur \(rank.total) au temps d’écoute")
        }
    }

    @ViewBuilder
    private var share: some View {
        if let shareImage {
            Image(uiImage: shareImage).resizable().scaledToFit()
                .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
                .accessibilityLabel("Ta carte \(theme.name) à partager")
            ShareLink(item: Image(uiImage: shareImage), preview: SharePreview("Mon \(theme.name)", image: Image(uiImage: shareImage))) {
                SdButtonLabel(text: "Partager en story")
            }
        } else {
            SonadumpShareCard(recap: recap, sd: sd)
        }
    }
}

// MARK: - Carte à partager

/// Format story 9:16. Jamais le nom ni la zone du sosie.
struct SonadumpShareCard: View {
    let recap: Recap
    let sd: Sonadump

    private var rows: [(String, String)] {
        var rows: [(String, String)] = []
        if let artist = recap.topArtists.first { rows.append(("Artiste n°1", artist.name)) }
        if let track = recap.topTracks.first { rows.append(("Titre n°1", track.name)) }
        rows.append(("Minutes", sdNumber(recap.minutes)))
        if let type = sd.sonotype { rows.append(("Sonotype", type.name)) }
        if let twin = sd.sosie { rows.append(("Sosie", "\(twin.percent) % en commun")) }
        return rows
    }

    var body: some View {
        let theme = SonadumpTheme.theme(for: sd.year)
        VStack(alignment: .leading, spacing: 18) {
            HStack(alignment: .center) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("SONA").font(.custom("FamiljenGrotesk-Bold", fixedSize: 60)).foregroundStyle(SonadumpTheme.white)
                    Text("DUMP").font(.custom("FamiljenGrotesk-Bold", fixedSize: 60))
                        .padding(.horizontal, 8)
                        .modifier(SdCard(fill: SonadumpTheme.silver, shadow: SonadumpTheme.light))
                }
                Spacer()
                Text(theme.badge).font(.custom("FamiljenGrotesk-Bold", fixedSize: 34)).foregroundStyle(.black)
                    .frame(width: 70, height: 70).background(Circle().fill(SonadumpTheme.white))
            }
            VStack(alignment: .leading, spacing: 10) {
                Text("MON \(theme.name.uppercased())").font(.custom("FamiljenGrotesk-Bold", fixedSize: 20))
                ForEach(rows, id: \.0) { title, value in
                    VStack(alignment: .leading, spacing: 1) {
                        Text(title.uppercased()).font(SonadumpTheme.mono(10)).foregroundStyle(SonadumpTheme.dark)
                        Text(value).font(.custom("FamiljenGrotesk-Bold", fixedSize: 23)).foregroundStyle(SonadumpTheme.ink).lineLimit(1)
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(20)
            .modifier(SdCard())
            Spacer(minLength: 0)
            Text("trysona.fr").font(SonadumpTheme.mono(13)).foregroundStyle(SonadumpTheme.light)
        }
        .padding(26)
        .frame(width: 360, height: 640)
        .background(Color.black)
    }
}
