import SwiftUI

/// Un clip à plein écran, avec la suite : on passe au suivant à la fin, ou d'un geste.
struct ClipPlayerView: View {
    let tracks: [Track]
    @State var index: Int
    @Environment(\.dismiss) private var dismiss
    @EnvironmentObject private var music: PlayerManager
    @StateObject private var playback = ClipPlayback()

    private var track: Track { tracks[min(max(index, 0), tracks.count - 1)] }

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            ClipVideoSurface(player: playback.player)
                .ignoresSafeArea()
                .opacity(playback.phase == .ready ? 1 : 0)
                .contentShape(Rectangle())
                .onTapGesture { playback.togglePause() }

            switch playback.phase {
            case .loading:
                ProgressView().tint(.white).scaleEffect(1.3)
            case .unavailable:
                VStack(spacing: 10) {
                    Image(systemName: "play.slash").font(.system(size: 34, weight: .semibold))
                    Text("Pas de clip pour ce titre").font(Typo.headline)
                    if tracks.count > 1 {
                        PillButton(title: "Suivant", systemImage: "forward.fill", kind: .secondary) { advance(1) }
                            .padding(.top, 6)
                    }
                }
                .foregroundStyle(Tone.primary)
            case .ready:
                if playback.isPaused {
                    Image(systemName: "play.fill")
                        .font(.system(size: 54, weight: .bold))
                        .foregroundStyle(.white.opacity(0.9))
                        .shadow(radius: 12)
                        .allowsHitTesting(false)
                }
            }

            VStack {
                header
                Spacer()
                footer
            }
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
        .task(id: index) {
            music.pause()
            await playback.load(track)
        }
        .onAppear { playback.onEnd = { advance(1) } }
        .onDisappear { playback.stop() }
        // Un clip se regarde en grand : l'iPhone peut se coucher.
        .onAppear { OrientationLock.allowLandscape(true) }
        .onDisappear { OrientationLock.allowLandscape(false) }
    }

    private var header: some View {
        HStack(alignment: .top) {
            VStack(alignment: .leading, spacing: 2) {
                Text(track.title).font(Typo.headline).lineLimit(1)
                Text(track.artist).font(Typo.rowSubtitle).foregroundStyle(.white.opacity(0.75)).lineLimit(1)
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
        VStack(spacing: 14) {
            if tracks.count > 1 {
                HStack(spacing: 34) {
                    Button { advance(-1) } label: { Image(systemName: "backward.fill") }
                        .disabled(index <= 0)
                    Button { playback.togglePause() } label: {
                        Image(systemName: playback.isPaused ? "play.fill" : "pause.fill").font(.system(size: 26))
                    }
                    Button { advance(1) } label: { Image(systemName: "forward.fill") }
                        .disabled(index >= tracks.count - 1)
                }
                .font(.system(size: 22))
                .foregroundStyle(.white)
            }
            GeometryReader { proxy in
                ZStack(alignment: .leading) {
                    Capsule().fill(.white.opacity(0.25))
                    Capsule().fill(.white).frame(width: proxy.size.width * playback.progress)
                }
            }
            .frame(height: 3)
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
