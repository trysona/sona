import AVFoundation
import SwiftUI

/// Ce que la télécommande montre en plus de la pochette, calé sur l'appareil piloté : le clip (quand il
/// joue sur lui) et les paroles. Une seule boucle, tant que l'écran de la télécommande est ouvert.
///
/// Quand le clip joue sur l'appareil, sa position est celle du clip (pas celle du morceau) : l'image la
/// suit telle quelle, les paroles retirent le décalage du morceau dans le clip.
@MainActor
final class RemoteFollower: ObservableObject {
    enum LyricsState: Equatable { case loading, ready, none }

    @Published private(set) var lyrics: Lyrics?
    @Published private(set) var lyricsState: LyricsState = .loading
    @Published private(set) var active = -1
    @Published private(set) var clipPlayer: AVPlayer?
    @Published private(set) var clipNote = "Recherche du clip…"
    /// Durée du clip (la barre de progression s'y rapporte tant qu'il joue sur l'appareil).
    @Published private(set) var clipDuration: Double?

    private var clipKey: String?
    private var lyricsKey: String?
    private var trackId: String?
    private var warmedTrack: String?
    private var info: ClipInfo?
    private var infoTask: Task<Void, Never>?
    private var polls = 0
    private var seeking = false
    private var infoFailed = false

    func run() async {
        while !Task.isCancelled {
            tick()
            try? await Task.sleep(for: .milliseconds(250))
        }
        stopClip()
    }

    /// Décalage des paroles réglé pour ce titre dans Réglages du lecteur (positif : elles arrivent plus tôt).
    var lyricsOffset: Double { trackId.map { LyricsOptions.storedOffset(for: $0) } ?? 0 }

    /// Décalage du morceau dans le clip, quand le son de Sona y est calé (sinon 0 : le son du clip suffit).
    private var shift: Double { info?.mix == "ready" ? (info?.shift ?? 0) : 0 }

    private func tick() {
        let connect = ConnectManager.shared
        guard let device = connect.remoteTarget else { stopClip(); return }
        let now = connect.now(on: device)
        guard let track = now.track else { stopClip(); resetLyrics(); return }
        trackId = track.id
        if let height = device.clip {
            followClip(track: track, height: height, now: now)
        } else {
            stopClip()
            // Le serveur cherche le clip et prépare ses adresses dès qu'on le demande : on le fait à l'avance, pour que
            // « Lancer le clip » n'attende plus la recherche (une fois par titre).
            if warmedTrack != track.id, ["web", "desktop"].contains(device.kind),
               ["deezer", "apple", "spotify", "youtube", "soundcloud"].contains(track.source) {
                warmedTrack = track.id
                Task { _ = try? await APIClient.shared.clipInfo(source: track.source, id: track.sourceId, height: 1080) }
            }
        }
        loadLyrics(for: track, waitingForClip: device.clip != nil && info == nil && !infoFailed)
        updateActive(track: track, position: now.position, clipOn: device.clip != nil)
    }

    // MARK: Clip

    private func followClip(track: Track, height: Int, now: ConnectManager.RemoteNow) {
        let key = "\(track.id)|\(height)"
        if clipKey != key {
            stopClip()
            clipKey = key
            fetchInfo(track: track, height: height, key: key)
        }
        guard let player = clipPlayer else { return }
        let want = max(0, now.position)
        let current = player.currentTime().seconds
        let drift = current.isFinite ? abs(current - want) : .infinity
        if !seeking, drift > (now.paused ? 0.2 : 0.7) {
            seeking = true
            let tolerance = CMTime(seconds: 0.2, preferredTimescale: 600)
            player.seek(to: CMTime(seconds: want, preferredTimescale: 600), toleranceBefore: tolerance, toleranceAfter: tolerance) { [weak self] _ in
                Task { @MainActor in self?.seeking = false }
            }
        }
        if now.paused { player.pause() } else if player.timeControlStatus == .paused { player.play() }
    }

    /// Même hauteur d'image que sur l'appareil : le fichier est déjà prêt sur le serveur, rien à attendre.
    private func fetchInfo(track: Track, height: Int, key: String) {
        infoTask?.cancel()
        infoTask = Task { [weak self] in
            do {
                let found = try await APIClient.shared.clipInfo(source: track.source, id: track.sourceId, height: height)
                guard let self, self.clipKey == key, !Task.isCancelled else { return }
                self.info = found
                self.clipDuration = found.durationSeconds.map(Double.init)
                if self.clipPlayer == nil {
                    guard found.available, let path = found.videoPath else { self.clipNote = "Pas de clip pour ce titre"; self.infoFailed = true; return }
                    let video = try APIClient.shared.clipAsset(path: path, height: height)
                    let asset = AVURLAsset(url: video.url, options: ["AVURLAssetHTTPHeaderFieldsKey": video.headers])
                    let player = AVPlayer(playerItem: AVPlayerItem(asset: asset))
                    player.isMuted = true
                    player.automaticallyWaitsToMinimizeStalling = false
                    self.clipPlayer = player
                    self.clipNote = ""
                }
                // Le son de Sona se prépare pendant que le clip joue : on redemande jusqu'à ce qu'il soit prêt (le décalage des paroles en dépend).
                if found.mix == "pending", self.polls < 8 {
                    self.polls += 1
                    try? await Task.sleep(for: .seconds(5))
                    if !Task.isCancelled, self.clipKey == key { self.fetchInfo(track: track, height: height, key: key) }
                }
            } catch {
                if let self, self.clipKey == key, self.clipPlayer == nil { self.clipNote = "Clip indisponible"; self.infoFailed = true }
            }
        }
    }

