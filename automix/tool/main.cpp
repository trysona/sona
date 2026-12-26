// Outil hors ligne d'AutoMix : mêmes fichiers source que les applications.
//   automix analyze titre.wav [-o analyse.json] [--no-voice]
#include "../core/analysis.hpp"
#include "../core/voice.hpp"
#include "wav.hpp"
#include <chrono>
#include <fstream>
#include <iostream>
#include <iterator>
#include <map>

using namespace automix;

static std::string slurp(const std::string& p) { std::ifstream f(p, std::ios::binary); return {std::istreambuf_iterator<char>(f), {}}; }

int main(int argc, char** argv) {
    std::vector<std::string> args; std::map<std::string, std::string> opt;
    for (int i = 1; i < argc; i++) { std::string a = argv[i]; if (a == "-o" || a == "--model") opt[a] = i + 1 < argc ? argv[++i] : ""; else if (a[0] == '-') opt[a] = "1"; else args.push_back(a); }
    if (args.size() < 2) { std::cerr << "automix analyze titre.wav [-o analyse.json]\n"; return 2; }
    std::unique_ptr<VoiceNet> voice; if (!opt.count("--no-voice")) { auto d = slurp(opt.count("--model") ? opt["--model"] : AUTOMIX_MODEL); voice = VoiceNet::load(d.data(), d.size()); if (!voice) std::cerr << "modèle de voix absent\n"; }
    if (args[0] == "analyze") {
        Wav w; if (!readWav(args[1], w)) { std::cerr << "illisible : " << args[1] << "\n"; return 1; }
        auto t = std::chrono::steady_clock::now(); Analyzer an(w.rate, w.channels, voice.get());
        for (int i = 0; i < w.frames(); i += 4096) an.push(&w.data[(size_t)i * w.channels], std::min(4096, w.frames() - i));
        auto r = an.finish().json(); std::cerr << std::chrono::duration<double>(std::chrono::steady_clock::now() - t).count() << " s\n";
        if (opt.count("-o")) std::ofstream(opt["-o"]) << r; else std::cout << r << "\n";
        return 0;
    }
    return 2;
}
