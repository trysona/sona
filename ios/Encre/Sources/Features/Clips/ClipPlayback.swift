import AVFoundation
import SwiftUI

/// Lit le clip d'un titre : l'image et le son viennent de deux fichiers (comme sur le web), réunis en une seule
/// piste pour rester synchrones.
@MainActor
final class ClipPlayback: ObservableObject {
    enum Phase: Equatable {
        case loading, ready
        /// Ce titre n'a pas de clip.
        case unavailable
        /// Le clip existe mais ne se charge pas (réseau, YouTube) : on propose de réessayer.
        case failed
    }

    @Published private(set) var phase: Phase = .loading
    @Published private(set) var player: AVPlayer?
    @Published private(set) var progress = 0.0
    @Published private(set) var isPaused = false
    /// L'image s'est arrêtée en route, le temps que la suite arrive.
    @Published private(set) var buffering = false
    /// Première attente plus longue que d'habitude : le serveur prépare le fichier.
    @Published private(set) var slow = false
    /// Appelé quand le clip arrive au bout (on enchaîne sur le suivant).
    var onEnd: () -> Void = {}

    private var loadId = UUID()
    private var timeObserver: Any?
    private var endObserver: NSObjectProtocol?
    private var mixTask: Task<Void, Never>?
    private var watchTask: Task<Void, Never>?
    private var duration = CMTime.zero
    private var videoPath: String?
    private var currentAudioPath: String?
    /// Avance du clip sur le morceau, en secondes (une intro, par exemple) : clip = morceau + `shift`.
    private var shift = 0.0

    private static let attempts = 3
    /// Au-delà, l'essai est abandonné et relancé (le serveur a pu préparer le fichier entre-temps).
    private static let composeTimeout: Duration = .seconds(35)
    private static let stallLimit: TimeInterval = 12

    private enum Failure: Error { case noVideo, noSound }

    /// `musicAt` : où en est le morceau quand on passe au clip ; le clip s'ouvre au même endroit.
    func load(_ track: Track, musicAt: Double? = nil) async {
        let id = UUID()
        loadId = id
        stop()
        phase = .loading
        slow = false
        // Sans lecture de musique avant, la session audio n'est pas encore en « lecture » : le son du clip se tairait
        // avec le mode silencieux.
        try? AVAudioSession.sharedInstance().setCategory(.playback)
        let patience = Task { [weak self] in
            try? await Task.sleep(for: .seconds(4))
            guard !Task.isCancelled, let self, self.loadId == id, self.phase == .loading else { return }
            self.slow = true
        }
        defer { patience.cancel() }
        for attempt in 0..<Self.attempts {
            if attempt > 0 { try? await Task.sleep(for: .seconds(attempt)) }
            guard loadId == id, !Task.isCancelled else { return }
            guard let info = try? await APIClient.shared.clipInfo(source: track.source, id: track.sourceId) else { continue }
            guard loadId == id, !Task.isCancelled else { return }
            guard info.available, let path = info.videoPath else { phase = .unavailable; return }
            guard let built = try? await compose(videoPath: path, audioPath: info.audioPath, lastTry: attempt == Self.attempts - 1) else { continue }
            guard loadId == id, !Task.isCancelled else { return }
            videoPath = path
            shift = info.shift ?? 0
            show(built, audioPath: info.audioPath, at: musicAt.map { $0 + shift })
            watch(id: id)
            // Le son de Sona (à la place de celui du clip) se prépare sur le serveur pendant qu'on regarde.
            if info.mix == "pending" { watchMix(track: track, videoPath: path, id: id) }
            return
        }
        if loadId == id, !Task.isCancelled { phase = .failed }
    }

    private func show(_ built: Built, audioPath: String?, at start: Double?) {
        try? AVAudioSession.sharedInstance().setActive(true)
        let item = AVPlayerItem(asset: built.asset)
        let player = AVPlayer(playerItem: item)
        self.player = player
        duration = built.duration
        currentAudioPath = audioPath
        observeEnd(of: item)
        timeObserver = player.addPeriodicTimeObserver(forInterval: CMTime(seconds: 0.25, preferredTimescale: 600), queue: .main) { [weak self] time in
            Task { @MainActor in
                guard let self, self.duration.seconds > 0 else { return }
                self.progress = min(1, max(0, time.seconds / self.duration.seconds))
            }
        }
        isPaused = false
        phase = .ready
        if let start, start > 1, start < built.duration.seconds - 2 {
            progress = start / built.duration.seconds
            let tolerance = CMTime(seconds: 0.3, preferredTimescale: 600)
            player.seek(to: CMTime(seconds: start, preferredTimescale: 600), toleranceBefore: tolerance, toleranceAfter: tolerance)
        }
        player.play()
    }

