import AVFoundation
import SwiftUI

/// Garde l'image (muette) d'un clip à la bonne seconde pendant que la musique joue ailleurs. Un petit écart se rattrape en
/// accélérant ou ralentissant à peine l'image ; un saut ne se fait que si l'écart est franc, jamais pendant que l'image se
/// charge : sauter sans arrêt vidait le tampon à chaque fois, et le clip ne démarrait jamais.
@MainActor
final class ClipSync {
    private var seekStarted: Date?
    private var lastSeek = Date.distantPast
    /// Temps que met un saut à aboutir (mesuré) : on vise un peu plus loin d'autant.
    private var latency = 0.4

    func reset() {
        seekStarted = nil
        lastSeek = .distantPast
    }

    func follow(_ video: AVPlayer, want: Double, playing: Bool) {
        guard let item = video.currentItem, item.status == .readyToPlay else { return }
        let length = item.duration.seconds
        // Avant le début ou après la fin du clip : l'image attend, arrêtée.
        guard want >= 0, !length.isFinite || want < length - 0.3 else {
            if video.rate != 0 { video.pause() }
            return
        }
        if let started = seekStarted {
            // Un saut qui n'aboutit jamais ne doit pas figer l'image pour toujours.
            if Date().timeIntervalSince(started) < 8 { return }
            seekStarted = nil
        }
        let current = video.currentTime().seconds
        let gap = current.isFinite ? want - current : .infinity
        guard playing else {
            if video.rate != 0 { video.pause() }
            if abs(gap) > 0.25 { seek(video, to: want) }
            return
        }
        let waiting = video.timeControlStatus == .waitingToPlayAtSpecifiedRate
        let sinceSeek = Date().timeIntervalSince(lastSeek)
        if abs(gap) > 1.2, sinceSeek > (waiting ? 6 : 2.5) {
            seek(video, to: want + latency)
            video.play()
            return
        }
        // Moins de 80 ms : invisible. Au-delà, 10 % de vitesse en plus ou en moins au maximum.
        let rate: Float = abs(gap) < 0.08 ? 1 : 1 + Float(min(0.1, max(-0.1, gap * 0.25)))
        if abs(video.rate - rate) > 0.015 { video.rate = rate }
    }

    private func seek(_ video: AVPlayer, to seconds: Double) {
        let started = Date()
        seekStarted = started
        lastSeek = started
        let tolerance = CMTime(seconds: 0.15, preferredTimescale: 600)
        video.seek(to: CMTime(seconds: max(0, seconds), preferredTimescale: 600), toleranceBefore: tolerance, toleranceAfter: tolerance) { [weak self] done in
            Task { @MainActor in
                guard let self, self.seekStarted == started else { return }
                self.seekStarted = nil
                if done { self.latency = min(2, 0.5 * self.latency + 0.5 * Date().timeIntervalSince(started)) }
            }
        }
    }
}

/// Le clip du titre qui joue dans l'app, dans le lecteur : l'image (muette) suit la musique, qui continue de sortir
/// du fichier du morceau. Elle s'affiche tout de suite ; le serveur calcule pendant ce temps où le morceau commence dans
/// le clip (`shift`), et l'image se recale dès qu'il le sait.
@MainActor
final class LocalClipFollower: ObservableObject {
    enum Phase: Equatable {
        case loading, showing
        /// Ce titre n'a pas de clip.
        case none
        /// Le clip existe mais ne se charge pas : on propose de réessayer.
        case failed
    }

    @Published private(set) var phase: Phase = .loading
    @Published private(set) var player: AVPlayer?
    @Published private(set) var note: String?

    private var key: String?
    private var track: Track?
    private var info: ClipInfo?
    private var task: Task<Void, Never>?
    private var openedAt = Date.distantPast
    private var openings = 0
    private let sync = ClipSync()

    private static let maxOpenings = 3
    /// Le serveur peut devoir préparer le fichier avant d'envoyer la première image.
    private static let openTimeout: TimeInterval = 30

    func run(music: PlayerManager) async {
        while !Task.isCancelled {
            tick(music)
            try? await Task.sleep(for: .milliseconds(200))
        }
        stop()
    }

    func retry() {
        guard let track else { return }
        stop()
        key = track.id
        load(track)
    }

    private func tick(_ music: PlayerManager) {
        guard let track = music.current else { stop(); return }
        if key != track.id {
            stop()
            key = track.id
            load(track)
        }
        guard let video = player, let item = video.currentItem else { return }
        let waited = Date().timeIntervalSince(openedAt)
        if item.status == .failed || (item.status == .unknown && waited > Self.openTimeout) {
            reopen()
            return
        }
        guard item.status == .readyToPlay else {
            if waited > 5 { note = "Le clip se prépare…" }
            return
        }
        if phase != .showing {
            phase = .showing
            note = nil
        }
        sync.follow(video, want: music.exactPositionSeconds + (info?.shift ?? 0), playing: music.isPlaying && !music.isLoading)
    }

