import SwiftUI

/// Un clip à plein écran, avec la suite : on passe au suivant à la fin, ou d'un geste.
struct ClipPlayerView: View {
    let tracks: [Track]
    @State var index: Int
    @Environment(\.dismiss) private var dismiss
    @EnvironmentObject private var music: PlayerManager
    @StateObject private var playback = ClipPlayback()
    /// « Réessayer » relance le chargement.
    @State private var attempt = 0
    @State private var resumesMusic = false
    /// Commandes masquées après quelques secondes ; un appui les ramène.
    @State private var showsControls = true
    @State private var activity = 0

    private var track: Track { tracks[min(max(index, 0), tracks.count - 1)] }

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            ClipVideoSurface(player: playback.player)
                .ignoresSafeArea()
                .opacity(playback.phase == .ready ? 1 : 0)
                .contentShape(Rectangle())
                .onTapGesture {
                    withAnimation(Motion.smooth) { showsControls.toggle() }
                    activity += 1
                }

            switch playback.phase {
            case .loading:
                VStack(spacing: 14) {
                    ProgressView().tint(.white).scaleEffect(1.3)
                    if playback.slow {
                        Text("Le clip se prépare…").font(Typo.rowSubtitle).foregroundStyle(Tone.secondary).transition(.opacity)
                    }
                }
                .animation(Motion.smooth, value: playback.slow)
            case .unavailable, .failed:
                VStack(spacing: 10) {
                    Image(systemName: playback.phase == .failed ? "wifi.exclamationmark" : "play.slash").font(.system(size: 34, weight: .semibold))
                    Text(playback.phase == .failed ? "Le clip ne se charge pas" : "Pas de clip pour ce titre").font(Typo.headline)
                    if playback.phase == .failed {
                        PillButton(title: "Réessayer", systemImage: "arrow.clockwise", kind: .secondary) { attempt += 1 }
                            .padding(.top, 6)
                    }
                    if tracks.count > 1 {
                        PillButton(title: "Suivant", systemImage: "forward.fill", kind: .secondary) { advance(1) }
                            .padding(.top, 6)
                    }
                }
                .foregroundStyle(Tone.primary)
                .padding(.horizontal, 60)
            case .ready:
                if playback.buffering {
                    ProgressView().tint(.white).scaleEffect(1.3).allowsHitTesting(false)
                } else if playback.isPaused {
                    Image(systemName: "play.fill")
                        .font(.system(size: 54, weight: .bold))
                        .foregroundStyle(.white.opacity(0.9))
                        .shadow(radius: 12)
                        .allowsHitTesting(false)
                }
            }

            if showsControls || playback.phase != .ready || playback.isPaused {
                VStack {
                    header
                    Spacer()
                    if playback.phase == .ready { footer }
                }
                .background {
                    LinearGradient(colors: [.black.opacity(0.55), .clear, .clear, .black.opacity(0.6)], startPoint: .top, endPoint: .bottom)
                        .ignoresSafeArea()
                        .allowsHitTesting(false)
                }
                .transition(.opacity)
            }
        }
        .task(id: "\(activity)#\(playback.isPaused)#\(playback.phase == .ready)#\(index)") {
            guard playback.phase == .ready, !playback.isPaused, showsControls else { return }
            try? await Task.sleep(for: .seconds(3.5))
            guard !Task.isCancelled else { return }
            withAnimation(.easeInOut(duration: 0.4)) { showsControls = false }
        }
        .preferredColorScheme(.dark)
        .statusBarHidden()
        .gesture(
            DragGesture(minimumDistance: 40).onEnded { value in
                if value.translation.height > 120, abs(value.translation.width) < 80 { dismiss() }
                else if value.translation.width < -80 { advance(1) }
                else if value.translation.width > 80 { advance(-1) }
            }
        )
        .task(id: "\(index)#\(attempt)") {
            if music.isPlaying { resumesMusic = true }
            // Clip du titre en cours : il s'ouvre où en est la musique (ou le clip, s'il vient d'être relancé).
            let position = music.current?.id == track.id ? playback.musicPosition ?? music.exactPositionSeconds : nil
            music.pause()
            await playback.load(track, musicAt: position)
        }
        .onAppear { playback.onEnd = { advance(1) } }
        .onDisappear {
            // La musique repart d'où en était le clip, pas d'où on l'avait laissée.
            if music.current?.id == track.id, let position = playback.musicPosition {
                let end = music.durationSeconds > 0 ? music.durationSeconds : Double(track.durationSeconds ?? 0)
                music.seek(toSeconds: end > 0 ? min(position, end * 0.99) : position)
            }
            playback.stop()
            // La musique que le clip avait mise en pause reprend.
            if resumesMusic, !music.isPlaying, music.current != nil { music.togglePlayPause() }
        }
        // Un clip se regarde en grand : l'iPhone peut se coucher.
        .onAppear { OrientationLock.allowLandscape(true) }
        .onDisappear { OrientationLock.allowLandscape(false) }
    }

    private var header: some View {
        HStack(alignment: .top) {
            VStack(alignment: .leading, spacing: 2) {
                Text(track.shownTitle).font(Typo.headline).lineLimit(1)
                Text(track.artistLine()).font(Typo.rowSubtitle).foregroundStyle(.white.opacity(0.75)).lineLimit(1)
            }
            .shadow(radius: 8)
            Spacer()
            Button { dismiss() } label: {
                Image(systemName: "xmark")
                    .font(.system(size: 15, weight: .bold))
                    .frame(width: 36, height: 36)
                    .background(.ultraThinMaterial, in: Circle())
            }
            .accessibilityLabel("Fermer")
        }
        .foregroundStyle(.white)
        .padding(.horizontal, 20)
        .padding(.top, 12)
    }

    private var footer: some View {
        VStack(spacing: 16) {
            HStack(spacing: 24) {
                if tracks.count > 1 {
                    Button { advance(-1) } label: { Image(systemName: "backward.fill").frame(width: 50, height: 50) }
                        .accessibilityLabel("Clip précédent")
                        .disabled(index <= 0)
                        .opacity(index <= 0 ? 0.35 : 1)
                }
                Button {
                    playback.togglePause()
                    activity += 1
                } label: {
                    Image(systemName: playback.isPaused ? "play.fill" : "pause.fill")
                        .font(.system(size: 32))
                        .contentTransition(.symbolEffect(.replace.downUp))
                        .frame(width: 60, height: 50)
                }
                .accessibilityLabel(playback.isPaused ? "Lecture" : "Pause")
                if tracks.count > 1 {
                    Button { advance(1) } label: { Image(systemName: "forward.fill").frame(width: 50, height: 50) }
                        .accessibilityLabel("Clip suivant")
                        .disabled(index >= tracks.count - 1)
                        .opacity(index >= tracks.count - 1 ? 0.35 : 1)
                }
            }
            .font(.system(size: 22))
            .foregroundStyle(.white)
            .buttonStyle(.pressable(scale: 0.85))
            PlayerScrubber(progress: playback.progress, duration: playback.durationSeconds) { fraction in
                playback.seek(toFraction: fraction)
            } onScrub: { _ in activity += 1 }
        }
        .padding(.horizontal, 20)
        .padding(.bottom, 24)
    }

    private func advance(_ step: Int) {
        let next = index + step
        guard tracks.indices.contains(next) else { return }
        index = next
    }
}

/// Un clip à ouvrir : la liste à suivre et celui par lequel on commence.
struct ClipLaunch: Identifiable {
    let tracks: [Track]
    let index: Int
    var id: String { "\(tracks[index].id)#\(index)" }
}