    /// L'endroit du morceau qui correspond à l'image affichée, pour que la musique reprenne là. `nil` : rien n'a joué.
    var musicPosition: Double? {
        guard phase == .ready, let seconds = player?.currentTime().seconds, seconds.isFinite else { return nil }
        return max(0, seconds - shift)
    }

    /// Surveille la lecture : un fichier qui échoue, ou une image arrêtée trop longtemps, est rechargé au même endroit.
    private func watch(id: UUID) {
        watchTask = Task { [weak self] in
            var stalledSince: Date?
            var rebuilds = 0
            while !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(500))
                guard !Task.isCancelled, let self, self.loadId == id, let player = self.player else { return }
                let waiting = !self.isPaused && player.timeControlStatus == .waitingToPlayAtSpecifiedRate
                if self.buffering != waiting { self.buffering = waiting }
                stalledSince = waiting ? (stalledSince ?? Date()) : nil
                let stuck = stalledSince.map { Date().timeIntervalSince($0) > Self.stallLimit } ?? false
                guard player.currentItem?.status == .failed || stuck, let path = self.videoPath else { continue }
                guard rebuilds < Self.attempts else {
                    self.player?.pause()
                    self.buffering = false
                    self.phase = .failed
                    return
                }
                rebuilds += 1
                stalledSince = nil
                await self.replace(videoPath: path, audioPath: self.currentAudioPath, id: id)
            }
        }
    }

    private typealias Built = (asset: AVMutableComposition, duration: CMTime)

    /// L'image et le son du clip, réunis en une seule piste pour rester synchrones. Les deux fichiers s'ouvrent en même temps.
    /// Sans son, on préfère recommencer ; au dernier essai, un clip muet vaut mieux que rien.
    private func compose(videoPath: String, audioPath: String?, lastTry: Bool = false) async throws -> Built {
        let video = try APIClient.shared.clipAsset(path: videoPath)
        let options: [String: Any] = ["AVURLAssetHTTPHeaderFieldsKey": video.headers]
        let videoAsset = AVURLAsset(url: video.url, options: options)
        let audioAsset = audioPath.flatMap { try? APIClient.shared.clipAsset(path: $0) }.map { AVURLAsset(url: $0.url, options: options) }
        // `loadTracks` n'a pas de délai à lui : sans ce garde-fou (l'annulation le fait échouer), une réponse qui ne vient pas
        // laissait le sablier tourner.
        let guardTask = Task { @MainActor in
            try await Task.sleep(for: Self.composeTimeout)
            videoAsset.cancelLoading()
            audioAsset?.cancelLoading()
        }
        defer { guardTask.cancel() }

        async let videoParts = Self.parts(of: videoAsset, type: .video)
        async let audioParts = Self.optionalParts(of: audioAsset)
        let sourceVideo = try await videoParts
        let sourceAudio = await audioParts
        if audioAsset != nil, sourceAudio == nil, !lastTry { throw Failure.noSound }

        let composition = AVMutableComposition()
        guard let videoTrack = composition.addMutableTrack(withMediaType: .video, preferredTrackID: kCMPersistentTrackID_Invalid) else { throw Failure.noVideo }
        var duration = sourceVideo.duration
        if let sourceAudio { duration = CMTimeMinimum(duration, sourceAudio.duration) }
        guard duration.isNumeric, duration > .zero else { throw Failure.noVideo }
        let range = CMTimeRange(start: .zero, duration: duration)
        try videoTrack.insertTimeRange(range, of: sourceVideo.track, at: .zero)
        videoTrack.preferredTransform = (try? await sourceVideo.track.load(.preferredTransform)) ?? .identity
        if let sourceAudio,
           let audioTrack = composition.addMutableTrack(withMediaType: .audio, preferredTrackID: kCMPersistentTrackID_Invalid) {
            try audioTrack.insertTimeRange(range, of: sourceAudio.track, at: .zero)
        }
        return (composition, duration)
    }

    private struct Part: @unchecked Sendable {
        let track: AVAssetTrack
        let duration: CMTime
    }

    private nonisolated static func parts(of asset: AVURLAsset, type: AVMediaType) async throws -> Part {
        guard let track = try await asset.loadTracks(withMediaType: type).first else { throw Failure.noVideo }
        let duration = try await asset.load(.duration)
        guard duration.isNumeric else { throw Failure.noVideo }
        return Part(track: track, duration: duration)
    }

    private nonisolated static func optionalParts(of asset: AVURLAsset?) async -> Part? {
        guard let asset else { return nil }
        return try? await parts(of: asset, type: .audio)
    }

    private func observeEnd(of item: AVPlayerItem) {
        if let endObserver { NotificationCenter.default.removeObserver(endObserver) }
        endObserver = NotificationCenter.default.addObserver(
            forName: .AVPlayerItemDidPlayToEndTime, object: item, queue: .main
        ) { [weak self] _ in
            Task { @MainActor in self?.onEnd() }
        }
    }

    /// Redemande le clip toutes les 5 s (2 min au plus) : dès que le son de Sona est prêt, on le met à la place du son
    /// du clip, au même endroit de la lecture.
    private func watchMix(track: Track, videoPath: String, id: UUID) {
        mixTask = Task { [weak self] in
            for _ in 0..<24 {
                try? await Task.sleep(for: .seconds(5))
                guard !Task.isCancelled, let self, self.loadId == id else { return }
                guard let info = try? await APIClient.shared.clipInfo(source: track.source, id: track.sourceId) else { continue }
                self.shift = info.shift ?? self.shift
                if info.mix == "ready", let audioPath = info.audioPath, audioPath != self.currentAudioPath {
                    await self.replace(videoPath: videoPath, audioPath: audioPath, id: id)
                    return
                }
                if info.mix != "pending" { return }
            }
        }
    }

    /// Recharge le clip (autre son, ou fichier en panne) sans bouger de l'endroit où l'on en est.
    private func replace(videoPath: String, audioPath: String?, id: UUID) async {
        guard let built = try? await compose(videoPath: videoPath, audioPath: audioPath),
              loadId == id, let player else { return }
        let position = player.currentTime()
        let item = AVPlayerItem(asset: built.asset)
        duration = built.duration
        currentAudioPath = audioPath
        player.replaceCurrentItem(with: item)
        observeEnd(of: item)
        _ = await player.seek(to: position, toleranceBefore: .zero, toleranceAfter: .zero)
        if !isPaused && loadId == id { player.play() }
    }

    func seek(toFraction fraction: Double) {
        guard let player, duration.seconds > 0 else { return }
        let fraction = min(1, max(0, fraction))
        progress = fraction
        player.seek(to: CMTime(seconds: fraction * duration.seconds, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: CMTime(seconds: 0.3, preferredTimescale: 600))
    }

    var durationSeconds: Double { duration.seconds.isFinite ? duration.seconds : 0 }

    func togglePause() {
        guard let player else { return }
        if isPaused { player.play() } else { player.pause() }
        isPaused.toggle()
    }

    func stop() {
        mixTask?.cancel()
        mixTask = nil
        watchTask?.cancel()
        watchTask = nil
        buffering = false
        if let timeObserver, let player { player.removeTimeObserver(timeObserver) }
        timeObserver = nil
        if let endObserver { NotificationCenter.default.removeObserver(endObserver) }
        endObserver = nil
        player?.pause()
        player = nil
        progress = 0
    }
}

/// L'image du clip, sans commandes : c'est notre propre habillage qui commande la lecture.
struct ClipVideoSurface: UIViewRepresentable {
    let player: AVPlayer?

    func makeUIView(context: Context) -> SurfaceView { SurfaceView() }

    func updateUIView(_ view: SurfaceView, context: Context) {
        view.playerLayer.player = player
    }

    final class SurfaceView: UIView {
        override class var layerClass: AnyClass { AVPlayerLayer.self }
        var playerLayer: AVPlayerLayer {
            // `layerClass` garantit le type : le repli ne sert qu'à contenter le compilateur.
            layer as? AVPlayerLayer ?? AVPlayerLayer()
        }

        override init(frame: CGRect) {
            super.init(frame: frame)
            backgroundColor = .black
            playerLayer.videoGravity = .resizeAspect
        }

        required init?(coder: NSCoder) { fatalError("init(coder:) n'est pas utilisé") }
    }
}
