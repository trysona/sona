import AVFoundation
import SwiftUI
import UIKit

/// L'app reste en portrait ; le lecteur plein écran seul accepte le paysage (et la rotation revient à
/// l'écran quand on le ferme).
enum OrientationLock {
    static var mask: UIInterfaceOrientationMask = .portrait
    /// Écrans qui acceptent le paysage en ce moment (le lecteur, puis un clip ouvert par-dessus).
    private static var holders = 0

    @MainActor
    static func allowLandscape(_ on: Bool) {
        holders = max(0, holders + (on ? 1 : -1))
        let on = holders > 0
        mask = on ? .allButUpsideDown : .portrait
        guard let scene = UIApplication.shared.connectedScenes.compactMap({ $0 as? UIWindowScene }).first else { return }
        scene.keyWindow?.rootViewController?.setNeedsUpdateOfSupportedInterfaceOrientations()
        if !on { scene.requestGeometryUpdate(.iOS(interfaceOrientations: .portrait)) { _ in } }
    }
}

final class AppDelegate: NSObject, UIApplicationDelegate {
    func application(_ application: UIApplication, supportedInterfaceOrientationsFor window: UIWindow?) -> UIInterfaceOrientationMask {
        OrientationLock.mask
    }
}

/// Ce que le lecteur horizontal affiche et commande, que la musique joue ici ou sur un autre appareil.
struct LandscapeSource {
    var track: Track
    var paused: Bool
    var buffering = false
    /// Position et durée dans le temps affiché (celui du clip quand il joue sur l'appareil).
    var position: () -> Double
    var duration: () -> Double
    var toggle: () -> Void
    var next: () -> Void
    var previous: () -> Void
    var seek: (Double) -> Void
    var liked: Bool?
    var like: (() -> Void)?
    var close: () -> Void
    /// « Connecté à … » quand l'appareil est piloté.
    var badge: String?
}

/// Le clip qui joue : l'image (muette quand le son vient d'un autre appareil) et ce qu'on dit tant qu'elle manque.
struct LandscapeClip {
    var player: AVPlayer?
    var note: String
}

/// Lecteur en paysage : la pochette à gauche, paroles et commandes à droite. Quand un clip joue, mode cinéma :
/// l'image prend tout l'écran, les paroles s'allument mot par mot en sous-titres et les commandes se retirent
/// seules (un toucher les ramène).
struct LandscapePlayerView<LyricsContent: View, SubtitleContent: View>: View {
    let source: LandscapeSource
    let palette: [Color]
    var clip: LandscapeClip?
    /// Un clip existe pour ce titre : bouton pour le lancer (ou le quitter quand il joue).
    var clipAction: (() -> Void)?
    @ViewBuilder var lyrics: () -> LyricsContent
    @ViewBuilder var subtitle: () -> SubtitleContent

    @State private var controlsShown = true
    @State private var touches = 0

    var body: some View {
        ZStack {
            if let clip {
                cinema(clip)
                    .transition(.opacity)
            } else {
                regular
                    .transition(.opacity)
            }
        }
        .animation(Motion.smooth, value: clip != nil)
        .statusBarHidden(clip != nil)
    }

    // MARK: Pochette et paroles

