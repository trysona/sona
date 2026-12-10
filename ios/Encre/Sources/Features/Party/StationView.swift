import SwiftUI

/// Les stations publiques : la liste, puis la salle (direct, votes, discussion, note du titre).
struct StationsView: View {
    @ObservedObject private var station = StationManager.shared
    @State private var list: [StationSummary] = []
    @State private var events: [Soiree] = []

    var body: some View {
        if let state = station.state {
            if let soiree = state.soiree {
                SoireeRoom(state: state, soiree: soiree)
            } else {
                StationRoom(state: state)
            }
        } else {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    ForEach(events) { event in
                        Button { Task { await station.join(code: event.code ?? "") } } label: { SoireeCard(soiree: event) }
                            .buttonStyle(.pressable(scale: 0.98))
                    }
                    Text("Ouvertes à tous, en direct 24 h/24. On n'y passe pas les titres tout seul : on vote.")
                        .font(Typo.body)
                        .foregroundStyle(Tone.secondary)
                    ForEach(list) { summary in
                        Button { Task { await station.join(code: summary.code) } } label: {
                            HStack(spacing: 14) {
                                Artwork(url: summary.track?.coverURL, cornerRadius: 12).frame(width: 64, height: 64)
                                VStack(alignment: .leading, spacing: 3) {
                                    Text(summary.name).font(Typo.headline).foregroundStyle(Tone.primary)
                                    Text(summary.track.map { "\($0.title) · \($0.artist)" } ?? "Ouverture du répertoire…")
                                        .font(Typo.rowSubtitle).foregroundStyle(Tone.secondary).lineLimit(1)
                                    Text("En direct · \(summary.listeners) à l'écoute").font(Typo.caption).foregroundStyle(Tone.tertiary)
                                }
                                Spacer()
                            }
                            .padding(12)
                            .background(RoundedRectangle(cornerRadius: 18, style: .continuous).fill(Tone.surface))
                        }
                        .buttonStyle(.pressable(scale: 0.98))
                    }
                    if let error = station.errorMessage {
                        Text(error).font(Typo.rowSubtitle).foregroundStyle(Tone.danger)
                    }
                }
                .padding(20)
            }
            .task {
                while !Task.isCancelled {
                    list = (try? await APIClient.shared.stations()) ?? list
                    events = (try? await APIClient.shared.soirees()) ?? events
                    try? await Task.sleep(for: .seconds(5))
                }
            }
        }
    }
}

private struct StationRoom: View {
    let state: StationState
    @ObservedObject private var station = StationManager.shared
    @EnvironmentObject private var player: PlayerManager
    @State private var floating: [FloatingReaction] = []
    @State private var picking = false

    private let emojis = ["🔥", "❤️", "😂", "🙌", "💃", "🎉"]

    var body: some View {
        ZStack(alignment: .bottom) {
            ScrollView {
                VStack(alignment: .leading, spacing: 22) {
                    if let track = state.track {
                        nowPlaying(track)
                        TrackRating(track: track).id(track.id)
                    } else {
                        Text("Le répertoire se charge, la station démarre dans un instant…").foregroundStyle(Tone.secondary)
                    }
                    reactions
                    votes
                    if let error = station.errorMessage {
                        Text(error).font(Typo.rowSubtitle).foregroundStyle(Tone.danger)
                    }
                    LiveChat(code: state.code, messages: state.messages, canWrite: state.canParticipate) { await station.send("chat", ["text": $0]) }
                    Button(role: .destructive) { Task { await station.leave() } } label: {
                        Text("Quitter la station")
                            .font(Typo.headline)
                            .foregroundStyle(Tone.danger)
                            .frame(maxWidth: .infinity)
                            .frame(height: 50)
                            .background(RoundedRectangle(cornerRadius: 14, style: .continuous).fill(Tone.surface))
                    }
                    .buttonStyle(.pressable)
                }
                .padding(20)
            }
            ForEach(floating) { FloatingEmoji(reaction: $0) }
        }
        .onChange(of: station.freshReactions) { _, new in
            floating.append(contentsOf: new.map { FloatingReaction(emoji: $0.emoji, by: $0.by) })
            if floating.count > 20 { floating.removeFirst(floating.count - 20) }
        }
        .sheet(isPresented: $picking) { StationPicker(code: state.code) }
    }

