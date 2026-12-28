import AVFoundation
import MediaToolbox

// Ce que l'app donne d'habitude au moteur AutoMix, réduit au nécessaire pour le faire tourner seul sur un Mac.

struct Track: Codable, Identifiable, Hashable {
    var title: String
    var artist = "Banc"
    var id: String { title }
}

struct Lyrics {
    struct Line { var time: Double?; var text: String; var end: Double? }
    var synced: Bool
    var instrumental: Bool
    var lines: [Line]
    var approximate: Bool?
}

@MainActor
final class APIClient {
    static let shared = APIClient()
    func lyrics(for track: Track) async throws -> Lyrics? { nil }
}

@MainActor
final class MixJournal {
    static let shared = MixJournal()
    private(set) var lines: [String] = []
    func add(from: Track, to: Track, plan: MixPlanInfo?, outcome: String) {
        lines.append("\(from.title) → \(to.title) : \(outcome) · \(plan?.style ?? "?") · \(plan?.label ?? "?")")
    }
}

/// Tout ce qui sort du traitement audio d'un lecteur, et où en est ce lecteur à chaque instant.
final class Recorder: @unchecked Sendable {
    struct Block { var at: Double; var start: Int; var frames: Int; var host: Double }
    let name: String
    let deck: CoreDeck
    weak var item: AVPlayerItem?
    private static let room = 48_000 * 420
    let samples = UnsafeMutablePointer<Float>.allocate(capacity: room * 2)
    let blocks = UnsafeMutablePointer<Block>.allocate(capacity: 400_000)
    var used = 0, count = 0
    var rate = 0.0
    var usable = false
    /// Heure, position, vitesse.
    var timeline: [(Double, Double, Double)] = []

    init(_ name: String, deck: CoreDeck, item: AVPlayerItem) {
        self.name = name
        self.deck = deck
        self.item = item
    }

    static var now: Double { CMTimeGetSeconds(CMClockGetTime(CMClockGetHostTimeClock())) }

    func write(_ left: UnsafePointer<Float>, _ right: UnsafePointer<Float>, _ frames: Int, at: Double) {
        guard used + frames <= Self.room, count < 400_000 else { return }
        for i in 0..<frames { samples[(used + i) * 2] = left[i]; samples[(used + i) * 2 + 1] = right[i] }
        blocks[count] = Block(at: at, start: used, frames: frames, host: Self.now)
        used += frames
        count += 1
    }

    func look() {
        guard let base = item?.timebase else { return }
        let host = Self.now, at = CMTimeGetSeconds(CMTimebaseGetTime(base))
        timeline.append((host, at, CMTimebaseGetRate(base)))
    }

    func save(to folder: URL) throws {
        let data = Data(bytes: samples, count: used * 2 * MemoryLayout<Float>.size)
        try data.write(to: folder.appendingPathComponent("\(name).f32"))
        let list = (0..<count).map { "\(blocks[$0].at) \(blocks[$0].start) \(blocks[$0].frames) \(blocks[$0].host)" }.joined(separator: "\n")
        try "\(rate)\n\(list)".write(to: folder.appendingPathComponent("\(name).blocs"), atomically: true, encoding: .utf8)
        try timeline.map { "\($0.0) \($0.1) \($0.2)" }.joined(separator: "\n").write(to: folder.appendingPathComponent("\(name).temps"), atomically: true, encoding: .utf8)
    }
}

/// Le même branchement que l'app (`AudioEffects.audioMix`), avec l'enregistrement en plus.
func audioMix(for item: AVPlayerItem, recorder: Recorder) async -> AVAudioMix? {
    guard let track = try? await item.asset.loadTracks(withMediaType: .audio).first else { return nil }
    var callbacks = MTAudioProcessingTapCallbacks(
        version: kMTAudioProcessingTapCallbacksVersion_0, clientInfo: Unmanaged.passRetained(recorder).toOpaque(),
        init: { _, info, storage in storage.pointee = info },
        finalize: { tap in Unmanaged<Recorder>.fromOpaque(MTAudioProcessingTapGetStorage(tap)).release() },
        prepare: { tap, _, format in
            let state = Unmanaged<Recorder>.fromOpaque(MTAudioProcessingTapGetStorage(tap)).takeUnretainedValue(), asbd = format.pointee
            state.usable = asbd.mFormatFlags & kAudioFormatFlagIsFloat != 0 && asbd.mFormatFlags & kAudioFormatFlagIsNonInterleaved != 0 && asbd.mBitsPerChannel == 32 && asbd.mChannelsPerFrame == 2
            state.rate = asbd.mSampleRate
            if state.usable { state.deck.prepare(rate: asbd.mSampleRate) }
        },
        unprepare: nil,
        process: { tap, frames, _, buffers, framesOut, flagsOut in
            var range = CMTimeRange.invalid
            guard MTAudioProcessingTapGetSourceAudio(tap, frames, buffers, flagsOut, &range, framesOut) == noErr else { return }
            let state = Unmanaged<Recorder>.fromOpaque(MTAudioProcessingTapGetStorage(tap)).takeUnretainedValue(), list = UnsafeMutableAudioBufferListPointer(buffers)
            guard state.usable, list.count >= 2, let left = list[0].mData?.assumingMemoryBound(to: Float.self), let right = list[1].mData?.assumingMemoryBound(to: Float.self) else { return }
            let count = Int(framesOut.pointee), at = range.start.isNumeric ? CMTimeGetSeconds(range.start) : .nan
            state.deck.process(at: at, left: left, right: right, frames: count, rate: state.rate)
            state.write(left, right, count, at: at)
        }
    )
    var tap: MTAudioProcessingTap?
    guard MTAudioProcessingTapCreate(kCFAllocatorDefault, &callbacks, kMTAudioProcessingTapCreationFlag_PostEffects, &tap) == noErr, let tap else { return nil }
    let parameters = AVMutableAudioMixInputParameters(track: track)
    parameters.audioTapProcessor = tap
    let mix = AVMutableAudioMix()
    mix.inputParameters = [parameters]
    return mix
}
