import AVFoundation
import SwiftUI

/// Lit le clip d'un titre : l'image et le son viennent de deux fichiers (comme sur le web), réunis en une seule
/// piste pour rester synchrones.
@MainActor
final class ClipPlayback: ObservableObject {
    enum Phase { case loading, ready, unavailable }

    @Published private(set) var phase: Phase = .loading
    @Published private(set) var player: AVPlayer?
    @Published private(set) var progress = 0.0
    @Published private(set) var isPaused = false
    /// Appelé quand le clip arrive au bout (on enchaîne sur le suivant).
    var onEnd: () -> Void = {}

    private var loadId = UUID()
    private var timeObserver: Any?
    private var endObserver: NSObjectProtocol?

    func load(_ track: Track) async {
        let id = UUID()
        loadId = id
        stop()
        phase = .loading
        do {
            let info = try await APIClient.shared.clipInfo(source: track.source, id: track.sourceId)
            guard loadId == id else { return }
            guard info.available, let videoPath = info.videoPath else { phase = .unavailable; return }
            let video = try APIClient.shared.clipAsset(path: videoPath)
            let options: [String: Any] = ["AVURLAssetHTTPHeaderFieldsKey": video.headers]
            let videoAsset = AVURLAsset(url: video.url, options: options)
            var audioAsset: AVURLAsset?
            if let audioPath = info.audioPath, let audio = try? APIClient.shared.clipAsset(path: audioPath) {
                audioAsset = AVURLAsset(url: audio.url, options: options)
            }

            let composition = AVMutableComposition()
            guard let sourceVideo = try await videoAsset.loadTracks(withMediaType: .video).first,
                  let videoTrack = composition.addMutableTrack(withMediaType: .video, preferredTrackID: kCMPersistentTrackID_Invalid)
            else { phase = .unavailable; return }
            var duration = try await videoAsset.load(.duration)
            var sourceAudio: AVAssetTrack?
            if let audioAsset, let found = try? await audioAsset.loadTracks(withMediaType: .audio).first,
               let audioDuration = try? await audioAsset.load(.duration), audioDuration.isNumeric {
                sourceAudio = found
                duration = CMTimeMinimum(duration, audioDuration)
            }
            guard loadId == id, duration.isNumeric, duration > .zero else { phase = .unavailable; return }
            let range = CMTimeRange(start: .zero, duration: duration)
            try videoTrack.insertTimeRange(range, of: sourceVideo, at: .zero)
            videoTrack.preferredTransform = (try? await sourceVideo.load(.preferredTransform)) ?? .identity
            if let sourceAudio,
               let audioTrack = composition.addMutableTrack(withMediaType: .audio, preferredTrackID: kCMPersistentTrackID_Invalid) {
                try audioTrack.insertTimeRange(range, of: sourceAudio, at: .zero)
            }

            guard loadId == id else { return }
            try? AVAudioSession.sharedInstance().setActive(true)
            let item = AVPlayerItem(asset: composition)
            let player = AVPlayer(playerItem: item)
            self.player = player
            endObserver = NotificationCenter.default.addObserver(
                forName: .AVPlayerItemDidPlayToEndTime, object: item, queue: .main
            ) { [weak self] _ in
                Task { @MainActor in self?.onEnd() }
            }
            timeObserver = player.addPeriodicTimeObserver(forInterval: CMTime(seconds: 0.25, preferredTimescale: 600), queue: .main) { [weak self] time in
                Task { @MainActor in
                    guard let self, duration.seconds > 0 else { return }
                    self.progress = min(1, max(0, time.seconds / duration.seconds))
                }
            }
            isPaused = false
            phase = .ready
            player.play()
        } catch {
            if loadId == id { phase = .unavailable }
        }
    }

    func togglePause() {
        guard let player else { return }
        if isPaused { player.play() } else { player.pause() }
        isPaused.toggle()
    }

    func stop() {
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
