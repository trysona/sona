import SwiftUI

/// Journal de mix : pour chaque enchaînement, la technique retenue, ses notes et ses raisons. Sert à comprendre un mix raté.
@MainActor
final class MixJournal: ObservableObject {
    static let shared = MixJournal()

    struct Entry: Codable, Identifiable {
        var id = UUID()
        var date = Date()
        var from: String
        var to: String
        var style: String
        var outcome: String
        var label: String?
        var score: Double?
        var bars: Double?
        var length: Double?
        var tempo: Double?
        var at: Double?
        var scores: [String: Double]?
        var reasons: [String]?
        var others: [MixPlanInfo.Other]?
    }

    @Published private(set) var entries: [Entry] = {
        guard let data = UserDefaults.standard.data(forKey: "encre.mix.journal") else { return [] }
        return (try? JSONDecoder().decode([Entry].self, from: data)) ?? []
    }()

    static let styles = ["soft": "doux", "normal": "normal", "energetic": "énergique"]

    func add(from: Track, to: Track, plan: MixPlanInfo?, outcome: String) {
        var entry = Entry(from: "\(from.title) · \(from.artist)", to: "\(to.title) · \(to.artist)", style: Self.styles[plan?.style ?? ""] ?? "normal", outcome: outcome)
        if let plan {
            entry.label = plan.label
            entry.score = plan.score
            entry.bars = plan.bars
            entry.length = plan.length
            entry.tempo = plan.headTempo.flatMap { abs($0 - 1) > 0.002 ? $0 : nil } ?? plan.tempo
            entry.at = plan.aEntry
            entry.scores = plan.scores
            entry.reasons = plan.reasons
            entry.others = plan.others
        }
        entries.insert(entry, at: 0)
        if entries.count > 50 { entries.removeLast(entries.count - 50) }
        save()
    }

    func clear() {
        entries = []
        save()
    }

    private func save() { UserDefaults.standard.set(try? JSONEncoder().encode(entries), forKey: "encre.mix.journal") }

    /// Tout le journal en texte, à copier.
    var text: String { entries.map(\.text).joined(separator: "\n\n") }
}

extension MixJournal.Entry {
    static let scoreNames = [("rhythm", "Rythme"), ("harmony", "Tonalité"), ("energy", "Énergie"), ("phrase", "Phrases"), ("length", "Durée"), ("voice", "Voix")]

    /// « Échange de basses · 16 mesures · 28 s · tempo +1,2 % »
    var summary: String {
        var parts = [label ?? outcome]
        if let bars, bars >= 1 { parts.append("\(Int(bars.rounded())) mesure\(bars >= 1.5 ? "s" : "")") }
        if let length, length > 0 { parts.append("\(Int(length.rounded())) s") }
        if let tempo, abs(tempo - 1) > 0.002 { parts.append((tempo - 1).formatted(.percent.precision(.fractionLength(1)).sign(strategy: .always()))) }
        return parts.joined(separator: " · ")
    }

    var text: String {
        var lines = ["\(date.formatted(date: .numeric, time: .shortened)) — \(outcome)", "\(from) → \(to)", summary]
        if let score { lines.append("Note \(score.formatted(.number.precision(.fractionLength(2)))) (style \(style))") }
        if let scores { lines.append(Self.scoreNames.compactMap { key, name in scores[key].map { "\(name) \($0.formatted(.number.precision(.fractionLength(2))))" } }.joined(separator: ", ")) }
        if let reasons, !reasons.isEmpty { lines.append(reasons.joined(separator: " ; ")) }
        if let others, !others.isEmpty { lines.append("Autres : " + others.map { "\($0.technique) \($0.score.formatted(.number.precision(.fractionLength(2))))" }.joined(separator: ", ")) }
        return lines.joined(separator: "\n")
    }
}

struct MixJournalView: View {
    @ObservedObject private var journal = MixJournal.shared

    var body: some View {
        List {
            if journal.entries.isEmpty {
                Text("Les prochains enchaînements s'afficheront ici, avec la raison de chaque choix.")
                    .font(Typo.caption).foregroundStyle(Tone.secondary)
            }
            ForEach(journal.entries) { entry in
                VStack(alignment: .leading, spacing: 6) {
                    Text("\(entry.from)\n→ \(entry.to)").font(Typo.caption).foregroundStyle(Tone.secondary)
                    Text(entry.summary).foregroundStyle(Tone.primary)
                    if let scores = entry.scores, entry.score ?? 0 > 0 {
                        HStack(spacing: 8) {
                            ForEach(MixJournal.Entry.scoreNames, id: \.0) { key, name in
                                VStack(spacing: 3) {
                                    Capsule().fill(Color.white.opacity(0.12)).frame(height: 4)
                                        .overlay(alignment: .leading) {
                                            GeometryReader { space in
                                                Capsule().fill(Tone.primary).frame(width: space.size.width * min(1, max(0, scores[key] ?? 0)))
                                            }
                                        }
                                    Text(name).font(.system(size: 9)).foregroundStyle(Tone.secondary)
                                }
                            }
                        }
                    }
                    if let reasons = entry.reasons, !reasons.isEmpty {
                        Text(reasons.joined(separator: "\n")).font(Typo.caption).foregroundStyle(Tone.secondary)
                    }
                    if entry.label != nil, entry.outcome.hasPrefix("Pas de mix") { Text(entry.outcome).font(Typo.caption).foregroundStyle(Tone.secondary) }
                }
                .padding(.vertical, 4)
            }
        }
        .navigationTitle("Journal de mix")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            Menu {
                Button("Copier", systemImage: "doc.on.doc") { UIPasteboard.general.string = journal.text }
                Button("Effacer", systemImage: "trash", role: .destructive) { journal.clear() }
            } label: { Image(systemName: "ellipsis") }
                .disabled(journal.entries.isEmpty)
        }
    }
}
