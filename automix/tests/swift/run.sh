#!/bin/sh
# Compile le pont Swift de l'app iOS sous Linux et le compare aux vecteurs partagés. SWIFTC : chemin de swiftc.
set -e
HERE=$(cd "$(dirname "$0")" && pwd); ROOT=$HERE/../..; OUT=${1:-$ROOT/build/swift}; APP=$ROOT/../ios/Encre/Sources/Features/Player/AutoMix
mkdir -p "$OUT"
for f in "$ROOT"/core/*.cpp; do ${CXX:-g++} -std=c++17 -O2 -I"$ROOT/third_party/signalsmith" -c "$f" -o "$OUT/$(basename "$f").o" & done; wait
"${SWIFTC:-swiftc}" -swift-version 5 -import-objc-header "$APP/Sona-Bridging-Header.h" -I "$ROOT/core" -Xcc -I"$ROOT/core" "$APP/MixCore.swift" "$APP/MixPace.swift" "$APP/MixTiming.swift" "$HERE/main.swift" "$OUT"/*.o -lstdc++ -o "$OUT/pont"
"$OUT/pont" "$ROOT/tests/vectors"
