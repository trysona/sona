import AVFoundation
import Combine
import Foundation

/// Bande-son du Sonadump : les extraits de 30 s de tes titres, un par écran, en boucle.
/// Lecteur à part : la file d'écoute est mise en pause, puis reprise à la fermeture.
/// Même règle de choix que `web/sonadump.js`.
@MainActor
final class SonadumpSoundtrack: ObservableObject {
    struct Clip: Hashable {
        let title: String
        let artist: String
        let source: String
        let sourceId: String
    }

    /// Titre en train d'accompagner l'écran ; `nil` s'il n'a pas d'extrait.
    @Published private(set) var current: Clip?
    @Published private(set) var muted = UserDefaults.standard.bool(forKey: "sona.sdMute")

    private var clips: [Clip] = []
    private var topArtist = ""
    private var wanted: Clip?
    private let player = AVQueuePlayer()
    private var looper: AVPlayerLooper?
    private var loading: Task<Void, Never>?
    private var held = false
    private var resumeMain = false

    func prepare(_ recap: Recap) {
        var all: [Clip] = []
        if let track = recap.favouriteTrack {
            all.append(Clip(title: track.title, artist: track.artist, source: track.source, sourceId: track.sourceId))
        }
        all += recap.topTracks.map {
            Clip(title: $0.name, artist: $0.subtitle ?? "", source: $0.source ?? "", sourceId: $0.sourceId ?? "")
        }
        var seen = Set<String>()
        clips = Array(all.filter {
            !$0.title.isEmpty && !$0.artist.isEmpty && seen.insert("\($0.title)\n\($0.artist)".lowercased()).inserted
        }.prefix(6))
        topArtist = recap.topArtists.first?.name ?? ""
        if !clips.isEmpty, PlayerManager.shared.isPlaying, PlayerManager.shared.remoteToggle == nil {
            resumeMain = true
            PlayerManager.shared.pause()
        }
    }

    func show(_ screen: SonadumpScreen) {
        guard !clips.isEmpty else { return }
        var clip = clips[Self.rank(screen) % clips.count]
        if screen == .artist, !topArtist.isEmpty,
           let own = clips.first(where: { $0.artist.localizedCaseInsensitiveContains(topArtist) }) {
            clip = own
        }
        guard clip != wanted else { return }
        wanted = clip
        loading?.cancel()
        loading = Task {
            let address = try? await APIClient.shared.preview(
                title: clip.title, artist: clip.artist, source: clip.source, sourceId: clip.sourceId
            )
            guard !Task.isCancelled else { return }
            silence()
            guard let address, let url = URL(string: address) else { return }
            try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .default)
            try? AVAudioSession.sharedInstance().setActive(true)
            looper = AVPlayerLooper(player: player, templateItem: AVPlayerItem(url: url))
            current = clip
            apply()
        }
    }

    func toggleMute() {
        muted.toggle()
        UserDefaults.standard.set(muted, forKey: "sona.sdMute")
        apply()
    }

    /// Appui long, ou app passée en arrière-plan.
    func hold(_ value: Bool) {
        held = value
        apply()
    }

    /// Fermeture de la story. `restore: false` quand la file d'écoute prend le relais
    /// (« Écouter ton titre préféré »).
    func close(restore: Bool = true) {
        loading?.cancel()
        clips = []
        wanted = nil
        silence()
        if resumeMain, restore { PlayerManager.shared.resume() }
        resumeMain = false
    }

    private func silence() {
        player.pause()
        looper?.disableLooping()
        looper = nil
        player.removeAllItems()
        current = nil
    }

    private func apply() {
        player.isMuted = muted
        if held || looper == nil { player.pause() } else { player.play() }
    }

    /// Rang du titre joué sur chaque écran (0 = ton n°1, gardé pour la liste et la fin).
    private static func rank(_ screen: SonadumpScreen) -> Int {
        switch screen {
        case .tracks, .share: 0
        case .artist, .pioneer, .discoveries, .sonotype: 1
        case .intro, .minutes, .friends: 2
        case .hour, .months: 3
        case .streak, .sosie: 4
        }
    }
}
