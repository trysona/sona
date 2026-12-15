import AVFoundation
import SwiftUI

/// Paroles ou clip du titre qui joue sur un autre appareil, calés sur sa position :
/// la télécommande les montre comme si la musique jouait ici.
struct RemoteFollowSheet: View {
    let device: ConnectDevice
    @ObservedObject private var connect = ConnectManager.shared
    @Environment(\.dismiss) private var dismiss
    @AppStorage("encre.remoteFollowClip") private var showsClip = false
    @State private var lyrics: Lyrics?
    @State private var lyricsFailed = false
    @StateObject private var clip = RemoteClipFollower()

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                Picker("Affichage", selection: $showsClip) {
                    Text("Paroles").tag(false)
                    Text("Clip").tag(true)
                }
                .pickerStyle(.segmented)
                .padding(.horizontal, 20).padding(.bottom, 10)

                TimelineView(.periodic(from: .now, by: 0.25)) { _ in
                    let now = connect.now(on: device)
                    if now.track == nil {
                        message("Rien en lecture sur \(device.name).")
                    } else if showsClip {
                        clipView(position: now.position, paused: now.paused)
                    } else {
                        lyricsView(position: now.position)
                    }
                }
            }
            .navigationTitle(connect.now(on: device).track?.title ?? device.name)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("OK") { dismiss() } } }
            .task(id: connect.now(on: device).track?.id) { await loadLyrics() }
            .task(id: showsClip ? connect.now(on: device).track?.id : nil) {
                if showsClip, let track = connect.now(on: device).track { await clip.load(for: track) } else { clip.stop() }
            }
            .onDisappear { clip.stop() }
        }
    }

    private func loadLyrics() async {
        lyrics = nil
        lyricsFailed = false
        guard let track = connect.now(on: device).track else { return }
        do {
            let found = try await APIClient.shared.lyrics(for: track)
            guard connect.now(on: device).track?.id == track.id else { return }
            lyrics = found
            lyricsFailed = found == nil
        } catch {
            lyricsFailed = true
        }
    }

    private func message(_ text: String) -> some View {
        Text(text).font(Typo.rowSubtitle).foregroundStyle(Tone.secondary)
            .multilineTextAlignment(.center).padding(30).frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    // MARK: Paroles

    @ViewBuilder
    private func lyricsView(position: Double) -> some View {
        if let lyrics, !lyrics.lines.isEmpty {
            let active = lyrics.synced ? Self.activeIndex(lyrics, at: position + 0.25 + LyricsTiming.latency) : -1
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(spacing: 16) {
                        ForEach(Array(lyrics.lines.enumerated()), id: \.offset) { index, line in
                            Text(line.text.isEmpty ? "♪" : line.text)
                                .font(.system(size: 24, weight: .bold))
                                .multilineTextAlignment(.center)
                                .foregroundStyle(!lyrics.synced || index == active ? Tone.primary : Tone.tertiary)
                                .scaleEffect(!lyrics.synced || index == active ? 1 : 0.95)
                                .animation(Motion.smooth, value: active)
                                .id(index)
                        }
                    }
                    .padding(.horizontal, 24).padding(.vertical, 30)
                }
                .onChange(of: active) { _, new in
                    guard new >= 0 else { return }
                    withAnimation(Motion.smooth) { proxy.scrollTo(new, anchor: .center) }
                }
            }
        } else if lyrics?.instrumental == true {
            message("Instrumental")
        } else if lyricsFailed {
            message("Pas de paroles pour ce titre.")
        } else {
            ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    /// La dernière ligne dont l'heure est passée (les lignes sont dans l'ordre).
    private static func activeIndex(_ lyrics: Lyrics, at time: Double) -> Int {
        var result = -1
        for (index, line) in lyrics.lines.enumerated() {
            guard let start = line.time else { continue }
            if start <= time { result = index } else { break }
        }
        return result
    }

    // MARK: Clip

    @ViewBuilder
    private func clipView(position: Double, paused: Bool) -> some View {
        ZStack {
            Color.black
            ClipVideoSurface(player: clip.player)
            if !clip.note.isEmpty {
                Text(clip.note).font(Typo.rowSubtitle).foregroundStyle(Tone.secondary)
            }
        }
        .aspectRatio(16 / 9, contentMode: .fit)
        .clipShape(RoundedRectangle(cornerRadius: 14))
        .padding(.horizontal, 16)
        .frame(maxHeight: .infinity, alignment: .top)
        .onChange(of: Int(position * 4)) { _, _ in clip.follow(position: position, paused: paused) }
        .onChange(of: paused) { _, _ in clip.follow(position: position, paused: paused) }
        .onChange(of: clip.player) { _, _ in clip.follow(position: position, paused: paused) }
    }
}

/// Image du clip de l'appareil piloté : muette (le son vient de lui), calée sur sa position.
@MainActor
final class RemoteClipFollower: ObservableObject {
    @Published var player: AVPlayer?
    @Published var note = "Recherche du clip…"
    private var loadedFor: String?

    func load(for track: Track) async {
        guard loadedFor != track.id else { return }
        stop()
        loadedFor = track.id
        do {
            let info = try await APIClient.shared.clipInfo(source: track.source, id: track.sourceId)
            guard loadedFor == track.id else { return }
            guard info.available, let path = info.videoPath else { note = "Pas de clip pour ce titre"; return }
            let video = try APIClient.shared.clipAsset(path: path)
            let asset = AVURLAsset(url: video.url, options: ["AVURLAssetHTTPHeaderFieldsKey": video.headers])
            let next = AVPlayer(playerItem: AVPlayerItem(asset: asset))
            next.isMuted = true
            player = next
            note = ""
        } catch {
            if loadedFor == track.id { note = "Clip indisponible" }
        }
    }

    func follow(position: Double, paused: Bool) {
        guard let player else { return }
        let want = max(0, position)
        let current = player.currentTime().seconds
        if !current.isFinite || abs(current - want) > 0.6 || (paused && abs(current - want) > 0.2) {
            player.seek(to: CMTime(seconds: want, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: .zero)
        }
        if paused { player.pause() } else if player.timeControlStatus == .paused { player.play() }
    }

    func stop() {
        player?.pause()
        player = nil
        loadedFor = nil
        note = "Recherche du clip…"
    }
}
