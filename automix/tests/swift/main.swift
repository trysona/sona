import Foundation

// Le pont Swift de l'app, compilé sous Linux avec le cœur : mêmes vecteurs que les tests C++ et Kotlin, et calculs du
// passage de relais. Voir run.sh.

var checks = 0, failures = 0
func check(_ ok: Bool, _ what: String) {
    checks += 1
    if !ok {
        failures += 1
        print("ÉCHEC : \(what)")
    }
}

struct Pair: Decodable { var name: String; var a: String; var b: String; var request: String }
struct Lines: Decodable { var time: Double; var length: Double }
struct Asked: Decodable {
    var style: String?, sameAlbum: Bool?, mixAlbums: Bool?, from: Double?, gainA: Double?, gainB: Double?, last: String?
    var lyricsA: [Lines]?, lyricsB: [Lines]?, instrumentalA: Bool?, instrumentalB: Bool?
}

let folder = URL(fileURLWithPath: CommandLine.arguments[1])
func text(_ name: String) throws -> String { try String(contentsOf: folder.appendingPathComponent("\(name).json"), encoding: .utf8) }
let decoder = JSONDecoder()

for pair in try decoder.decode([Pair].self, from: Data(text("pairs").utf8)) {
    let asked = try decoder.decode(Asked.self, from: Data(text(pair.request).utf8))
    var request = MixRequest(style: asked.style ?? "normal")
    request.sameAlbum = asked.sameAlbum ?? false
    request.mixAlbums = asked.mixAlbums ?? false
    request.from = asked.from ?? 0
    request.gainA = asked.gainA ?? 0
    request.gainB = asked.gainB ?? 0
    request.last = asked.last ?? ""
    request.lyricsA = (asked.lyricsA ?? []).map { .init(time: $0.time, length: Int($0.length)) }
    request.lyricsB = (asked.lyricsB ?? []).map { .init(time: $0.time, length: Int($0.length)) }
    request.instrumentalA = asked.instrumentalA ?? false
    request.instrumentalB = asked.instrumentalB ?? false
    let wanted = try decoder.decode(MixPlanInfo.self, from: Data(text("\(pair.name).plan").utf8))
    guard let plan = try CorePlan(text(pair.a), text(pair.b), request) else {
        check(false, "\(pair.name) : pas de plan")
        continue
    }
    check(plan.info == wanted, "\(pair.name) : \(plan.info.technique) au lieu de \(wanted.technique)")
    let info = plan.info
    guard info.mixes else { continue }
    // La position affichée part de celle du lecteur et ne recule jamais (sauf boucle).
    check(abs(info.heard(at: info.aLead) - info.aLead) < 0.01, "\(pair.name) : position au début du glissement")
    check(info.heard(at: 12) == 12, "\(pair.name) : position avant le mix")
    check(abs(info.heard(at: info.aLead + info.lead) - info.aEntry) < 0.02, "\(pair.name) : position à l'entrée")
}
check(CorePlan("{", "{}", MixRequest(style: "normal")) == nil, "analyse illisible refusée")

// Passage de relais.
typealias T = MixTiming
check(T.next(left: 60, dirty: false) == .wait(2), "loin : on attend")
check(T.next(left: 6.4, dirty: false) == .wait(1.4000000000000004), "on se rapproche")
check(T.next(left: 3, dirty: false) == .cue(late: 0), "à l'heure")
check(T.next(left: 3, dirty: true) == .cue(late: 0), "à l'heure, à replacer")
if case .cue(let late) = T.next(left: 0.1, dirty: false) { check(abs(0.1 + late - 0.6) < 1e-9, "en retard : il reste toujours la marge") } else { check(false, "en retard") }
if case .cue(let late) = T.next(left: -1.2, dirty: true) { check(late > 1.7, "très en retard") } else { check(false, "très en retard") }
check(T.next(left: -3, dirty: false) == .missed, "point d'entrée passé")
let shift = T.shift([(100.3, 0.29, 100.32), (100.40, 0.396, 100.4002), (100.5, 0.6, 100.7)], entryA: 100, startB: 0)
check(abs((shift ?? 1) - 0.0041) < 1e-6, "écart entre lecteurs : \(shift ?? -1)")
check(T.shift([], entryA: 0, startB: 0) == nil, "aucune lecture")
check(T.seam(lastOut: 0.4, lastIn: 0.9, shift: -0.01) > 0.99, "couture après le plus avancé des deux")
check(T.tight(entryA: 199, durationA: 200) && !T.tight(entryA: 190, durationA: 200), "fin de fichier proche")

print("\(checks) vérifications Swift, \(failures) échec(s)")
exit(failures == 0 ? 0 : 1)
