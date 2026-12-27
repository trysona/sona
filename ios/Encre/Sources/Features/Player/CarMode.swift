import AVFoundation
import SwiftUI

/// Mode voiture : un écran à très gros boutons (rien à viser en roulant),
/// et la musique qui repart toute seule quand l'iPhone se connecte au
/// Bluetooth de la voiture.
///
/// iOS ne réveille pas une app fermée pour un Bluetooth : le démarrage
/// automatique marche quand Sona tourne déjà (en lecture ou en pause
/// récente). Pour tous les cas, une automatisation Raccourcis « quand
/// l'iPhone se connecte à <ma voiture> → Mode voiture Sona » fait le reste.
@MainActor
final class CarMode: ObservableObject {
    static let shared = CarMode()

    /// Nom de la sortie Bluetooth de la voiture (choisie une fois, connecté).
    @Published var carName: String? { didSet { UserDefaults.standard.set(carName, forKey: "car.name") } }
    @Published var autoStart: Bool { didSet { UserDefaults.standard.set(autoStart, forKey: "car.autoStart") } }
    /// Le lecteur voiture est demandé (RootTabView l'affiche).
    @Published var requested = false
    /// Le mode voiture arrive : ce qui est ouvert par-dessus les onglets (lecteur, réglages…) doit se fermer d'abord,
    /// sinon iOS ne l'affiche pas (voir RootTabView).
    @Published private(set) var opening = 0

    private var observer: NSObjectProtocol?

    private init() {
        carName = UserDefaults.standard.string(forKey: "car.name")
        autoStart = UserDefaults.standard.object(forKey: "car.autoStart") as? Bool ?? true
    }

    /// La sortie audio Bluetooth (ou CarPlay) branchée en ce moment.
    static var currentCarOutput: AVAudioSessionPortDescription? {
        let kinds: Set<AVAudioSession.Port> = [.bluetoothA2DP, .bluetoothHFP, .bluetoothLE, .carAudio]
        return AVAudioSession.sharedInstance().currentRoute.outputs.first { kinds.contains($0.portType) }
    }

    func start() {
        guard observer == nil else { return }
        observer = NotificationCenter.default.addObserver(
            forName: AVAudioSession.routeChangeNotification, object: nil, queue: .main
        ) { note in
            let reason = (note.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt)
                .flatMap(AVAudioSession.RouteChangeReason.init(rawValue:))
            guard reason == .newDeviceAvailable else { return }
            Task { @MainActor in CarMode.shared.routeChanged() }
        }
    }

    private func routeChanged() {
        guard autoStart, let output = Self.currentCarOutput else { return }
        let isCar = output.portType == .carAudio || output.portName == carName
        guard isCar else { return }
        enter(play: true)
    }

    /// Ouvre l'écran voiture ; `play` : relance la musique (ou le mix du jour).
    func enter(play: Bool) {
        if !requested { opening += 1 }
        guard play else { return }
        let player = PlayerManager.shared
        if player.current != nil {
            if !player.isPlaying { player.resume() }
        } else {
            Task {
                guard let mix = try? await APIClient.shared.mixes().first(where: { !$0.tracks.isEmpty }),
                      let first = mix.tracks.first else { return }
                player.play(first, context: mix.tracks, name: mix.title)
            }
        }
    }
}

/// L'écran voiture : la pochette, le titre en gros, et des boutons géants, à la mesure de l'écran. Rien à viser : un
/// glissement à gauche ou à droite, n'importe où, change aussi de titre. Le téléphone peut être posé à l'horizontale.
struct CarModeView: View {
    @ObservedObject private var player = PlayerManager.shared
    @ObservedObject private var artistsCache = TrackArtistsCache.shared
    @ObservedObject private var likes = LikeStore.shared
    @Environment(\.dismiss) private var dismiss
    private var liked: Bool { player.current.map(likes.contains) ?? false }

    private static let gap: CGFloat = 14
    private static let margin: CGFloat = 20

    var body: some View {
        GeometryReader { geo in
            let wide = geo.size.width > geo.size.height
            Group {
                if wide { landscape(geo.size) } else { portrait(geo.size) }
            }
            .padding(Self.margin)
            // La page ne dépasse jamais l'écran, quoi qu'elle contienne.
            .frame(width: geo.size.width, height: geo.size.height)
        }
        .foregroundStyle(.white)
        .background { backdrop.ignoresSafeArea() }
        .contentShape(Rectangle())
        .simultaneousGesture(swipe)
        .preferredColorScheme(.dark)
        .animation(Motion.smooth, value: player.current?.id)
        .onAppear {
            UIApplication.shared.isIdleTimerDisabled = true
            OrientationLock.allowLandscape(true)
        }
        .onDisappear {
            UIApplication.shared.isIdleTimerDisabled = false
            OrientationLock.allowLandscape(false)
        }
        .task { await likes.refresh() }
    }

    // MARK: Mises en page

