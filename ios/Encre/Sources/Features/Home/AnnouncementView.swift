import SwiftUI

/// Annonce publiée par le propriétaire de Sona (`GET /announcements`).
struct Announcement: Codable, Identifiable, Hashable {
    var id: Int
    var title: String
    var body: String
    var style: String
    var link: String
}

/// À l'ouverture de l'app : la plus récente, une seule fois par appareil. Rien par-dessus un autre écran (`busy`).
struct AnnouncementPresenter: ViewModifier {
    let busy: Bool
    let go: (Announcement) -> Void

    @AppStorage("sona.newsSeen") private var seen = 0
    @Environment(\.scenePhase) private var scenePhase
    @State private var dump: Announcement?
    @State private var note: Announcement?

    func body(content: Content) -> some View {
        content
            .fullScreenCover(item: $dump) { news in
                SonadumpAnnouncement(news: news) { go(news) }
                    .onAppear { seen = news.id; AccountPrefs.pushNewsSeen() }
            }
            .sheet(item: $note) { news in
                SimpleAnnouncement(news: news) { go(news) }
                    .onAppear { seen = news.id; AccountPrefs.pushNewsSeen() }
                    .presentationDetents([.medium])
            }
            .task { await check() }
            .onChange(of: scenePhase) { _, phase in
                if phase == .active { Task { await check() } }
            }
    }

    private func check() async {
        // La page d'accueil d'abord.
        try? await Task.sleep(for: .milliseconds(800))
        await AccountPrefs.sync()  // l'annonce vue sur un autre appareil d'abord
        guard !busy, dump == nil, note == nil,
              let news = try? await APIClient.shared.announcements().first, news.id > seen else { return }
        if news.style == "sonadump" { dump = news } else { note = news }
    }
}

private struct SimpleAnnouncement: View {
    let news: Announcement
    let go: () -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(news.title).font(.title2.bold()).accessibilityAddTraits(.isHeader)
            ScrollView {
                Text(news.body).foregroundStyle(.secondary).frame(maxWidth: .infinity, alignment: .leading)
            }
            if !news.link.isEmpty {
                Button { dismiss(); go() } label: { Text("Voir").frame(maxWidth: .infinity) }
                    .buttonStyle(.borderedProminent).controlSize(.large)
            }
            Button { dismiss() } label: { Text(news.link.isEmpty ? "C'est noté" : "Plus tard").frame(maxWidth: .infinity) }
                .buttonStyle(.bordered).controlSize(.large)
        }
        .padding(24)
    }
}

/// Le grand écran du Sonadump : deux bandeaux, cinq cartes en mosaïque, le titre qui tombe.
private struct SonadumpAnnouncement: View {
    let news: Announcement
    let go: () -> Void
    @Environment(\.dismiss) private var dismiss
    @Environment(\.accessibilityReduceMotion) private var still
    @State private var arrived = false