    private var regular: some View {
        GeometryReader { geo in
            let side = min(geo.size.height - 24, geo.size.width * 0.42)
            ZStack {
                LivingBackground(colors: palette, animated: !source.paused)
                    .id(palette)
                    .ignoresSafeArea()
                HStack(spacing: 28) {
                    cover(side: side)
                    VStack(spacing: 8) {
                        header
                        lyrics()
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                            .clipped()
                        controls
                    }
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
            }
        }
    }

    private func cover(side: CGFloat) -> some View {
        Artwork(url: source.track.coverURL, cornerRadius: 14)
            .frame(width: max(side, 80), height: max(side, 80))
            .scaleEffect(source.paused ? 0.86 : 1)
            .shadow(color: .black.opacity(source.paused ? 0.25 : 0.45), radius: source.paused ? 14 : 30, y: source.paused ? 8 : 18)
            .animation(Motion.bouncy, value: source.paused)
            .frame(width: max(side, 80))
            .id(source.track.id)
    }

    private var header: some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text(source.track.shownTitle).font(.system(size: 19, weight: .bold)).lineLimit(1)
                Text(TrackArtistsCache.shared.line(for: source.track)).font(.system(size: 15)).foregroundStyle(Tone.secondary).lineLimit(1)
            }
            .foregroundStyle(Tone.primary)
            .frame(maxWidth: .infinity, alignment: .leading)
            if let badge = source.badge { badgeView(badge) }
            if let liked = source.liked, let like = source.like {
                iconButton(liked ? "heart.fill" : "heart", liked ? "Retirer des titres likés" : "Liker", action: like)
            }
            if let clipAction { iconButton("play.rectangle", "Clip", action: clipAction) }
            iconButton("chevron.down", "Fermer", action: source.close)
        }
    }

    private var controls: some View {
        VStack(spacing: 2) {
            scrubber
            transport
        }
    }

    private var scrubber: some View {
        TimelineView(.periodic(from: .now, by: 0.5)) { _ in
            let duration = source.duration()
            let position = min(source.position(), duration > 0 ? duration : .infinity)
            PlayerScrubber(progress: duration > 0 ? position / duration : 0, duration: duration) { fraction in
                source.seek(fraction * duration)
            }
        }
    }

    private var transport: some View {
        HStack(spacing: 44) {
            transportButton("backward.fill", "Précédent", 24, source.previous)
            Button(action: source.toggle) {
                Group {
                    if source.buffering {
                        ProgressView().tint(.white)
                    } else {
                        Image(systemName: source.paused ? "play.fill" : "pause.fill")
                            .font(.system(size: 34))
                            .contentTransition(.symbolEffect(.replace.downUp))
                    }
                }
                .frame(width: 60, height: 52)
            }
            .buttonStyle(.pressable(scale: 0.82))
            .accessibilityLabel(source.paused ? "Lecture" : "Pause")
            .sensoryFeedback(.impact(weight: .medium), trigger: source.paused)
            transportButton("forward.fill", "Suivant", 24, source.next)
        }
        .foregroundStyle(Tone.primary)
    }

    // MARK: Cinéma

    private func cinema(_ clip: LandscapeClip) -> some View {
        ZStack {
            Color.black.ignoresSafeArea()
            ClipVideoSurface(player: clip.player)
                .ignoresSafeArea()
            if clip.player == nil {
                VStack(spacing: 8) {
                    if clip.note == "Recherche du clip…" { ProgressView().tint(.white) }
                    Text(clip.note).font(Typo.rowSubtitle).foregroundStyle(Tone.secondary)
                }
            }

            // Sous-titres : la ligne chantée, mot par mot, sur un dégradé qui ne cache pas l'image.
            VStack(spacing: 0) {
                Spacer()
                subtitle()
                    .frame(maxWidth: 620)
                    .padding(.horizontal, 24)
                    .padding(.bottom, controlsShown ? 110 : 26)
                    .animation(Motion.smooth, value: controlsShown)
            }
            .background(alignment: .bottom) {
                LinearGradient(colors: [.clear, .black.opacity(0.55)], startPoint: .top, endPoint: .bottom)
                    .frame(height: 170)
                    .ignoresSafeArea()
                    .allowsHitTesting(false)
            }
            .allowsHitTesting(false)

            if controlsShown {
                VStack {
                    HStack(spacing: 12) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(source.track.shownTitle).font(.system(size: 17, weight: .bold)).lineLimit(1)
                            Text(TrackArtistsCache.shared.line(for: source.track)).font(.system(size: 14)).foregroundStyle(.white.opacity(0.75)).lineLimit(1)
                        }
                        .shadow(radius: 8)
                        Spacer()
                        if let badge = source.badge { badgeView(badge) }
                        if let clipAction { iconButton("play.rectangle.fill", "Clip", action: clipAction) }
                        iconButton("chevron.down", "Fermer", action: source.close)
                    }
                    Spacer()
                    VStack(spacing: 4) {
                        scrubber
                        transport
                    }
                }
                .foregroundStyle(.white)
                .padding(.horizontal, 24)
                .padding(.vertical, 10)
                .transition(.opacity)
            }
        }
        .contentShape(Rectangle())
        .onTapGesture {
            withAnimation(.easeInOut(duration: 0.25)) { controlsShown.toggle() }
            touches += 1
        }
        // Les commandes se retirent seules ; toucher l'image les ramène (et relance le décompte).
        .task(id: touches) {
            guard controlsShown else { return }
            try? await Task.sleep(for: .seconds(4))
            if !Task.isCancelled { withAnimation(.easeInOut(duration: 0.35)) { controlsShown = false } }
        }
    }

    // MARK: Éléments

    private func badgeView(_ text: String) -> some View {
        Text(text)
            .font(Typo.caption)
            .lineLimit(1)
            .foregroundStyle(Tone.primary)
            .padding(.horizontal, 10).padding(.vertical, 4)
            .background(Capsule().fill(Color.white.opacity(0.15)))
    }

    private func iconButton(_ name: String, _ label: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: name)
                .font(.system(size: 18, weight: .semibold))
                .frame(width: 40, height: 40)
                .contentTransition(.symbolEffect(.replace))
        }
        .buttonStyle(.pressable(scale: 0.85))
        .accessibilityLabel(label)
        .foregroundStyle(Tone.primary)
    }

    private func transportButton(_ icon: String, _ label: String, _ size: CGFloat, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon)
                .font(.system(size: size))
                .frame(width: 54, height: 48)
        }
        .buttonStyle(.pressable(scale: 0.8))
        .accessibilityLabel(label)
        .sensoryFeedback(.impact(weight: .light), trigger: icon)
    }
}

/// Dans le mode cinéma de la télécommande : la ligne chantée sur l'appareil, mot par mot.
struct RemoteSubtitle: View {
    @ObservedObject var follower: RemoteFollower
    var playing: Bool

    var body: some View {
        if let lyrics = follower.lyrics, lyrics.synced, lyrics.lines.indices.contains(follower.active),
           !lyrics.lines[follower.active].text.isEmpty {
            let line = lyrics.lines[follower.active]
            let next = lyrics.lines[(follower.active + 1)...].lazy.compactMap(\.time).first
            KaraokeLine(
                words: KaraokeLine.timedWords(line, next: next),
                clock: { follower.lyricsPosition() }, offset: follower.lyricsOffset,
                active: true, isPlaying: playing
            )
            .font(.system(size: 26, weight: .bold))
            .foregroundStyle(.white)
            .shadow(color: .black.opacity(0.7), radius: 8)
            .id(follower.active)
            .transition(.opacity)
        }
    }
}