    private func portrait(_ size: CGSize) -> some View {
        let width = size.width - 2 * Self.margin
        let small = size.height < 680
        return VStack(spacing: small ? 10 : 16) {
            topBar
            // La pochette prend la place qui reste : les boutons, eux, tiennent toujours, même sur un petit écran.
            GeometryReader { room in
                artwork(min(room.size.width * 0.86, room.size.height, 460))
                    .frame(width: room.size.width, height: room.size.height)
            }
            titles(alignment: .center, size: small ? 24 : 30)
            CarProgress()
            transport(width: width, maxButton: size.height * 0.15)
            extras
        }
    }

    private func landscape(_ size: CGSize) -> some View {
        let height = size.height - 2 * Self.margin
        let cover = min(height, size.width * 0.36)
        let width = size.width - 2 * Self.margin - cover - 28
        return HStack(spacing: 28) {
            artwork(cover)
            VStack(spacing: 10) {
                topBar
                Spacer(minLength: 0)
                titles(alignment: .leading, size: 24)
                CarProgress()
                HStack(spacing: Self.gap) {
                    transport(width: width - 78, maxButton: height * 0.22)
                    round(liked ? "heart.fill" : "heart", size: 64, label: liked ? "Retirer des favoris" : "Ajouter aux favoris", action: toggleLike)
                        .disabled(player.current == nil)
                }
                Spacer(minLength: 0)
            }
            .frame(width: max(width, 0))
        }
    }

    // MARK: Morceaux

    private var topBar: some View {
        HStack {
            round("chevron.down", size: 56, label: "Fermer") { dismiss() }
            Spacer(minLength: 0)
            Label("Mode voiture", systemImage: "car.fill").font(.system(size: 16, weight: .semibold)).foregroundStyle(.white.opacity(0.7))
                .lineLimit(1)
            Spacer(minLength: 0)
            Color.clear.frame(width: 56, height: 56)
        }
    }

    @ViewBuilder
    private var backdrop: some View {
        ZStack {
            Color.black
            if let track = player.current {
                // Un voile de la pochette : l'écran reste sombre, rien n'éblouit la nuit.
                Color.clear
                    .overlay { Artwork(url: track.coverURL, cornerRadius: 0).scaledToFill().blur(radius: 70).opacity(0.38) }
                    .clipped()
                    .id(track.id)
                    .transition(.opacity)
            }
            LinearGradient(colors: [.black.opacity(0.35), .black.opacity(0.8)], startPoint: .top, endPoint: .bottom)
        }
    }

    private func artwork(_ side: CGFloat) -> some View {
        Artwork(url: player.current?.coverURL, cornerRadius: 22)
            .frame(width: max(side, 0), height: max(side, 0))
            .shadow(color: .black.opacity(0.5), radius: 24, y: 10)
            .scaleEffect(player.isPlaying ? 1 : 0.94)
            .animation(Motion.bouncy, value: player.isPlaying)
            .id(player.current?.id)
            .transition(.opacity)
    }

    private func titles(alignment: HorizontalAlignment, size: CGFloat) -> some View {
        let centered = alignment == .center
        return VStack(alignment: alignment, spacing: 4) {
            if let track = player.current {
                Text(track.shownTitle).font(.system(size: size, weight: .heavy)).lineLimit(2).minimumScaleFactor(0.7)
                Text(artistsCache.line(for: track)).font(.system(size: size * 0.72, weight: .semibold)).foregroundStyle(.white.opacity(0.7)).lineLimit(1)
                if !player.onStation, let next = player.upNext.first {
                    Text("Ensuite : \(next.shownTitle)").font(.system(size: 15, weight: .medium)).foregroundStyle(.white.opacity(0.45)).lineLimit(1)
                }
            } else {
                Text("Rien en lecture").font(.system(size: size, weight: .bold))
                Text("Appuie sur lecture : ton mix du jour démarre.").font(.system(size: 17)).foregroundStyle(.white.opacity(0.7))
            }
        }
        .multilineTextAlignment(centered ? .center : .leading)
        .frame(maxWidth: .infinity, alignment: centered ? .center : .leading)
    }

    /// Les trois boutons se partagent la largeur : celui du milieu est un peu plus grand.
    private func transport(width: CGFloat, maxButton: CGFloat) -> some View {
        let unit = max(44, min((width - 2 * Self.gap) / 3.2, maxButton, 132))
        return HStack(spacing: Self.gap) {
            if !player.onStation {
                round("backward.fill", size: unit, label: "Titre précédent") { player.previous() }.disabled(player.current == nil)
            }
            round(player.isPlaying ? "pause.fill" : "play.fill", size: unit * 1.2, filled: true, label: player.isPlaying ? "Pause" : "Lecture", action: playPause)
            if !player.onStation {
                round("forward.fill", size: unit, label: "Titre suivant") { player.next() }.disabled(player.current == nil)
            }
        }
        .frame(maxWidth: .infinity)
    }

    private var extras: some View {
        HStack(spacing: Self.gap) {
            wide(liked ? "heart.fill" : "heart", liked ? "Aimé" : "J'aime", on: liked, action: toggleLike)
            if !player.onStation {
                wide("shuffle", "Aléatoire", on: player.shuffleEnabled) { player.toggleShuffle() }
            }
        }
        .disabled(player.current == nil)
    }

