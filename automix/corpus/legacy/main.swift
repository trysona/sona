// L'ancien AutoMix, pour comparer : compilé avec le vrai `MixPlanner.swift` de l'app.
//   swiftc -O main.swift TrackAnalysis.swift ../../../ios/Encre/Sources/Features/Player/MixPlanner.swift -o legacy
//   legacy a.server.json b.server.json  →  plan et automations (une ligne toutes les 25 ms) en JSON
import Foundation

func load(_ path: String) -> TrackAnalysis { try! JSONDecoder().decode(TrackAnalysis.self, from: Data(contentsOf: URL(fileURLWithPath: path))) }
let a = load(CommandLine.arguments[1]), b = load(CommandLine.arguments[2])
let end = min(a.end, a.duration), base = max(a.mixOut, a.end - 16, a.start)
let plan = MixPlanner.plan(MixInputs(aEnd: end, aBase: base, position: max(0, base - 14), a: a, aBPM: nil, b: b, bBPM: nil, fixedLength: nil, effects: true))
var rows: [String] = []
var time = 0.0
while time <= plan.length {
    let f = MixAutomation.frame(plan: plan, t: time / plan.length, gainA: 1, gainB: 1, fx: plan.style != .plain)
    rows.append("[" + [f.volumeA, f.volumeB, f.fxA.highpass, f.fxA.lowpass, f.fxA.wet, f.fxA.delay, f.fxA.dry, f.fxB.highpass, f.fxB.lowpass].map { String(format: "%.4f", Double($0)) }.joined(separator: ",") + "]")
    time += 0.025
}
print("{\"style\":\"\(plan.style)\",\"aStart\":\(plan.aStart),\"bStart\":\(plan.bStart),\"length\":\(plan.length),\"rate\":\(plan.rate),\"aligned\":\(plan.aligned),\"frames\":[\(rows.joined(separator: ","))]}")