    private func nowPlaying(_ track: Track) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("\(state.name.uppercased()) · EN DIRECT · \(state.listeners) À L'ÉCOUTE")
                .font(Typo.caption).tracking(1).foregroundStyle(Tone.secondary)
            HStack(spacing: 14) {
                Artwork(url: track.coverURL, cornerRadius: 12).frame(width: 84, height: 84)
                VStack(alignment: .leading, spacing: 4) {
                    Text(track.title).font(Typo.headline).foregroundStyle(Tone.primary).lineLimit(2)
                    Text(track.artist).font(Typo.rowSubtitle).foregroundStyle(Tone.secondary).lineLimit(1)
                }
            }
            HStack(spacing: 10) {
                Button { player.togglePlayPause() } label: {
                    Label(player.liveHeld ? "Revenir au direct" : "Couper chez moi", systemImage: player.liveHeld ? "play.fill" : "pause.fill")
                }
                .buttonStyle(.bordered)
                Button { Task { await station.send("skip") } } label: {
                    Label("Passer ? \(state.skip.votes)/\(state.skip.needed)", systemImage: state.skip.voted ? "forward.fill" : "forward")
                }
                .buttonStyle(.bordered)
                .disabled(!state.canParticipate)
            }
            .tint(.white)
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 20, style: .continuous).fill(Tone.surface))
    }

    private var reactions: some View {
        HStack {
            ForEach(emojis, id: \.self) { emoji in
                Button {
                    floating.append(FloatingReaction(emoji: emoji, by: "Toi"))
                    Task { await station.send("react", ["emoji": emoji]) }
                } label: {
                    Text(emoji).font(.system(size: 28))
                        .frame(maxWidth: .infinity)
                        .frame(height: 50)
                        .background(RoundedRectangle(cornerRadius: 14, style: .continuous).fill(Tone.surface))
                }
                .buttonStyle(.pressable(scale: 0.8))
            }
        }
    }

    private var votes: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Le prochain titre").font(Typo.headline).foregroundStyle(Tone.primary)
            if let next = state.next {
                Text("Choisi : \(next.title)").font(Typo.rowSubtitle).foregroundStyle(Tone.secondary)
            }
            ForEach(state.choices) { choice($0, wildcard: false) }
            if let wildcard = state.wildcard { choice(wildcard, wildcard: true) }
            Button { picking = true } label: { Label("Choisir un autre titre", systemImage: "plus") }
                .buttonStyle(.bordered)
                .tint(.white)
                .disabled(state.next != nil || !state.canParticipate)
            Text("Passer : plus de la moitié des auditeurs, deux voix minimum, pas avant 20 s. Le titre au choix passe avec deux voix au moins et plus que chacun des trois. Égalité : tirage au sort. Vote fermé 10 s avant la fin.")
                .font(Typo.caption)
                .foregroundStyle(Tone.tertiary)
        }
    }

    private func choice(_ item: StationChoice, wildcard: Bool) -> some View {
        Button { Task { await station.send("vote", ["key": item.key]) } } label: {
            HStack(spacing: 12) {
                Artwork(url: item.track.coverURL, cornerRadius: 8).frame(width: 46, height: 46)
                VStack(alignment: .leading, spacing: 2) {
                    Text(item.track.title).font(Typo.rowTitle).foregroundStyle(Tone.primary).lineLimit(1)
                    Text(wildcard ? "Titre au choix" : item.track.album ?? item.track.artist)
                        .font(Typo.caption).foregroundStyle(Tone.secondary).lineLimit(1)
                }
                Spacer()
                Text("\(item.votes ?? 0)").font(Typo.headline).monospacedDigit().foregroundStyle(Tone.primary)
            }
            .padding(10)
            .background(RoundedRectangle(cornerRadius: 14, style: .continuous).fill(item.voted == true ? Tone.surfaceStrong : Tone.surface))
            .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).strokeBorder(.white.opacity(item.voted == true ? 0.8 : 0), lineWidth: 2))
        }
        .buttonStyle(.pressable(scale: 0.98))
        .disabled(state.next != nil || !state.canParticipate)
        .accessibilityAddTraits(item.voted == true ? .isSelected : [])
    }
}