    private func round(_ icon: String, size: CGFloat, filled: Bool = false, label: String, action: @escaping () -> Void) -> some View {
        Button {
            UIImpactFeedbackGenerator(style: .heavy).impactOccurred()
            action()
        } label: {
            Image(systemName: icon)
                .font(.system(size: size * 0.38, weight: .bold))
                .contentTransition(.symbolEffect(.replace))
                .foregroundStyle(filled ? .black : .white)
                .frame(width: size, height: size)
                .background(Circle().fill(filled ? Color.white : Color.white.opacity(0.16)))
        }
        .buttonStyle(.pressable(scale: 0.92))
        .accessibilityLabel(label)
    }

    private func wide(_ icon: String, _ title: String, on: Bool, action: @escaping () -> Void) -> some View {
        Button {
            UIImpactFeedbackGenerator(style: .medium).impactOccurred()
            action()
        } label: {
            Label(title, systemImage: icon)
                .font(.system(size: 19, weight: .bold))
                .lineLimit(1).minimumScaleFactor(0.7)
                .foregroundStyle(on ? .black : .white)
                .frame(maxWidth: .infinity, minHeight: 68)
                .background(RoundedRectangle(cornerRadius: 22, style: .continuous).fill(on ? Color.white : Color.white.opacity(0.14)))
        }
        .buttonStyle(.pressable(scale: 0.96))
    }

    // MARK: Actions

    /// Vers la gauche : titre suivant ; vers la droite : précédent ; vers le bas : fermer.
    private var swipe: some Gesture {
        DragGesture(minimumDistance: 40).onEnded { drag in
            let (x, y) = (drag.translation.width, drag.translation.height)
            if abs(x) > 80, abs(x) > 2 * abs(y), !player.onStation, player.current != nil {
                UIImpactFeedbackGenerator(style: .heavy).impactOccurred()
                if x < 0 { player.next() } else { player.previousTrack() }
            } else if y > 140, y > 2 * abs(x) {
                dismiss()
            }
        }
    }

    private func playPause() {
        if player.current == nil { CarMode.shared.enter(play: true) }
        else if player.isPlaying { player.pause() } else { player.resume() }
    }

    private func toggleLike() {
        guard let track = player.current else { return }
        Task { _ = try? await LikeStore.shared.toggle(track) }
    }
}

/// L'avancée du titre, à lire d'un coup d'œil (elle ne se touche pas).
private struct CarProgress: View {
    @ObservedObject private var clock = PlayerManager.shared.clock

    var body: some View {
        VStack(spacing: 6) {
            Capsule().fill(.white.opacity(0.18))
                .overlay(alignment: .leading) {
                    GeometryReader { bar in
                        Capsule().fill(.white).frame(width: bar.size.width * min(1, max(0, clock.time.progress)))
                    }
                }
                .frame(height: 8)
            HStack {
                Text(Self.label(clock.time.position))
                Spacer()
                Text(Self.label(clock.time.duration))
            }
            .font(.system(size: 15, weight: .semibold).monospacedDigit())
            .foregroundStyle(.white.opacity(0.6))
        }
        .accessibilityHidden(true)
    }

    private static func label(_ seconds: Double) -> String {
        guard seconds.isFinite, seconds > 0 else { return "0:00" }
        return String(format: "%d:%02d", Int(seconds) / 60, Int(seconds) % 60)
    }
}

/// Réglages du mode voiture : la voiture (sortie Bluetooth) et le démarrage automatique.
struct CarModeSettingsView: View {
    @ObservedObject private var car = CarMode.shared
    @State private var output = CarMode.currentCarOutput?.portName

    var body: some View {
        Form {
            Section {
                Button {
                    car.enter(play: false)
                } label: {
                    Label("Ouvrir le mode voiture", systemImage: "car.fill")
                }
            }
            Section {
                LabeledContent("Ma voiture", value: car.carName ?? "Pas encore choisie")
                if let output, output != car.carName {
                    Button("Choisir « \(output) »") { car.carName = output }
                } else if output == nil {
                    Text("Connecte l'iPhone au Bluetooth de la voiture pour la choisir.")
                        .font(Typo.caption).foregroundStyle(Tone.secondary)
                }
                Toggle("Démarrer en montant dans la voiture", isOn: $car.autoStart)
            } header: {
                Text("Bluetooth")
            } footer: {
                Text("Quand l'iPhone se connecte à ta voiture, Sona ouvre le mode voiture et relance la musique — si Sona tourne déjà. Pour que ça marche à chaque fois : app Raccourcis → Automatisation → Bluetooth → ta voiture → « Mode voiture Sona ».")
            }
        }
        .navigationTitle("Mode voiture")
        .onReceive(NotificationCenter.default.publisher(for: AVAudioSession.routeChangeNotification).receive(on: DispatchQueue.main)) { _ in
            output = CarMode.currentCarOutput?.portName
        }
    }
}
