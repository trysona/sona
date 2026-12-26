// Outil hors ligne d'AutoMix : mêmes fichiers source que les applications.
//   automix analyze titre.wav [-o analyse.json] [--no-voice]
//   automix plan a.json b.json [-r demande.json] [-o plan.json]
//   automix render a.wav b.wav a.json b.json [-r demande.json] [-o mix.wav] [--plan plan.json]
//     Le WAV contient les 12 s avant le mix et les 12 s après.
#include "../core/analysis.hpp"
#include "../core/voice.hpp"
#include "../core/deck.hpp"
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
    for (int i = 1; i < argc; i++) { std::string a = argv[i]; if (a == "-o" || a == "--model" || a == "-r" || a == "--plan") opt[a] = i + 1 < argc ? argv[++i] : ""; else if (a[0] == '-') opt[a] = "1"; else args.push_back(a); }
    if (args.size() < 2) { std::cerr << "automix analyze titre.wav [-o analyse.json]\n"; return 2; }
    auto load = [](const std::string& p, Analysis& a) { if (Analysis::parse(slurp(p), a)) return true; std::cerr << "analyse illisible : " << p << "\n"; return false; };
    auto save = [&](const std::string& t) { if (opt.count("-o") && args[0] == "plan") std::ofstream(opt["-o"]) << t; else std::cout << t << "\n"; };
    Request req; if (opt.count("-r") && !parse(slurp(opt["-r"]), req)) { std::cerr << "demande illisible\n"; return 1; }
    if (args[0] == "plan" && args.size() >= 3) { Analysis a, b; if (!load(args[1], a) || !load(args[2], b)) return 1; save(plan(a, b, req).json()); return 0; }
    if (args[0] == "render" && args.size() >= 5) {
        Wav wa, wb; Analysis a, b; if (!readWav(args[1], wa) || !readWav(args[2], wb) || !load(args[3], a) || !load(args[4], b)) return 1;
        auto stereo = [](Wav& w) { if (w.channels == 1) { std::vector<float> d(w.data.size() * 2); for (size_t i = 0; i < w.data.size(); i++) d[2 * i] = d[2 * i + 1] = w.data[i]; w.data.swap(d); w.channels = 2; } }; stereo(wa); stereo(wb);
        Plan p = plan(a, b, req); auto t = std::chrono::steady_clock::now(); if (opt.count("--plan")) std::ofstream(opt["--plan"]) << p.json();
        auto stem = p.mixes() ? Stem::render(p, wa.data.data(), wa.frames(), 0, wa.rate, wb.rate) : nullptr; if (p.mixes() && !stem) { std::cerr << "rendu impossible\n"; return 1; }
        if (stem && !p.head.empty()) { stem->head = Stem::renderHead(p, wb.data.data(), wb.frames(), 0, wb.rate, wb.rate); if (!stem->head) { std::cerr << "tête impossible\n"; return 1; } }
        double secs = std::chrono::duration<double>(std::chrono::steady_clock::now() - t).count(); const double sr = wb.rate, margin = 12; if (!stem) { p.aLead = wa.frames() / (double)wa.rate; p.lead = 0; p.length = 0; }
        // Avant : le premier titre tel quel, à la fréquence du second.
        std::vector<float> out; double from = std::max(0.0, p.aLead - margin); long lead0 = std::lround((p.aLead - from) * sr); Resampler rl(wa.rate, sr), rr(wa.rate, sr); std::vector<float> l, r; const float gA = (float)fromDb(req.gainA), gB = (float)fromDb(req.gainB);
        long i0 = std::lround(from * wa.rate), i1 = std::min<long>(wa.frames(), std::lround((p.aLead + 0.1) * wa.rate)); std::vector<float> xl, xr; for (long i = i0; i < i1; i++) { xl.push_back(wa.data[i * 2]); xr.push_back(wa.data[i * 2 + 1]); }
        if (wa.rate == wb.rate) { l = xl; r = xr; } else { rl.push(xl.data(), (int)xl.size(), [&](float v) { l.push_back(v); }); rr.push(xr.data(), (int)xr.size(), [&](float v) { r.push_back(v); }); }
        long mix = std::lround((p.lead + p.length + (stem ? std::max(0.0, stem->end() - p.length) : 0) + margin) * sr); out.assign((size_t)(lead0 + mix) * 2, 0);
        for (long i = 0; i < lead0 && i < (long)l.size(); i++) { out[i * 2] = l[i] * gA; out[i * 2 + 1] = r[i] * gA; }
        // Le second titre, avec le premier additionné, par blocs de taille irrégulière comme dans un téléphone.
        long leadN = std::lround(p.lead * sr);
        std::unique_ptr<Session> m; if (stem) { m = std::make_unique<Session>(p, stem, stem, sr, req.gainA, req.gainB); m->protect(p, wb.data.data(), wb.frames(), 0, sr); m->solo(); }
        // Le glissement du premier titre, par le même chemin que dans l'app.
        if (m) { std::vector<float> z((size_t)leadN * 2, 0); for (long i = 0; i < leadN && lead0 + i < (long)std::min(l.size(), r.size()); i++) { z[i * 2] = l[lead0 + i]; z[i * 2 + 1] = r[lead0 + i]; } for (auto& v : z) v *= gA; for (long i = 0; i < leadN; i += 700) m->processOut(i / sr - p.lead, &z[i * 2], &z[i * 2 + 1], 2, (int)std::min(700L, leadN - i), sr, gA); std::copy(z.begin(), z.end(), out.begin() + lead0 * 2); }
        // Avec une tête, le lecteur du second titre ne sert qu'à partir de `hand` ; avant, c'est celui du premier qui joue tout.
        const long hand = std::lround((p.head.empty() ? 0 : p.hand) * sr); const double off = p.head.empty() ? 0 : p.hand - hand / sr + std::lround(p.bHand * sr) / sr - p.bHand; long b0 = std::lround(((p.head.empty() ? p.bStart : p.bHand)) * sr) - hand, done = 0, len = mix - leadN; const int sizes[] = {512, 1024, 471, 940, 64};
        std::vector<float> z((size_t)len * 2, 0); for (long i = hand; i < len && b0 + i < wb.frames(); i++) { z[i * 2] = wb.data[(b0 + i) * 2]; z[i * 2 + 1] = wb.data[(b0 + i) * 2 + 1]; }
        double busy = 0; bool relayed = false; for (int k = 0; done < len; k++) { int n = (int)std::min<long>(sizes[k % 5], len - done); auto q = std::chrono::steady_clock::now(); if (done < hand) n = (int)std::min<long>(n, hand - done); else if (m && !relayed) { m->handOver(-1, 0); relayed = true; } if (m && done < hand) { m->processOut(done / sr, &z[done * 2], &z[done * 2 + 1], 2, n, sr, gA); for (long i = done * 2; i < (done + n) * 2; i++) z[i] /= gB; } else if (m) m->processIn(done / sr + off, &z[done * 2], &z[done * 2 + 1], 2, n); busy += std::chrono::duration<double>(std::chrono::steady_clock::now() - q).count(); done += n; }
        for (long i = 0; i < len * 2; i++) out[(lead0 + leadN) * 2 + i] = z[i] * gB;
        std::cerr << label(p.technique) << " ; " << p.length << " s ; rendu " << secs << " s ; fil audio " << 100 * busy / (len / sr) << " %\n"; return writeWav(opt.count("-o") ? opt["-o"] : "mix.wav", out.data(), (int)(out.size() / 2), 2, wb.rate) ? 0 : 1;
    }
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
