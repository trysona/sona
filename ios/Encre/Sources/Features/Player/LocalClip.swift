import AVFoundation
import SwiftUI

/// Le clip du titre qui joue dans l'app, dans le lecteur : l'image (muette) suit la musique, qui continue de sortir
/// du fichier du morceau. Calé avec le décalage du morceau dans le clip (`shift`) que le serveur calcule en
/// préparant le son de Sona ; tant qu'il n'est pas prêt, on attend plutôt que d'afficher une image décalée.
@MainActor
final class LocalClipFollower: ObservableObject {
    @Published private(set) var player: AVPlayer?
    @Published private(set) var note = "Recherche du clip…"
    /// Pas de clip, ou un clip qu'on ne peut pas caler sur le morceau (monté autrement) : on propose le plein écran.
    @Published private(set) var unsynced = false

    private var key: String?
    private var info: ClipInfo?
    private var task: Task<Void, Never>?
    private var video: AVPlayer?
    private var seeking = false

    func run(music: PlayerManager) async {
        while !Task.isCancelled {
            tick(music)
            try? await Task.sleep(for: .milliseconds(250))
        }
        stop()
    }

    private func tick(_ music: PlayerManager) {
        guard let track = music.current else { stop(); return }
        if key != track.id {
            stop()
            key = track.id
            load(track)
        }
        guard let video, player != nil, let shift = shift else { return }
        let want = max(0, music.exactPositionSeconds + shift)
        let current = video.currentTime().seconds
        let drift = current.isFinite ? abs(current - want) : .infinity
        if !seeking, drift > (music.isPlaying ? 0.7 : 0.2) {
            seeking = true
            let tolerance = CMTime(seconds: 0.2, preferredTimescale: 600)
            video.seek(to: CMTime(seconds: want, preferredTimescale: 600), toleranceBefore: tolerance, toleranceAfter: tolerance) { [weak self] _ in
                Task { @MainActor in self?.seeking = false }
            }
        }
        if !music.isPlaying { video.pause() } else if video.timeControlStatus == .paused { video.play() }
    }

    /// Où le morceau commence dans le clip, une fois le son de Sona prêt (sinon on ne sait pas caler).
    private var shift: Double? { info?.mix == "ready" ? (info?.shift ?? 0) : nil }

    private func load(_ track: Track) {
        guard ["deezer", "apple", "spotify", "youtube", "soundcloud"].contains(track.source) else {
            note = "Pas de clip pour ce titre"
            unsynced = true
            return
        }
        let key = track.id
        task = Task { [weak self] in
            var polls = 0
            while !Task.isCancelled {
                guard let found = try? await APIClient.shared.clipInfo(source: track.source, id: track.sourceId) else {
                    self?.fail("Clip indisponible", for: key)
                    return
                }
                guard let self, self.key == key else { return }
                self.info = found
                guard found.available, let path = found.videoPath else { self.fail("Pas de clip pour ce titre", for: key); return }
                // Monté autrement que le morceau : ni décalage ni paroles communs, le plein écran fait mieux.
                if found.ownVersion == true { self.fail("Ce clip est monté autrement que le morceau", for: key); return }
                if found.mix == "ready" {
                    if self.video == nil, let asset = try? APIClient.shared.clipAsset(path: path) {
                        let player = AVPlayer(playerItem: AVPlayerItem(asset: AVURLAsset(url: asset.url, options: ["AVURLAssetHTTPHeaderFieldsKey": asset.headers])))
                        player.isMuted = true
                        player.automaticallyWaitsToMinimizeStalling = false
                        self.video = player
                        self.player = player
                    }
                    return
                }
                guard found.mix == "pending", polls < 12 else { self.fail("Ce clip ne peut pas être calé sur le morceau", for: key); return }
                self.note = "Synchronisation du clip…"
                polls += 1
                try? await Task.sleep(for: .seconds(3))
            }
        }
    }

    private func fail(_ message: String, for id: String) {
        guard key == id else { return }
        note = message
        unsynced = true
    }

    func stop() {
        task?.cancel()
        task = nil
        video?.pause()
        video = nil
        player = nil
        key = nil
        info = nil
        seeking = false
        unsynced = false
        note = "Recherche du clip…"
    }
}

/// L'onglet « clip » du lecteur : l'image du clip sous le titre, dans l'app.
struct LocalClipPanel: View {
    @ObservedObject var follower: LocalClipFollower
    /// Plein écran (le clip joue alors seul, avec son propre son).
    var openFull: () -> Void

    var body: some View {
        VStack(spacing: 14) {
            Spacer(minLength: 0)
            ZStack {
                Color.black
                ClipVideoSurface(player: follower.player)
                if follower.player == nil {
                    VStack(spacing: 10) {
                        if !follower.unsynced { ProgressView().tint(.white) }
                        Text(follower.note).font(Typo.rowSubtitle).foregroundStyle(Tone.secondary)
                    }
                }
            }
            .aspectRatio(16 / 9, contentMode: .fit)
            .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
            .shadow(color: .black.opacity(0.4), radius: 26, y: 16)
            if follower.unsynced {
                PillButton(title: "Ouvrir le clip", systemImage: "play.rectangle.fill", kind: .secondary) { openFull() }
            } else {
                Button(action: openFull) {
                    Label("Plein écran", systemImage: "arrow.up.left.and.arrow.down.right")
                        .font(Typo.caption).foregroundStyle(Tone.secondary)
                }
                .buttonStyle(.pressable(scale: 0.95))
            }
            Spacer(minLength: 0)
        }
    }
}