    var body: some View {
        let theme = SonadumpTheme.theme(for: 2026)
        GeometryReader { geo in
            // Petit iPhone : pas de cartes, le titre et les boutons d'abord.
            let compact = geo.size.height < 720
            VStack(spacing: 0) {
                AnnouncementBand(text: theme.marquee, color: SonadumpTheme.silver, reverse: false, still: still)
                Spacer(minLength: 8)
                VStack(spacing: compact ? 10 : 16) {
                    if !compact { fan.padding(.bottom, 8) }
                    Text("SONADUMP")
                        .font(.custom("FamiljenGrotesk-Bold", fixedSize: 58))
                        .foregroundStyle(SonadumpTheme.white)
                        .lineLimit(1)
                        .minimumScaleFactor(0.5)
                        .scaleEffect(arrived ? 1 : 2.4)
                        .accessibilityAddTraits(.isHeader)
                    Text(theme.badge)
                        .font(.custom("FamiljenGrotesk-Bold", fixedSize: compact ? 92 : 128))
                        .foregroundStyle(.black)
                        .padding(.horizontal, 22)
                        .background(RoundedRectangle(cornerRadius: 20).fill(SonadumpTheme.silver))
                        .background(RoundedRectangle(cornerRadius: 20).fill(SonadumpTheme.light).offset(x: 7, y: 7))
                        .scaleEffect(arrived ? 1 : 0.2)
                    Text(news.title.uppercased())
                        .font(SonadumpTheme.title(17))
                        .foregroundStyle(.black)
                        .multilineTextAlignment(.center)
                        .padding(.horizontal, 14)
                        .padding(.vertical, 8)
                        .background(RoundedRectangle(cornerRadius: 12).fill(SonadumpTheme.silver))
                        .rotationEffect(.degrees(-3))
                    if !news.body.isEmpty {
                        Text(news.body)
                            .font(SonadumpTheme.title(18))
                            .foregroundStyle(SonadumpTheme.silver)
                            .multilineTextAlignment(.center)
                            .lineLimit(compact ? 2 : 5)
                    }
                    Button { dismiss(); go() } label: { SdButtonLabel(text: "Découvrir mon Sonadump") }
                        .buttonStyle(.plain)
                        .padding(.top, 6)
                    Button { dismiss() } label: { SdButtonLabel(text: "Plus tard", ghost: true) }
                        .buttonStyle(.plain)
                }
                .padding(.horizontal, 24)
                .opacity(arrived ? 1 : 0)
                Spacer(minLength: 8)
                AnnouncementBand(text: theme.marquee, color: SonadumpTheme.white, reverse: true, still: still)
            }
            .padding(.vertical, 12)
            .frame(width: geo.size.width, height: geo.size.height)
        }
        .background(Color.black.ignoresSafeArea())
        .onAppear {
            if still {
                arrived = true
            } else {
                withAnimation(.spring(duration: 0.6, bounce: 0.35).delay(0.2)) { arrived = true }
            }
        }
        .sensoryFeedback(.impact(weight: .heavy), trigger: arrived)
    }

    private var fan: some View {
        HStack(spacing: -34) {
            ForEach(-2...2, id: \.self) { (i: Int) in
                let angle: Double = Double(i) * 8
                let drop: CGFloat = arrived ? CGFloat(i * i) * 6 : -420
                mosaic(seed: i)
                    .frame(width: 88, height: 88)
                    .clipShape(RoundedRectangle(cornerRadius: 12))
                    .rotationEffect(.degrees(angle))
                    .offset(y: drop)
                    .zIndex(Double(3 - abs(i)))
            }
        }
        .accessibilityHidden(true)
    }

    // Types écrits en entier : sans eux le compilateur Swift abandonne sur ces calculs.
    private func mosaic(seed: Int) -> some View {
        Canvas { (context: inout GraphicsContext, size: CGSize) in
            let cell: CGFloat = size.width / 6
            for n in 0..<36 {
                let mix: Int = (n + 3) * (seed + 9) * 37
                let shade: Double = Double(40 + mix % 150) / 255.0
                let x: CGFloat = CGFloat(n % 6) * cell
                let y: CGFloat = CGFloat(n / 6) * cell
                let side: CGFloat = cell + 0.5
                let square = CGRect(x: x, y: y, width: side, height: side)
                context.fill(Path(square), with: .color(Color(white: shade)))
            }
        }
    }
}

private struct AnnouncementBand: View {
    let text: String
    let color: Color
    let reverse: Bool
    let still: Bool
    @State private var moved = false

    var body: some View {
        color
            .frame(height: 34)
            .overlay(alignment: .leading) {
                Text(String(repeating: "\(text) ✦   ", count: 10))
                    .font(SonadumpTheme.title(16))
                    .foregroundStyle(.black)
                    .fixedSize()
                    .offset(x: moved != reverse ? -380 : 0)
            }
            .clipped()
            .padding(.horizontal, -24)
            .rotationEffect(.degrees(reverse ? 3 : -3))
            .accessibilityHidden(true)
            .onAppear {
                guard !still else { return }
                withAnimation(.linear(duration: 12).repeatForever(autoreverses: true)) { moved = true }
            }
    }
}