private func soireeDate(_ opens: Double) -> String {
    Date(timeIntervalSince1970: opens).formatted(.dateTime.weekday(.wide).day().month(.wide).hour().minute().locale(Locale(identifier: "fr_FR")))
}

private struct SoireeCard: View {
    let soiree: Soiree

    var body: some View {
        HStack(spacing: 14) {
            Artwork(url: soiree.cover, cornerRadius: 12).frame(width: 96, height: 96)
            VStack(alignment: .leading, spacing: 4) {
                Text("Soirée d'écoute").font(Typo.caption).foregroundStyle(Tone.secondary)
                Text("\(soiree.artist) · \(soiree.title)").font(Typo.headline).foregroundStyle(Tone.primary)
                Text(subtitle).font(Typo.rowSubtitle).foregroundStyle(Tone.secondary)
            }
            Spacer()
        }
        .padding(12)
        .background(RoundedRectangle(cornerRadius: 18, style: .continuous).fill(Tone.surface))
    }

    private var subtitle: String {
        switch soiree.state {
        case "direct": "En ce moment"
        case "attente": "L'album arrive…"
        case "finie": "Terminée, voir le verdict"
        default: soireeDate(soiree.opens)
        }
    }
}

/// La salle d'une soirée : compte à rebours, écoute de l'album avec notes, puis le classement.
private struct SoireeRoom: View {
    let state: StationState
    let soiree: Soiree
    @ObservedObject private var station = StationManager.shared
    @EnvironmentObject private var player: PlayerManager
    @State private var floating: [FloatingReaction] = []

    private let emojis = ["🔥", "❤️", "😂", "🙌", "💃", "🎉"]

    var body: some View {
        ZStack(alignment: .bottom) {
            ScrollView {
                VStack(alignment: .leading, spacing: 22) {
                    header
                    HStack {
                        ForEach(emojis, id: \.self) { emoji in
                            Button {
                                floating.append(FloatingReaction(emoji: emoji, by: "Toi"))
                                Task { await station.send("react", ["emoji": emoji]) }
                            } label: {
                                Text(emoji).font(.system(size: 28)).frame(maxWidth: .infinity).frame(height: 50)
                                    .background(RoundedRectangle(cornerRadius: 14, style: .continuous).fill(Tone.surface))
                            }
                            .buttonStyle(.pressable(scale: 0.8))
                        }
                    }
                    if soiree.state == "finie" { verdict }
                    tracks
                    if let error = station.errorMessage {
                        Text(error).font(Typo.rowSubtitle).foregroundStyle(Tone.danger)
                    }
                    LiveChat(code: state.code, messages: state.messages, canWrite: state.canParticipate) { await station.send("chat", ["text": $0]) }
                    Button("Quitter la salle", role: .destructive) { Task { await station.leave() } }
                        .frame(maxWidth: .infinity)
                }
                .padding(20)
            }
            ForEach(floating) { FloatingEmoji(reaction: $0) }
        }
        .onChange(of: station.freshReactions) { _, new in
            floating.append(contentsOf: new.map { FloatingReaction(emoji: $0.emoji, by: $0.by) })
            if floating.count > 20 { floating.removeFirst(floating.count - 20) }
        }
    }

