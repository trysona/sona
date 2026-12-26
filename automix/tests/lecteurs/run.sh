#!/bin/sh
# Compile le banc sur un Mac : le moteur de l'app tel quel, son décor, et le cœur C++.
set -e
HERE=$(cd "$(dirname "$0")" && pwd); ROOT=$HERE/../..; OUT=${1:-$ROOT/build/lecteurs}; APP=$ROOT/../ios/Encre/Sources/Features/Player/AutoMix
mkdir -p "$OUT"; cp "$ROOT/models/yamnet-voice.bin" "$OUT/"
for f in "$ROOT"/core/*.cpp; do clang++ -std=c++17 -O3 -I"$ROOT/third_party/signalsmith" -c "$f" -o "$OUT/$(basename "$f").o" & done; wait
swiftc -O -swift-version 5 -import-objc-header "$APP/Sona-Bridging-Header.h" -I "$ROOT/core" -Xcc -I"$ROOT/core" "$APP/MixCore.swift" $(ls "$APP"/MixPace.swift 2>/dev/null) "$APP/MixTiming.swift" "$APP/MixEngine.swift" "$APP/MixStudio.swift" "$HERE/decor.swift" "$HERE/main.swift" "$OUT"/*.o -lc++ -o "$OUT/banc"
