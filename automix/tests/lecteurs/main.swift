import AVFoundation

// Le vrai moteur de l'app iPhone (`MixEngine`), avec de vrais lecteurs d'Apple, sur un Mac : `banc DOSSIER A B [C…] [--avant s] [--attente] [--album] [--tard]`.
// Joue les titres à la suite comme le ferait l'app et garde tout ce qui sort ; `mesure.py` cherche ensuite les blancs.

@MainActor
final class Bench {
    let files: [URL], out: URL, before: Double, waits: Bool, album: Bool, late: Bool
    var index = 0
    var player: AVPlayer!
    var observer: Any?
    var end: NSObjectProtocol?
    let decks = NSMapTable<AVPlayerItem, CoreDeck>.weakToStrongObjects()
    var recorders: [Recorder] = []
    var kept: [AVPlayerItem] = []
    var events: [String] = []
    var stopAt = Double.infinity
    let engine = MixEngine.shared

    init(_ files: [URL], out: URL, before: Double, waits: Bool, album: Bool, late: Bool) {
        self.files = files
        self.out = out
        self.before = before
        self.waits = waits
        self.album = album
        self.late = late
    }

    func note(_ text: String) { events.append("\(Recorder.now) \(text)"); print(text) }
    func side(_ i: Int) -> MixEngine.Side { .init(track: Track(title: files[i].deletingPathExtension().lastPathComponent), key: files[i].lastPathComponent, file: files[i]) }

    func attach(_ item: AVPlayerItem, _ deck: CoreDeck, _ name: String) async -> Bool {
        let recorder = Recorder(name, deck: deck, item: item)
        guard let mix = await audioMix(for: item, recorder: recorder) else { return false }
        item.audioMix = mix
        decks.setObject(deck, forKey: item)
        kept.append(item)
        recorders.append(recorder)
        return true
    }

    func start() async {
        engine.host = .init(
            prepare: { [unowned self] item, deck in await attach(item, deck, "\(recorders.count)-\(files[min(index + 1, files.count - 1)].deletingPathExtension().lastPathComponent)") },
            gain: { _, measured in min(0, -14 - measured) },
            take: { [unowned self] next, track, _, _ in
                note("relais : \(track.title)")
                if waits { next.automaticallyWaitsToMinimizeStalling = true }
                unobserve()
                index += 1
                player = next
                observe()
                if index == files.count - 1 { stopAt = Recorder.now + 25 }
            },
            mixing: { [unowned self] in note("mix audible : \($0)") }
        )
        // Le temps de l'analyse ne compte pas ici.
        if !late { for i in files.indices { _ = await MixStudio.shared.study(side(i).track, key: side(i).key, file: files[i]) } }
        note("analyses prêtes")
        await play(0)
    }

    func play(_ i: Int) async {
        index = i
        let item = AVPlayerItem(asset: AVURLAsset(url: files[i])), deck = CoreDeck()
        guard await attach(item, deck, "\(recorders.count)-\(files[i].deletingPathExtension().lastPathComponent)") else { return note("pas de traitement audio") }
        player = AVPlayer(playerItem: item)
        while item.status == .unknown { try? await Task.sleep(for: .milliseconds(30)) }
        if i == 0 { _ = await player.seek(to: CMTime(seconds: max(0, item.duration.seconds - before), preferredTimescale: 48_000), toleranceBefore: .zero, toleranceAfter: .zero) }
        observe()
        player.play()
        note("lecture : \(files[i].lastPathComponent)")
        if i == files.count - 1 { stopAt = Recorder.now + 10 }
    }

    func observe() {
        let mine = player!
        observer = mine.addPeriodicTimeObserver(forInterval: CMTime(seconds: 0.5, preferredTimescale: 600), queue: .main) { [weak self] time in
            Task { @MainActor in
                guard let self, self.player === mine else { return }
                var scene: MixEngine.Scene?
                if self.index + 1 < self.files.count, let item = mine.currentItem, let deck = self.decks.object(forKey: item) {
                    scene = .init(a: self.side(self.index), b: self.side(self.index + 1), player: mine, deck: deck, gainA: 0, sameAlbum: self.album)
                }
                self.engine.tick(scene, position: time.seconds)
            }
        }
        end = NotificationCenter.default.addObserver(forName: .AVPlayerItemDidPlayToEndTime, object: mine.currentItem, queue: .main) { [weak self] _ in
            Task { @MainActor in
                guard let self, self.player === mine else { return }
                self.note("fin du fichier")
                if self.engine.trackEnded() { return }
                self.unobserve()
                if self.index + 1 < self.files.count { self.note("sans mix"); await self.play(self.index + 1) } else { self.stopAt = 0 }
            }
        }
    }

    func unobserve() {
        if let observer { player.removeTimeObserver(observer) }
        if let end { NotificationCenter.default.removeObserver(end) }
        observer = nil
        end = nil
    }

    func finish() throws {
        for recorder in recorders { try recorder.save(to: out) }
        try (events + MixJournal.shared.lines.map { "0 journal : \($0)" }).joined(separator: "\n").write(to: out.appendingPathComponent("evenements.txt"), atomically: true, encoding: .utf8)
        MixJournal.shared.lines.forEach { print($0) }
    }
}

var words = Array(CommandLine.arguments.dropFirst()), before = 60.0
let waits = words.contains("--attente"), album = words.contains("--album"), late = words.contains("--tard")
words.removeAll { ["--attente", "--album", "--tard"].contains($0) }
if let i = words.firstIndex(of: "--avant") { before = Double(words[i + 1])!; words.removeSubrange(i...i + 1) }
let out = URL(fileURLWithPath: words.removeFirst(), isDirectory: true)
try FileManager.default.createDirectory(at: out, withIntermediateDirectories: true)
let files = words.map { URL(fileURLWithPath: $0) }, lead = before
let bench = MainActor.assumeIsolated { Bench(files, out: out, before: lead, waits: waits, album: album, late: late) }, limit = Recorder.now + 200
Task { @MainActor in
    await bench.start()
    while Recorder.now < min(bench.stopAt, limit) {
        bench.recorders.forEach { $0.look() }
        try? await Task.sleep(for: .milliseconds(8))
    }
    try bench.finish()
    exit(0)
}
RunLoop.main.run()