    private var header: some View {
        VStack(spacing: 12) {
            Artwork(url: state.track?.coverURL ?? soiree.cover, cornerRadius: 16).frame(width: 210, height: 210)
            Text("\(soiree.artist) · \(soiree.title)").font(Typo.headline).foregroundStyle(Tone.primary)
            Text("\(state.listeners) dans la salle").font(Typo.caption).foregroundStyle(Tone.secondary)
            if let track = state.track {
                Text(track.title).font(Typo.rowTitle).foregroundStyle(Tone.primary)
                Button { player.togglePlayPause() } label: {
                    Label(player.liveHeld ? "Revenir au direct" : "Couper chez moi", systemImage: player.liveHeld ? "play.fill" : "pause.fill")
                }
                .buttonStyle(.bordered)
                .tint(.white)
            } else if soiree.state == "avant" {
                TimelineView(.periodic(from: .now, by: 1)) { context in
                    Text(remaining(at: context.date)).font(.system(size: 30, weight: .heavy).monospacedDigit()).foregroundStyle(Tone.primary)
                }
                Text("Ouverture \(soireeDate(soiree.opens))").font(Typo.rowSubtitle).foregroundStyle(Tone.secondary)
            } else if soiree.state == "attente" {
                Text("L'album arrive, il démarre tout seul.").font(Typo.rowSubtitle).foregroundStyle(Tone.secondary)
            }
        }
        .frame(maxWidth: .infinity)
    }

    private func remaining(at date: Date) -> String {
        let left = max(0, Int(soiree.opens - date.timeIntervalSince1970))
        let clock = String(format: "%02d:%02d:%02d", left % 86400 / 3600, left % 3600 / 60, left % 60)
        return left < 86400 ? clock : "\(left / 86400) j \(clock)"
    }

    private var verdict: some View {
        let best = soiree.tracks.filter { $0.average != nil }
            .sorted { ($0.average ?? 0, $0.count ?? 0) > ($1.average ?? 0, $1.count ?? 0) }
        return VStack(alignment: .leading, spacing: 8) {
            Text("Le verdict").font(Typo.headline).foregroundStyle(Tone.primary)
            if best.isEmpty {
                Text("Personne n'a noté de titre.").font(Typo.rowSubtitle).foregroundStyle(Tone.secondary)
            }
            ForEach(Array(best.prefix(3).enumerated()), id: \.offset) { rank, item in
                Text("\(rank + 1). \(item.title) · \(item.average ?? 0, specifier: "%.1f")/5").font(Typo.rowTitle).foregroundStyle(Tone.primary)
            }
        }
    }

    private var tracks: some View {
        VStack(alignment: .leading, spacing: 6) {
            ForEach(Array(soiree.tracks.enumerated()), id: \.offset) { index, item in
                VStack(alignment: .leading, spacing: 6) {
                    HStack {
                        Text("\(index + 1)").font(Typo.caption).foregroundStyle(Tone.tertiary).frame(width: 24, alignment: .trailing)
                        Text(item.title).font(Typo.rowTitle).foregroundStyle(item.played == true ? Tone.primary : Tone.secondary).lineLimit(1)
                        Spacer()
                        if let average = item.average {
                            Text("\(average, specifier: "%.1f")/5").font(Typo.caption).foregroundStyle(Tone.secondary)
                        }
                    }
                    if item.played == true, state.canParticipate, let key = item.key {
                        HStack(spacing: 14) {
                            ForEach(1...5, id: \.self) { star in
                                Button { Task { await station.rate(key: key, score: item.mine == star ? 0 : star) } } label: {
                                    Image(systemName: (item.mine ?? 0) >= star ? "star.fill" : "star").font(.system(size: 22)).foregroundStyle(Tone.primary)
                                }
                                .accessibilityLabel("Noter \(star) sur 5")
                            }
                        }
                        .padding(.leading, 32)
                    }
                }
                .padding(10)
                .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(item.playing == true ? Tone.surfaceStrong : Color.clear))
            }
        }
    }
}

private struct StationPicker: View {
    let code: String
    @Environment(\.dismiss) private var dismiss
    @State private var catalog: [StationChoice] = []
    @State private var query = ""

    var body: some View {
        NavigationStack {
            List(catalog.filter { query.isEmpty || "\($0.track.title) \($0.track.album ?? "")".localizedStandardContains(query) }) { item in
                Button {
                    Task { await StationManager.shared.send("vote", ["key": item.key]) }
                    dismiss()
                } label: {
                    VStack(alignment: .leading) {
                        Text(item.track.title)
                        Text(item.track.album ?? item.track.artist).font(Typo.caption).foregroundStyle(.secondary)
                    }
                }
            }
            .searchable(text: $query, prompt: "Chercher dans le répertoire")
            .navigationTitle("Choisir un titre")
            .navigationBarTitleDisplayMode(.inline)
            .task { catalog = (try? await APIClient.shared.stationCatalog(code: code)) ?? [] }
        }
    }
}