    private func stopClip() {
        infoTask?.cancel()
        infoTask = nil
        clipPlayer?.pause()
        clipPlayer = nil
        clipKey = nil
        info = nil
        polls = 0
        seeking = false
        infoFailed = false
        clipDuration = nil
        clipNote = "Recherche du clip…"
    }

    // MARK: Paroles

    private func resetLyrics() {
        lyricsKey = nil
        lyrics = nil
        lyricsState = .loading
        active = -1
    }

    /// Paroles du titre ; celles de la version du clip quand il est monté autrement que le morceau (autre durée).
    private func loadLyrics(for track: Track, waitingForClip: Bool) {
        if waitingForClip { return }
        let own = info?.ownVersion == true ? info?.durationSeconds : nil
        let key = "\(track.id)|\(own ?? 0)"
        guard lyricsKey != key else { return }
        lyricsKey = key
        lyrics = nil
        lyricsState = .loading
        active = -1
        Task { [weak self] in
            let found = try? await APIClient.shared.lyrics(for: track, duration: own)
            guard let self, self.lyricsKey == key else { return }
            if let found, found.instrumental || !found.lines.isEmpty {
                self.lyrics = found
                self.lyricsState = .ready
            } else {
                self.lyrics = nil
                self.lyricsState = .none
            }
        }
    }

    private func updateActive(track: Track, position: Double, clipOn: Bool) {
        guard let lyrics, lyrics.synced else {
            if active != -1 { active = -1 }
            return
        }
        let time = position - (clipOn ? shift : 0) + 0.25 + LyricsTiming.latency + LyricsOptions.storedOffset(for: track.id)
        var result = -1
        for (index, line) in lyrics.lines.enumerated() {
            guard let start = line.time else { continue }
            if start <= time { result = index } else { break }
        }
        if result != active { active = result }
    }

    /// Position de la lecture dans le temps du morceau (celui des paroles) : retire le décalage quand le clip joue sur l'appareil.
    func lyricsPosition() -> Double {
        let connect = ConnectManager.shared
        guard let device = connect.remoteTarget else { return 0 }
        return connect.now(on: device).position - (device.clip != nil ? shift : 0)
    }

    /// Position à demander à l'appareil pour amener la ligne `time` à l'écoute (dans sa propre horloge : celle du clip s'il le joue).
    func position(forLine time: Double, track: Track, clipOn: Bool) -> Double {
        max(0, time - LyricsOptions.storedOffset(for: track.id) + (clipOn ? shift : 0))
    }
}

/// Paroles du titre qui joue sur l'appareil, dans le style du lecteur : la ligne chantée en pleine couleur,
/// les autres estompées et floutées d'autant plus qu'elles sont loin ; un appui sur une ligne y amène la lecture.
struct RemoteLyricsPanel: View {
    @ObservedObject var follower: RemoteFollower
    /// La musique joue sur l'appareil (sinon les mots s'arrêtent où ils en sont).
    var playing: Bool
    var onSeek: (Double) -> Void

    var body: some View {
        switch follower.lyricsState {
        case .loading:
            ProgressView().tint(.white).frame(maxWidth: .infinity, maxHeight: .infinity)
        case .none:
            EmptyState(systemImage: "quote.bubble", title: "Paroles indisponibles", message: "Pas de paroles pour ce titre.")
                .frame(maxHeight: .infinity)
        case .ready:
            if let lyrics = follower.lyrics {
                if lyrics.instrumental {
                    EmptyState(systemImage: "pianokeys", title: "Instrumental", message: "Pas de paroles, juste la musique.")
                        .frame(maxHeight: .infinity)
                } else {
                    lines(lyrics)
                }
            }
        }
    }

    /// La ligne chantée s'allume mot par mot (temps de la source, sinon répartis sur la ligne) ; les autres sont du texte simple.
    @ViewBuilder
    private func lineText(_ line: Lyrics.Line, index: Int, lyrics: Lyrics, isActive: Bool) -> some View {
        if isActive, !line.text.isEmpty {
            let next = lyrics.lines[(index + 1)...].lazy.compactMap(\.time).first
            KaraokeLine(
                words: KaraokeLine.timedWords(line, next: next),
                clock: { follower.lyricsPosition() }, offset: follower.lyricsOffset,
                active: true, isPlaying: playing
            )
        } else {
            Text(line.text.isEmpty ? "♪" : line.text).multilineTextAlignment(.leading)
        }
    }

    private func lines(_ lyrics: Lyrics) -> some View {
        let active = follower.active
        return ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 18) {
                    ForEach(Array(lyrics.lines.enumerated()), id: \.offset) { index, line in
                        let distance = lyrics.synced ? abs(index - max(active, 0)) : 0
                        let isActive = lyrics.synced && index == active
                        Button {
                            if lyrics.synced, let time = line.time { onSeek(time) }
                        } label: {
                            lineText(line, index: index, lyrics: lyrics, isActive: isActive)
                                .font(.system(size: 28, weight: .bold))
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .foregroundStyle(Tone.primary)
                                .opacity(!lyrics.synced || isActive ? 1 : max(0.25, 0.55 - Double(distance) * 0.08))
                                .blur(radius: lyrics.synced && !isActive ? min(3.5, Double(distance) * 0.9) : 0)
                                .scaleEffect(!lyrics.synced || isActive ? 1 : 0.96, anchor: .leading)
                                .animation(Motion.smooth, value: active)
                        }
                        .buttonStyle(.plain)
                        .id(index)
                    }
                }
                .padding(.vertical, 40)
            }
            .scrollIndicators(.hidden)
            .mask { EdgeFade() }
            .onChange(of: active) { _, new in
                guard new >= 0 else { return }
                withAnimation(Motion.smooth) { proxy.scrollTo(new, anchor: .center) }
            }
        }
    }
}
