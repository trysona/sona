import AVFoundation

/// L'atelier : décode les fichiers, analyse les titres (une seule fois, gardé sur l'iPhone) et rend la fin des morceaux.
/// Tout se passe sur une file de travail, jamais sur le fil de l'app ni sur celui du son.
actor MixStudio {
    static let shared = MixStudio()

    /// Une analyse, et les paroles synchronisées qui disent où l'on chante.
    struct Study: Sendable {
        var json: String
        var loudness: Double
        var duration: Double
        var lyrics: [MixRequest.Line]
        var instrumental: Bool
        /// Les paroles ont été cherchées pour de bon (sinon on réessaiera).
        var complete = true
    }
    private struct Words: Codable { var lines: [MixRequest.Line]; var instrumental: Bool }
    private struct Summary: Decodable { var loudness: Double; var duration: Double }

    private var studies: [String: Study] = [:]
    private var running: [String: Task<Study?, Never>] = [:]
    /// L'analyse d'un titre dure plusieurs secondes : à part, pour ne jamais faire attendre un mix qui se prépare.
    private let slow = DispatchQueue(label: "sona.automix.analyse", qos: .utility)
    private let queue = DispatchQueue(label: "sona.automix", qos: .userInitiated)
    private let directory: URL = {
        var url = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("AutoMix", isDirectory: true)
        try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? url.setResourceValues(values)
        return url
    }()
    private static let maxFiles = 4000

    /// Pourquoi un fichier n'a pas pu être lu, pour le journal.
    private var trouble: [URL: String] = [:]
    func why(_ file: URL) -> String { trouble[file].map { " (\($0))" } ?? "" }

    /// Lectures ratées par fichier. Deux suffisent : sinon on relirait tout le titre en boucle, pour rien.
    private var spoiled: [URL: Int] = [:]
    func isSpoiled(_ file: URL) -> Bool { spoiled[file, default: 0] > 1 }

    /// Analyse déjà faite, sinon la fait. Deux demandes pour le même titre n'en font qu'une.
    func study(_ track: Track, key: String, file: URL) async -> Study? {
        if let known = studies[key] { return known }
        if let task = running[key] { return await task.value }
        let task = Task { await self.make(track, key: key, file: file) }
        running[key] = task
        let study = await task.value
        running[key] = nil
        if let study, study.complete {
            if studies.count > 60 { studies.removeAll() }
            studies[key] = study
        }
        return study
    }

    private func make(_ track: Track, key: String, file: URL) async -> Study? {
        let name = key.addingPercentEncoding(withAllowedCharacters: .alphanumerics)?.suffix(180) ?? "titre"
        let analysisFile = directory.appendingPathComponent("\(name).v\(am_analysis_version()).json")
        let wordsFile = directory.appendingPathComponent("\(name).paroles.json")
        var json = try? String(contentsOf: analysisFile, encoding: .utf8)
        if json == nil {
            guard !isSpoiled(file) else { return nil }
            json = await analyze(file)
            guard let json else {
                // iOS coupe parfois la lecture quand l'app quitte l'écran : le fichier n'y est pour rien.
                if !interrupted.contains(file) { spoiled[file, default: 0] += 1 }
                return nil
            }
            spoiled[file] = nil
            try? json.write(to: analysisFile, atomically: true, encoding: .utf8)
            prune()
        }
        guard let json, let summary = try? JSONDecoder().decode(Summary.self, from: Data(json.utf8)) else {
            // Fichier abîmé : on repartira de zéro la prochaine fois.
            try? FileManager.default.removeItem(at: analysisFile)
            return nil
        }
        let words = await words(for: track, file: wordsFile)
        return Study(json: json, loudness: summary.loudness, duration: summary.duration, lyrics: words?.lines ?? [], instrumental: words?.instrumental ?? false, complete: words != nil)
    }

    private func words(for track: Track, file: URL) async -> Words? {
        if let data = try? Data(contentsOf: file), let known = try? JSONDecoder().decode(Words.self, from: data) { return known }
        var words = Words(lines: [], instrumental: false)
        do {
            if let found = try await Self.lyrics(track, within: 6) {
                words.instrumental = found.instrumental
                // Synchro devinée : trop imprécise pour décider où couper.
                if found.synced, found.approximate != true { words.lines = Self.lines(found) }
            }
            // Gardé même vide : inutile de redemander à chaque écoute. Un échec réseau, lui, n'est pas gardé.
            if let data = try? JSONEncoder().encode(words) { try? data.write(to: file, options: .atomic) }
            return words
        } catch { return nil }
    }

    /// Un serveur lent ne doit pas faire rater le mix : au bout de `seconds`, on s'en passe.
    private static func lyrics(_ track: Track, within seconds: Double) async throws -> Lyrics? {
        try await withThrowingTaskGroup(of: Lyrics?.self) { group in
            group.addTask { try await APIClient.shared.lyrics(for: track) }
            group.addTask {
                try await Task.sleep(for: .seconds(seconds))
                throw CancellationError()
            }
            defer { group.cancelAll() }
            return try await group.next() ?? nil
        }
    }

    static func lines(_ lyrics: Lyrics) -> [MixRequest.Line] {
        var out: [MixRequest.Line] = []
        for (index, line) in lyrics.lines.enumerated() {
            guard let time = line.time else { continue }
            let text = line.text.trimmingCharacters(in: .whitespacesAndNewlines)
            out.append(.init(time: time, length: text.contains(where: \.isLetter) ? text.count : 0))
            let next = index + 1 < lyrics.lines.count ? lyrics.lines[index + 1].time : nil
            if let end = line.end, end > time, (next ?? .infinity) - end > 1 { out.append(.init(time: end, length: 0)) }
        }
        return out
    }

    /// Les plus anciens fichiers partent : quelques dizaines de Mo au plus.
    private func prune() {
        let keys: [URLResourceKey] = [.contentModificationDateKey]
        guard let files = try? FileManager.default.contentsOfDirectory(at: directory, includingPropertiesForKeys: keys), files.count > Self.maxFiles else { return }
        let dated = files.map { ($0, (try? $0.resourceValues(forKeys: Set(keys)).contentModificationDate) ?? .distantPast) }.sorted { $0.1 < $1.1 }
        for (file, _) in dated.prefix(files.count - Self.maxFiles * 3 / 4) { try? FileManager.default.removeItem(at: file) }
    }

    private func analyze(_ file: URL) async -> String? {
        let length = await length(file) ?? .infinity
        return await decode(file, rate: 44_100, from: 0, to: nil, on: slow) { reader in
            let pace = Pace()
            guard let analyzer = CoreAnalyzer(rate: 44_100, channels: 2, voice: CoreVoice.shared) else { return nil }
            var at = 0.0
            let complete = reader { samples, frames, time in
                // Un trou en tête de fichier garde les positions justes.
                if at == 0, time > 0.002 {
                    let missing = [Float](repeating: 0, count: Int(min(time, 5) * 44_100) * 2)
                    analyzer.push(missing, frames: missing.count / 2)
                }
                at = time + Double(frames) / 44_100
                analyzer.push(samples, frames: frames)
                pace.rest()
            }
            // Un défaut dans les toutes dernières secondes ne prive pas le titre de son mix.
            return complete || (at > 30 && at > length - 5) ? analyzer.finish(pace) : nil
        }
    }

    /// Durée exacte du son d'un fichier.
    func length(_ file: URL) async -> Double? {
        let asset = AVURLAsset(url: file, options: [AVURLAssetPreferPreciseDurationAndTimingKey: true])
        guard let time = try? await asset.load(.duration), time.isNumeric, time.seconds > 1 else { return nil }
        return time.seconds
    }

    /// Un passage du fichier, en mémoire.
    func pcm(_ file: URL, rate: Double, from: Double, to: Double) async -> PCM? {
        let from = max(0, from)
        guard to > from, to - from < 180 else { return nil }
        return await decode(file, rate: rate, from: from, to: to) { reader in
            var samples: [Float] = []
            samples.reserveCapacity(Int((to - from + 0.2) * rate) * 2)
            var origin: Double?
            _ = reader { block, frames, time in
                if origin == nil { origin = time }
                samples.append(contentsOf: UnsafeBufferPointer(start: block, count: frames * 2))
            }
            guard let origin, !samples.isEmpty else { return nil }
            return PCM(samples: samples, origin: origin, rate: rate)
        }
    }

    /// Les deux rendus de la fin du premier titre (un par cadence de lecteur), le début du second, et la protection du volume.
    func session(plan: CorePlan, pcm: PCM, pcmB: PCM, farB: PCM?, rateA: Double, rateB: Double, gainA: Double, gainB: Double) async -> CoreSession? {
        await onQueue {
            guard let out = CoreStem(plan: plan, pcm: pcm, rate: rateA),
                  let into = abs(rateA - rateB) < 1 ? out : CoreStem(plan: plan, pcm: pcm, rate: rateB) else { return nil }
            if plan.info.headed, !out.addHead(plan: plan, pcm: pcmB, far: farB, rate: rateA) { return nil }
            guard let session = CoreSession(plan: plan, out: out, into: into, rate: rateB, gainA: gainA, gainB: gainB), session.protect(plan: plan, pcm: pcmB) else { return nil }
            return session
        }
    }

    func plan(_ a: Study, _ b: Study, _ request: MixRequest) async -> CorePlan? { await onQueue { CorePlan(a.json, b.json, request) } }

    private func onQueue<T: Sendable>(_ other: DispatchQueue? = nil, _ work: @escaping @Sendable () -> T) async -> T {
        await withCheckedContinuation { done in (other ?? queue).async { done.resume(returning: work()) } }
    }

    private typealias Sink = (UnsafePointer<Float>, Int, Double) -> Void

    /// Ouvre le fichier et donne à `body` de quoi le lire du début à la fin ; la lecture renvoie faux si elle s'est arrêtée avant.
    private func decode<T: Sendable>(_ file: URL, rate: Double, from: Double, to: Double?, on queue: DispatchQueue? = nil, _ body: @escaping @Sendable ((Sink) -> Bool) -> T?) async -> T? {
        let asset = AVURLAsset(url: file, options: [AVURLAssetPreferPreciseDurationAndTimingKey: true])
        let track: AVAssetTrack, reader: AVAssetReader
        do {
            guard let first = try await asset.loadTracks(withMediaType: .audio).first else { trouble[file] = "pas de son dans le fichier"; return nil }
            track = first
            reader = try AVAssetReader(asset: asset)
        } catch { trouble[file] = Self.brief(error); return nil }
        let output = AVAssetReaderTrackOutput(track: track, outputSettings: [
            AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: rate, AVNumberOfChannelsKey: 2, AVLinearPCMBitDepthKey: 32,
            AVLinearPCMIsFloatKey: true, AVLinearPCMIsBigEndianKey: false, AVLinearPCMIsNonInterleaved: false,
        ])
        output.alwaysCopiesSampleData = false
        guard reader.canAdd(output) else { return nil }
        reader.add(output)
        if let to { reader.timeRange = CMTimeRange(start: CMTime(seconds: from, preferredTimescale: 48_000), end: CMTime(seconds: to, preferredTimescale: 48_000)) }
        let box = Reading(reader: reader, output: output)
        let result: T? = await onQueue(queue) {
            guard box.reader.startReading() else { return nil }
            defer { if box.reader.status == .reading { box.reader.cancelReading() } }
            return body { sink in
                var buffer: [Float] = []
                while let sample = box.output.copyNextSampleBuffer() {
                    let frames = CMSampleBufferGetNumSamples(sample), time = CMSampleBufferGetPresentationTimeStamp(sample).seconds
                    guard frames > 0, time.isFinite, let block = CMSampleBufferGetDataBuffer(sample) else { continue }
                    let bytes = frames * 2 * MemoryLayout<Float>.size
                    guard CMBlockBufferGetDataLength(block) >= bytes else { continue }
                    if buffer.count < frames * 2 { buffer = [Float](repeating: 0, count: frames * 2) }
                    let status = buffer.withUnsafeMutableBytes { CMBlockBufferCopyDataBytes(block, atOffset: 0, dataLength: bytes, destination: $0.baseAddress!) }
                    guard status == kCMBlockBufferNoErr else { return false }
                    buffer.withUnsafeBufferPointer { sink($0.baseAddress!, frames, time) }
                }
                return box.reader.status == .completed
            }
        }
        trouble[file] = result == nil ? box.reader.error.map(Self.brief) : nil
        if result == nil, (box.reader.error as NSError?)?.code == -11847 { interrupted.insert(file) } else { interrupted.remove(file) }
        return result
    }

    /// Lectures coupées par iOS (`operationInterrupted`, -11847), pas par un défaut du fichier.
    private var interrupted: Set<URL> = []

    private static func brief(_ error: Error) -> String {
        let error = error as NSError, inner = (error.userInfo[NSUnderlyingErrorKey] as? NSError).map { ", \($0.code)" } ?? ""
        return "lecture impossible, erreur \(error.code)\(inner)"
    }

    /// Lu sur une seule file à la fois.
    private struct Reading: @unchecked Sendable { let reader: AVAssetReader; let output: AVAssetReaderTrackOutput }
}