/// Discussion d'une session ou d'une station. Appui long sur un message : le signaler.
struct LiveChat: View {
    let code: String
    let messages: [LiveMessage]
    let canWrite: Bool
    let send: (String) async -> Void
    @State private var draft = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Discussion").font(Typo.headline).foregroundStyle(Tone.primary)
            if messages.isEmpty {
                Text("Pas encore de message.").font(Typo.rowSubtitle).foregroundStyle(Tone.secondary)
            }
            ForEach(messages.suffix(20)) { message in
                (Text("\(message.mine ? "Toi" : message.by) : ").bold() + Text(message.text))
                    .font(Typo.rowSubtitle)
                    .foregroundStyle(Tone.primary)
                    .contextMenu {
                        if !message.mine {
                            Button("Signaler ce message", systemImage: "flag", role: .destructive) { report(message) }
                        }
                    }
            }
            if canWrite {
                TextField("Écris un message…", text: $draft)
                    .foregroundStyle(Tone.primary)
                    .submitLabel(.send)
                    .onSubmit {
                        let text = String(draft.trimmingCharacters(in: .whitespacesAndNewlines).prefix(300))
                        draft = ""
                        if !text.isEmpty { Task { await send(text) } }
                    }
                    .padding(12)
                    .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(Tone.surfaceStrong))
            }
        }
    }

    private func report(_ message: LiveMessage) {
        let body: [String: Any] = [
            "p_target_type": "message", "p_target_user": message.uid as Any? ?? NSNull(), "p_target_ref": "\(code):\(message.id)",
            "p_reason": "inappropriate", "p_details": NSNull(),
            "p_snapshot": ["text": message.text, "by": message.by, "session": code],
        ]
        Task { _ = try? await SupabaseAuth.shared.rpc("create_report", body) }
    }
}

/// La note Sonavis du titre en cours : la moyenne, et la sienne (en étoiles pleines).
private struct TrackRating: View {
    let track: Track
    @State private var average: Double?
    @State private var count = 0
    @State private var mine: Double = 0
    /// Le commentaire déjà écrit : une note donnée ici ne doit pas l'effacer.
    @State private var comment: String?
    @State private var available = false

    private struct Reviews: Decodable {
        struct Mine: Decodable { var rating: Double; var body: String? }
        var average: Double?
        var count: Int
        var mine: Mine?
    }

    var body: some View {
        HStack(spacing: 6) {
            if available {
                ForEach(1...5, id: \.self) { star in
                    Button { Task { await rate(Double(star)) } } label: {
                        Image(systemName: mine >= Double(star) ? "star.fill" : mine >= Double(star) - 0.5 ? "star.leadinghalf.filled" : "star")
                            .font(.system(size: 22))
                            .foregroundStyle(Tone.primary)
                    }
                    .accessibilityLabel("Noter \(star) sur 5")
                }
                Spacer()
                if let average {
                    Text("\(average, specifier: "%.1f") · \(count) avis").font(Typo.caption).foregroundStyle(Tone.secondary)
                }
            }
        }
        .task { await load() }
    }

    private func load() async {
        guard let data = try? await SupabaseAuth.shared.rpc("reviews_for", ["p_track": track.id, "p_limit": 1]),
              let reviews = try? JSONDecoder().decode(Reviews.self, from: data) else { return }
        average = reviews.average
        count = reviews.count
        mine = reviews.mine?.rating ?? 0
        comment = reviews.mine?.body
        available = true
    }

    private func rate(_ value: Double) async {
        let body: [String: Any] = [
            "p_track": track.id, "p_title": track.title, "p_artist": track.artist, "p_cover": track.coverURL as Any? ?? NSNull(),
            "p_rating": value, "p_body": comment as Any? ?? NSNull(),
        ]
        if (try? await SupabaseAuth.shared.rpc("review_save", body)) != nil { await load() }
    }
}