    private func load(_ track: Track) {
        self.track = track
        phase = .loading
        note = nil
        guard Track.clipSources.contains(track.source) else { phase = .none; return }
        let key = track.id
        task = Task { [weak self] in
            var found: ClipInfo?
            for attempt in 0..<3 where found == nil {
                if attempt > 0 { try? await Task.sleep(for: .seconds(attempt)) }
                guard !Task.isCancelled else { return }
                found = try? await APIClient.shared.clipInfo(source: track.source, id: track.sourceId, mix: true)
            }
            guard let self, self.key == key, !Task.isCancelled else { return }
            guard let found else { self.phase = .failed; return }
            self.info = found
            guard found.available, found.videoPath != nil else { self.phase = .none; return }
            self.open()
            // Le calage se prépare sur le serveur (il compare le son du clip au morceau) : deux minutes au plus.
            var latest = found
            for _ in 0..<40 where latest.mix == "pending" {
                try? await Task.sleep(for: .seconds(3))
                guard !Task.isCancelled else { return }
                guard let again = try? await APIClient.shared.clipInfo(source: track.source, id: track.sourceId, mix: true) else { continue }
                guard self.key == key else { return }
                latest = again
                self.info = again
            }
        }
    }

    private func open() {
        guard let path = info?.videoPath, let asset = try? APIClient.shared.clipAsset(path: path) else { phase = .failed; return }
        openings += 1
        openedAt = Date()
        sync.reset()
        let video = AVPlayer(playerItem: AVPlayerItem(asset: AVURLAsset(url: asset.url, options: ["AVURLAssetHTTPHeaderFieldsKey": asset.headers])))
        video.isMuted = true
        // La musique garde la main sur l'écran verrouillé et la mise en veille.
        video.preventsDisplaySleepDuringVideoPlayback = false
        player = video
    }

    private func reopen() {
        player?.pause()
        player = nil
        phase = .loading
        guard openings < Self.maxOpenings else { phase = .failed; note = nil; return }
        open()
    }

    func stop() {
        task?.cancel()
        task = nil
        player?.pause()
        player = nil
        key = nil
        info = nil
        openings = 0
        sync.reset()
        phase = .loading
        note = nil
    }
}

extension Track {
    /// Sources dont les titres peuvent avoir un clip.
    static let clipSources: Set<String> = ["deezer", "apple", "spotify", "youtube", "soundcloud"]
}

/// Le clip dans le lecteur : l'image sous le titre, sans quitter la musique.
struct LocalClipPanel: View {
    @ObservedObject var follower: LocalClipFollower
    /// Plein écran (le clip joue alors seul, avec son propre son).
    var openFull: () -> Void

    var body: some View {
        VStack(spacing: 16) {
            Spacer(minLength: 0)
            ZStack {
                Color.black
                ClipVideoSurface(player: follower.player)
                    .opacity(follower.phase == .showing ? 1 : 0)
                overlay
            }
            .aspectRatio(16 / 9, contentMode: .fit)
            .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
            .shadow(color: .black.opacity(0.4), radius: 26, y: 16)
            .contentShape(Rectangle())
            .onTapGesture { if follower.phase == .showing { openFull() } }
            .animation(Motion.smooth, value: follower.phase)
            if follower.phase == .failed {
                HStack(spacing: 12) {
                    PillButton(title: "Réessayer", systemImage: "arrow.clockwise", kind: .secondary) { follower.retry() }
                    PillButton(title: "En grand", systemImage: "play.rectangle.fill", kind: .secondary, action: openFull)
                }
            } else if follower.phase != .none {
                Button(action: openFull) {
                    Label("Plein écran", systemImage: "arrow.up.left.and.arrow.down.right")
                        .font(Typo.caption).foregroundStyle(Tone.secondary)
                }
                .buttonStyle(.pressable(scale: 0.95))
            }
            Spacer(minLength: 0)
        }
    }

    @ViewBuilder
    private var overlay: some View {
        switch follower.phase {
        case .showing: EmptyView()
        case .loading:
            VStack(spacing: 10) {
                ProgressView().tint(.white)
                if let note = follower.note { Text(note).font(Typo.rowSubtitle).foregroundStyle(Tone.secondary) }
            }
            .transition(.opacity)
        case .none: Text("Pas de clip pour ce titre").font(Typo.rowSubtitle).foregroundStyle(Tone.secondary)
        case .failed: Text("Le clip ne se charge pas").font(Typo.rowSubtitle).foregroundStyle(Tone.secondary)
        }
    }
}
