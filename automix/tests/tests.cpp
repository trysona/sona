// Tests du cœur AutoMix. `automix_tests DOSSIER_DES_VECTEURS [--update]` ; ONLY=nom pour un seul groupe.
#include "../core/automix.h"
#include "../core/analysis.hpp"
#include "../core/json.hpp"
#include "../core/deck.hpp"
#include "../core/line.hpp"
#include "../core/render.hpp"
#include <fstream>
#include <iostream>
#include <iterator>
#include <random>
#include <thread>

using namespace automix;
static int failures = 0, checks = 0;
#define CHECK(c) do { checks++; if (!(c)) { failures++; std::cerr << "ÉCHEC " << __func__ << ":" << __LINE__ << "  " #c "\n"; } } while (0)
#define NEAR(a, b, e) do { double x_ = (a), y_ = (b); checks++; if (!(std::fabs(x_ - y_) <= (e))) { failures++; std::cerr << "ÉCHEC " << __func__ << ":" << __LINE__ << "  " #a " = " << x_ << ", attendu " << y_ << "\n"; } } while (0)

static std::string slurp(const std::string& p) { std::ifstream f(p, std::ios::binary); return {std::istreambuf_iterator<char>(f), {}}; }

/// Titre idéal : tempo constant, énergie pleine, intro et outro plus calmes, chant entre `v0` et `v1`.
static Analysis ideal(double bpm, double seconds, double v0, double v1, int key = 8, double first = 0.2) {
    Analysis a; a.duration = seconds; a.start = 0; a.end = seconds; a.bpm = bpm; a.tempoConfidence = 1; a.steady = true; a.downbeatConfidence = 1; a.phraseConfidence = 1;
    for (double t = first; t < seconds; t += 60 / bpm) a.beats.push_back(t);
    int n = (int)std::ceil(seconds / kStep); a.loud.assign(n, -12); a.bass.assign(n, -20); a.mid.assign(n, -20); a.high.assign(n, -26); a.voice.assign(n, 0); a.voiceKnown = true;
    for (int i = 0; i < n; i++) if (i * kStep >= v0 && i * kStep < v1) a.voice[i] = 0.9f;
    double bar = 240 / bpm; for (int b = 0; b * bar + first < seconds; b += 8) a.sections.push_back({first + b * bar, 0.8f});
    a.ending = Ending::cut; a.endingStart = seconds; a.endingConfidence = 0.8f; a.opening = Opening::beat; a.key = a.introKey = a.outroKey = {key, true, 0.6f}; return a;
}

static void json() {
    Analysis a = ideal(120, 180, 20, 150), b; CHECK(Analysis::parse(a.json(), b)); CHECK(b.json() == a.json()); CHECK(b.beats.size() == a.beats.size()); NEAR(b.beats[100], a.beats[100], 1e-3);
    for (const char* t : {"", "{", "[]", "nul", "{\"duration\":}", "{\"duration\":1e999}", "{\"beats\":[1,2", "\"\\u12", "{\"a\":{\"a\":{\"a\":{\"a\":{\"a\":{\"a\":{\"a\":{\"a\":{\"a\":{\"a\":{\"a\":{\"a\":{\"a\":{\"a\":{\"a\":{\"a\":{\"a\":1}}}}}}}}}}}}}}}}}"}) CHECK(!Analysis::parse(t, b));
    // Texte abîmé au hasard : jamais de plantage.
    std::mt19937 g(1); std::string s = a.json(); for (int i = 0; i < 300; i++) { std::string t = s.substr(0, 1 + g() % s.size()); for (int k = 0; k < 4; k++) t[g() % t.size()] = (char)(32 + g() % 90); if (Analysis::parse(t, b)) plan(b, a, {}), plan(a, b, {}); }
}

static void rules() {
    Analysis a = ideal(124, 200, 20, 165), b = ideal(126, 210, 32, 180); Request r;
    Plan p = plan(a, b, r); CHECK(p.mixes()); CHECK(p.beatMatched); CHECK(p.length >= 7); CHECK(p.json() == plan(a, b, r).json());
    // Le chant du premier titre n'est jamais coupé.
    for (double end : {120.0, 150.0, 170.0, 185.0, 198.0}) { Plan q = plan(ideal(124, 200, 20, end), b, r); if (q.mixes()) { double silent = 0; for (auto& m : q.map) silent = std::max(silent, m.a); CHECK(silent >= end - 1); CHECK(q.aEntry + q.swap >= end - 2.5 || !q.beatMatched || q.introTimes); if (q.introTimes) CHECK(q.aEntry + q.length >= end - 1); } }
    // Le second titre part toujours de son début.
    for (double s : {0.0, 0.2, 3.0}) { Analysis c = ideal(126, 210, 32, 180); c.start = s; Plan q = plan(a, c, r); CHECK(q.bStart <= s && q.bStart >= std::max(0.0, s - 0.3)); }
    r.sameAlbum = true; CHECK(!plan(a, b, r).mixes()); r.mixAlbums = true; CHECK(plan(a, b, r).mixes()); r = {};
    CHECK(!plan(ideal(124, 25, 0, 0), b, r).mixes()); CHECK(!plan(a, ideal(124, 25, 0, 0), r).mixes());
    r.from = 199; CHECK(!plan(a, b, r).mixes()); r = {};
    // Position déjà avancée : le mix commence après.
    for (double from : {150.0, 170.0, 185.0, 190.0}) { r.from = from; Plan q = plan(a, b, r); if (q.mixes()) CHECK(q.aLead >= from); } r = {};
    // Tempos incompatibles : jamais de calage, et entre les deux seulement par une boucle ; double et moitié : calage.
    for (double t : {150.0, 175.0}) { Plan q = plan(a, ideal(t, 210, 32, 180), r); CHECK(!q.beatMatched || q.technique == Technique::ride); } { Plan q = plan(ideal(70, 200, 20, 150), ideal(141, 210, 32, 180), r); CHECK(q.beatMatched); NEAR(q.tempo, 141.0 / 140, 0.003); }
    { Plan q = plan(ideal(141, 200, 20, 150), ideal(70, 210, 32, 180), r); CHECK(q.beatMatched); }
    // Une grille douteuse interdit le calage, un style doux interdit les effets.
    { Analysis c = b; c.tempoConfidence = 0.3f; CHECK(!plan(a, c, r).beatMatched); c = b; c.beats.clear(); CHECK(!plan(a, c, r).beatMatched); c = b; c.meter = 3; CHECK(!plan(a, c, r).beatMatched); }
    r.style = Style::soft; for (int k : {8, 2}) for (double t : {124.0, 126.0, 128.0, 90.0}) { auto q = plan(a, ideal(t, 210, 32, 180, k), r).technique; CHECK(q == Technique::none || q == Technique::fade || q == Technique::bassSwap || q == Technique::eq); } r = {};
    for (int k : {8, 2}) for (double t : {124.0, 126.0, 90.0}) { auto q = plan(a, ideal(t, 210, 32, 180, k), r).technique; CHECK(q != Technique::cut && q != Technique::dropSwap); }  // les boucles, elles, servent aussi en style normal
    // Glissement de tempo : jamais plus de 6 %, jamais brusque.
    for (double t : {118.0, 121.0, 126.0, 129.5, 131.0}) for (Style s : {Style::soft, Style::normal, Style::energetic}) { r.style = s; Plan q = plan(a, ideal(t, 210, 32, 180), r); if (!q.beatMatched) continue; double last = 1; for (size_t i = 1; i < q.map.size(); i++) { if (q.map[i].t <= q.map[i - 1].t || q.map[i].jump || q.map[i - 1].jump) continue; double v = (q.map[i].a - q.map[i - 1].a) / (q.map[i].t - q.map[i - 1].t); CHECK(std::fabs(v - 1) < (q.headTempo == 1 ? 0.062 : 0.106)); if (q.map[i].t < 0 && q.headTempo == 1) CHECK(std::fabs(v - last) < 0.0065); last = v; } } r = {};
    // Le second titre change de vitesse : il entre à celle du premier, rejoint la sienne sans à-coup, et les temps tombent ensemble.
    { int seen = 0; for (double t : {116.0, 119.0, 121.0, 126.0, 128.0, 131.0, 133.5}) for (Style s : {Style::soft, Style::normal, Style::energetic}) {
        r.style = s; Plan q = plan(a, ideal(t, 210, 32, 180), r); CHECK(!q.head.empty()); if (q.head.empty() || q.headTempo == 1) continue; seen++; const double wide = s == Style::soft ? 0.05 : s == Style::normal ? 0.08 : 0.10;
        CHECK(q.beatMatched && q.hand > 0 && q.hand < 60); NEAR(q.bAt(0), q.bStart, 1e-3); NEAR(q.bAt(q.hand), q.bHand, 1e-3); NEAR(q.bAt(q.hand + 3), q.bHand + 3, 1e-3); CHECK(std::fabs(q.headTempo - 1) <= wide + 0.01); if (q.introTimes == 0) NEAR(q.headTempo, 124 / t, 0.002); CHECK(q.aLead + q.lead + q.hand < 199);
        double last = q.headTempo; for (double x = 0.5; x < q.hand + 1; x += 0.25) { if (q.introTimes) break; const double v = (q.bAt(x + 0.25) - q.bAt(x)) / 0.25; CHECK(std::fabs(v - last) < 0.005); last = v; } if (!q.introTimes) NEAR(last, 1, 1e-3);
        // Le même temps de mesure dans les deux titres, partout où ils s'entendent.
        if (!q.loopBars) for (double x = 0.2; x < q.length; x += 0.37) { double fa = (q.aAt(x) - 0.2) * 124 / 60, fb = (q.bAt(x) - 0.2) * t / 60; fa -= std::floor(fa); fb -= std::floor(fb); double d = std::fabs(fa - fb); d = std::min(d, 1 - d); CHECK(d * 60 / t < 0.004); } }
      CHECK(seen > 6); r = {}; }
    // Mesures répétées : seulement sans voix, en mesures entières, et le titre reprend son cours normal ensuite.
    { int intro = 0, outro = 0; for (Style s : {Style::normal, Style::energetic}) for (double d = 200; d < 206; d += 0.75) for (double end : {150.0, 190.0}) for (double v0 : {8.2, 16.0, 40.0}) { Request z; z.style = s; Analysis x = ideal(124, d, 20, end), y = ideal(125, 210, v0, 180); Plan q = plan(x, y, z);
        if (q.introTimes) { intro++; CHECK(q.introBars == 4 || q.introBars == 2); CHECK(q.introBars * 240 / 125.0 <= v0 + 0.1); for (size_t i = 1; i < q.head.size(); i++) if (q.head[i].jump) NEAR(q.head[i - 1].a - q.head[i].a, q.introBars * 240 / 125.0, 1e-3); NEAR(q.bAt(q.hand + 1) - q.bAt(q.hand), 1, 1e-6); }
        if (q.loopBars) { outro++; for (size_t i = 1; i < q.map.size(); i++) if (q.map[i].jump) { NEAR(q.map[i - 1].a - q.map[i].a, q.loopBars * 240 / 124.0, 1e-3); CHECK(q.map[i].a >= end - 0.1 || q.map[i - 1].a <= 20.2); } } }
      CHECK(intro > 0); if (!outro) std::cerr << "aucune boucle de sortie\n"; CHECK(outro > 0); }
    // Le doux ne répète jamais de mesure.
    r.style = Style::soft; for (double v0 : {16.0, 40.0}) { Plan q = plan(ideal(124, 200, 20, 190), ideal(125, 210, v0, 180), r); CHECK(!q.introTimes && !q.loopBars); } r = {};
    // Variété : la même technique ne revient pas si une autre se vaut, et le résultat reste déterministe.
    { Plan q = plan(a, b, r); r.last = q.technique; Plan z = plan(a, b, r); double second = q.others.empty() ? 0 : q.others[0].second; if (second > q.score - 0.05) CHECK(z.technique != q.technique); else CHECK(z.technique == q.technique); CHECK(z.json() == plan(a, b, r).json()); r = {}; }
    // Les paroles font foi sur le réseau.
    { Analysis c = a; std::fill(c.voice.begin(), c.voice.end(), 0.f); for (double t = 20; t < 195; t += 4) r.lyricsA.push_back({t, 40}); Plan q = plan(c, b, r); if (q.mixes()) { double e = 0; for (auto& m : q.map) e = std::max(e, m.a); CHECK(e >= 195); } r = {}; }
    // Fondu déjà dans l'enregistrement, morceau caché, silence de fin.
    { Analysis c = a; for (size_t i = 360; i < c.loud.size(); i++) c.loud[i] = -12 - (i - 360) * 0.8f; c.ending = Ending::fade; c.endingStart = 180; c.endingConfidence = 0.9f; CHECK(plan(c, b, r).mixes()); }
    { Analysis c = a; for (int i = 240; i < 300; i++) c.loud[i] = -70; Plan q = plan(c, b, r); if (q.mixes()) CHECK(q.aLead > 150); }
    // Automations : B neutre à la fin, A muet, jamais deux basses.
    for (Style s : {Style::soft, Style::normal, Style::energetic}) for (double t : {124.0, 127.0, 90.0}) for (int k : {8, 1}) {
        r.style = s; Plan q = plan(a, ideal(t, 210, 32, 180, k), r); if (!q.mixes()) continue;
        for (int l : {bVolume, bLow, bMid, bHigh, makeUp}) if (!q.lanes[l].points.empty()) NEAR(q.lanes[l].at(q.length), 0, 0.01);
        CHECK(q.lanes[aVolume].at(q.length) <= -60);
        if (q.beatMatched) for (double x = 0; x < q.length; x += 0.1) { double low = std::min(q.lanes[aVolume].at(x) + q.lanes[aLow].at(x), q.lanes[bVolume].at(x) + q.lanes[bLow].at(x)); CHECK(low < (q.technique == Technique::ride ? -2.5 : -7)); }  // une boucle passe ses basses en un demi-temps, à puissance constante
    }
}

/// Plan minimal pour tester le rendu seul.
static Plan straight(double entry, double lead, double length, double speed) { Plan p; p.technique = Technique::bassSwap; p.beatMatched = true; p.lead = lead; p.length = length; p.aEntry = entry; p.aLead = entry - lead; p.tempo = speed; p.map = {{-lead, entry - lead}, {0, entry}, {length, entry + length * speed}}; return p; }
static std::vector<float> sine(double f, double rate, double seconds, float amp = 0.5f) { std::vector<float> v((size_t)(rate * seconds) * 2); for (size_t i = 0; i < v.size() / 2; i++) v[2 * i] = v[2 * i + 1] = amp * (float)std::sin(2 * kPi * f * i / rate); return v; }

static void raw() {
    // Sans étirement : le rendu est la copie exacte du titre, avant le mix comme pendant.
    const double sr = 44100; std::mt19937 g(3); std::uniform_real_distribution<float> u(-0.5f, 0.5f); std::vector<float> x((size_t)sr * 30 * 2); for (auto& v : x) v = u(g);
    Plan p = straight(12.3456, 1, 8, 1); auto s = Stem::render(p, x.data(), (long)x.size() / 2, 0, sr, sr); CHECK(s != nullptr); if (!s) return;
    long at = std::lround(p.aLead * sr); double worst = 0; for (long i = 0; i < (long)(8.9 * sr); i++) worst = std::max(worst, std::fabs(s->data[i * 2] * 2.0 / 32767 - x[(at + i) * 2])); CHECK(worst < 1e-4);
}

static void stretched() {
    // Un clic par demi-seconde, étiré : chaque clic retombe où le plan le dit, à moins de 3 ms.
    for (double rate : {44100.0, 48000.0}) for (double speed : {0.95, 0.98, 1.004, 1.03, 1.055}) for (double out : {44100.0, 48000.0}) {
        std::vector<float> x((size_t)(rate * 40) * 2, 0); for (int k = 0; k < 78; k++) { size_t c = (size_t)(k * 0.5 * rate); for (int j = 0; j < 400; j++) for (int ch = 0; ch < 2; ch++) x[(c + j) * 2 + ch] = 0.7f * (float)(std::exp(-j / 60.0) * std::sin(2 * kPi * 900 * j / rate)); }
        Plan p = straight(14, 4, 12, speed); p.map[0].a = 14 - 4 * (1 + speed) / 2; p.aLead = p.map[0].a; auto s = Stem::render(p, x.data(), (long)x.size() / 2, 0, rate, out); CHECK(s != nullptr); if (!s) continue;
        double worst = 0; int seen = 0; for (int k = 0; k < 78; k++) {
            double a = k * 0.5, t = -9; for (size_t i = 1; i < p.map.size(); i++) if (a >= p.map[i - 1].a && a < p.map[i].a) t = p.map[i - 1].t + (a - p.map[i - 1].a) / (p.map[i].a - p.map[i - 1].a) * (p.map[i].t - p.map[i - 1].t);
            if (t < -3.8 || t > 11.5) continue; long c = std::lround((t + p.lead) * out), best = 0; double cen = 0, w = 0; for (long i = c - (long)(0.02 * out); i < c + (long)(0.03 * out); i++) { double v = s->data[i * 2]; v *= v; cen += v * i; w += v; } (void)best; double ref = 0, rw = 0; for (int j = 0; j < 400; j++) { double v = std::exp(-j / 60.0) * std::sin(2 * kPi * 900 * j / rate); ref += v * v * j; rw += v * v; }
            worst = std::max(worst, std::fabs(cen / w / out - c / out - ref / rw / rate)); seen++; }
        CHECK(seen > 20); NEAR(worst * 1000, 0, 3);
    }
}

/// Rendu complet d'un plan : la fin de A et, s'il y en a une, la tête de B.
static std::shared_ptr<Stem> full(const Plan& p, const std::vector<float>& a, const std::vector<float>& b, double ra, double rb, double out) { auto s = Stem::render(p, a.data(), (long)a.size() / 2, 0, ra, out); if (s && !p.head.empty()) { s->head = Stem::renderHead(p, b.data(), (long)b.size() / 2, 0, rb, out); CHECK(s->head != nullptr); if (!s->head) return nullptr; } return s; }

static void head() {
    // La tête rejoint le vrai titre à l'échantillon près dès `hand`, à toutes les cadences ; chaque clic tombe où le plan le dit.
    for (double rate : {44100.0, 48000.0}) for (double bpm : {119.0, 126.0, 131.0}) for (double v0 : {8.0, 40.0}) {
        Request r; Plan p = plan(ideal(124, 201.3, 20, 160), ideal(bpm, 210, v0, 180), r); for (auto& l : p.lanes) l.points.clear(); if (p.head.empty()) { CHECK(false); continue; }
        std::vector<float> x((size_t)(rate * 80) * 2, 0); for (int k = 0; k < 158; k++) { size_t c = (size_t)((0.2 + k * 0.5) * rate); for (int j = 0; j < 400; j++) for (int ch = 0; ch < 2; ch++) x[(c + j) * 2 + ch] = 0.7f * (float)(std::exp(-j / 60.0) * std::sin(2 * kPi * 900 * j / rate)); }
        auto s = Stem::renderHead(p, x.data(), (long)x.size() / 2, 0, rate, rate); CHECK(s != nullptr); if (!s) continue; CHECK(s->end() > p.hand + kHold - 0.01);
        double worst = 0; const long k0 = (long)std::ceil(p.bHand * rate); for (long k = k0 + 2; k < k0 + (long)(7 * rate); k++) { float l = 0, q = 0; s->add(k / rate - p.bHand + p.hand, &l, &q, 1, 1, 1, 1); worst = std::max(worst, (double)std::fabs(l - x[k * 2])); } CHECK(worst < 1e-3);
        double off = 0; int seen = 0; for (double t = 0.5; t < p.hand - 0.1; t += 0.001) { const double a = p.bAt(t), b = p.bAt(t + 0.001), c = 0.2 + std::ceil((a - 0.2) / 0.5 - 1e-9) * 0.5; if (!(c >= a && c < b) || b < a) continue; bool near = false; for (auto& h : p.head) near |= h.jump && std::fabs(h.t - t) < 0.06; if (near) continue;
            double cen = 0, w = 0, ref = 0, rw = 0; for (int j = -(int)(0.02 * rate); j < (int)(0.03 * rate); j++) { float l = 0, q = 0; s->add(t + j / rate, &l, &q, 1, 1, 1, 1); cen += l * l * j; w += l * l; } for (int j = 0; j < 400; j++) { double v = std::exp(-j / 60.0) * std::sin(2 * kPi * 900 * j / rate); ref += v * v * j; rw += v * v; } off = std::max(off, std::fabs(cen / w - ref / rw) / rate * 1000); seen++; }
        CHECK(seen > 6); NEAR(off, 0, 3.5);
        std::atomic<int32_t> stop{1}; CHECK(Stem::renderHead(p, x.data(), (long)x.size() / 2, 0, rate, rate, &stop) == nullptr); CHECK(Stem::renderHead(p, x.data(), 0, 0, rate, rate) == nullptr);
    }
}

static double roughness(const std::vector<float>& x) { double m = 0; for (size_t i = 3; i < x.size() / 2; i++) m = std::max(m, (double)std::fabs(x[2 * i] - 3 * x[2 * i - 2] + 3 * x[2 * i - 4] - x[2 * i - 6])); return m; }

static void crisp() {
    // Une batterie ralentie garde ses attaques : sous une basse tenue, chaque coup monte presque aussi vite que dans l'original.
    const double sr = 48000; const Analysis a = ideal(124, 189, 20, 181), b = ideal(107, 210, 32, 180); Request r; r.style = Style::energetic; const Plan p = plan(a, b, r); CHECK(p.technique == Technique::ride); if (p.technique != Technique::ride) return;
    std::vector<float> A((size_t)(sr * 200) * 2); std::mt19937 g(3); std::uniform_real_distribution<float> u(-1, 1); const double beat = 60 / 124.0;
    for (size_t i = 0; i < A.size() / 2; i++) { const double t = i / sr, k = std::fmod(t, beat); A[i * 2] = A[i * 2 + 1] = (float)(0.12 * std::sin(2 * kPi * 55 * t) + 0.5 * std::exp(-k * 30) * u(g)); }
    auto stem = Stem::render(p, A.data(), (long)A.size() / 2, 0, sr, sr); CHECK(stem != nullptr); if (!stem) return;
    // Montée de l'énergie au-dessus de 2 kHz : 8 ms après le coup contre 8 ms avant.
    Biquad hp; hp.highPass(sr, 2000); std::vector<double> sum(1, 0); for (long i = 0; i < stem->frames; i++) { const double y = hp.run(stem->data[i * 2] / 16384.0f); sum.push_back(sum.back() + y * y); }
    int n = 0; double rise = 0; const long w = (long)(0.008 * sr);
    for (size_t i = 1; i < p.map.size(); i++) { const auto& m = p.map[i - 1]; const auto& q = p.map[i]; if (q.t - m.t < 0.1 || std::fabs((q.a - m.a) / (q.t - m.t) - 1) < 0.05) continue;
        for (double x = std::ceil(m.a / beat + 0.02) * beat; x < q.a - 0.02; x += beat) { const double t = m.t + (x - m.a) * (q.t - m.t) / (q.a - m.a); const long k = std::lround((t + p.lead) * sr); if (t > p.swap - 3 || k < 2 * w || k + 2 * w >= (long)sum.size()) continue; n++; rise += 10 * std::log10((sum[k + w] - sum[k]) / (sum[k] - sum[k - w] + 1e-9)); } }
    CHECK(n > 8); rise /= std::max(1, n); if (rise < 18.3) std::cerr << "attaques " << n << " montée " << rise << " dB\n"; CHECK(rise > 18.3);
}

static void smooth() {
    // Aucun clic : un son pur reste lisse, quels que soient le style, la vitesse, la boucle et la taille des blocs. Une vraie cassure vaut
    // cent fois la limite, réglée sur le pire cas : une boucle dont la reprise tombe en opposition de phase exacte.
    const double sr = 48000; auto A = sine(180, sr, 210, 0.45f), B = sine(233, sr, 215, 0.45f); int seen = 0, headed = 0, looped = 0;
    for (Style st : {Style::soft, Style::normal, Style::energetic}) for (double bpm : {124.0, 124.5, 127.0, 90.0}) for (int key : {8, 2}) for (double last : {150.0, 196.0}) {
        Request r; r.style = st; Plan p = plan(ideal(124, 200, 20, last), ideal(bpm, 210, 32, 180, key), r); if (!p.mixes()) continue; seen++;
        auto s = full(p, A, B, sr, sr, sr); CHECK(s != nullptr); if (!s) continue;
        std::vector<float> out((size_t)((p.lead + std::max(s->end(), p.hand) + 2) * sr) * 2, 0); long lead = std::lround(p.lead * sr), total = (long)out.size() / 2;
        Session m(p, s, s, sr, 0, 0); m.solo(); const long hand = std::lround(m.hand * sr), b0 = std::lround(m.bHand * sr); std::mt19937 g(5); headed += !p.head.empty(); looped += p.introTimes > 0 || p.loopBars > 0;
        for (long i = 0; i < lead + hand;) { int n = (int)std::min<long>(lead + hand - i, 64 + g() % 2000); for (int j = 0; j < n; j++) for (int c = 0; c < 2; c++) { size_t k = std::lround(p.aLead * sr) + i + j; out[(i + j) * 2 + c] = k * 2 + c < A.size() ? A[k * 2 + c] : 0; } m.processOut((i - lead) / sr, &out[i * 2], &out[i * 2 + 1], 2, n, sr, 1); i += n; }
        m.handOver(-1, 0); for (long i = lead + hand; i < total; i++) for (int c = 0; c < 2; c++) out[i * 2 + c] = B[(b0 + i - lead - hand) * 2 + c]; const double off = m.hand + b0 / sr - m.bHand;
        for (long i = lead + hand; i < total;) { int n = (int)std::min<long>(total - i, 64 + g() % 2000); m.processIn((i - lead - hand) / sr + off, &out[i * 2], &out[i * 2 + 1], 2, n); i += n; }
        // L'entrée nette du second titre et les coupes sur le temps sont voulues : on les retire de la mesure.
        double w = 0; auto part = [&](double t0, double t1) { long i0 = std::max(0L, (long)((t0 + p.lead) * sr)), i1 = std::min(total, (long)((t1 + p.lead) * sr)); if (i1 - i0 > 10) w = std::max(w, roughness(std::vector<float>(out.begin() + i0 * 2, out.begin() + i1 * 2))); };
        part(-p.lead + 0.01, -0.01); part(0.05, std::max(s->end(), p.hand) + 1.9); if (w > 0.003) for (double z = 0.05; z < std::max(s->end(), p.hand) + 1.9; z += 0.01) { double keep = w; w = 0; part(z, z + 0.012); if (w > 0.003) { std::cerr << name(p.technique) << " " << bpm << " " << w << " à " << z << " / " << p.length << " hand " << p.hand << " fin " << s->end() << " tête " << (s->head ? s->head->end() : 0) << " intro " << p.introTimes << "\n"; w = keep; break; } w = keep; } CHECK(w < 0.003);
        double peak = 0; for (float v : out) peak = std::max(peak, (double)std::fabs(v)); CHECK(peak <= 1.0);
        // Après le mix, le second titre est intact.
        double diff = 0; for (long i = (long)((p.lead + std::max(s->end(), p.hand) + 0.05) * sr); i < total; i++) diff = std::max(diff, (double)std::fabs(out[i * 2] - B[(b0 + i - lead - hand) * 2])); CHECK(diff < 1e-6);
    }
    CHECK(seen > 30); CHECK(headed > 8); CHECK(looped > 0);
}

static void resume() {
    // Pause, appel, changement de sortie : reprendre au même instant donne le même son qu'une lecture continue (filtres réarmés).
    const double sr = 44100; auto A = sine(150, sr, 200), B = sine(210, sr, 60); Plan p = plan(ideal(124, 200, 20, 160), ideal(126, 210, 32, 180), {}); auto s = Stem::render(p, A.data(), 200 * 44100, 0, sr, sr); CHECK(s != nullptr); if (!s) return;
    long n = (long)(p.length * sr); std::vector<float> x(B.begin(), B.begin() + n * 2), y = x; Mixer m(p, s, sr, 0, 0), k(p, s, sr, 0, 0); m.process(0, &x[0], &x[1], 2, (int)n); long c = n / 2; k.process(0, &y[0], &y[1], 2, (int)c); k.process(5000, &y[0], &y[1], 2, 0); Mixer z(p, s, sr, 0, 0); z.process(c / sr, &y[c * 2], &y[c * 2 + 1], 2, (int)(n - c));
    double w = 0; for (long i = c + 4000; i < n; i++) w = std::max(w, (double)std::fabs(x[i * 2] - y[i * 2])); CHECK(w < 2e-3);
    // Hors du mix, rien n'est touché.
    std::vector<float> q(B.begin(), B.begin() + 2000), o = q; m.process(p.length + 60, &q[0], &q[1], 2, 1000); CHECK(q == o); m.process(-50, &q[0], &q[1], 2, 1000); CHECK(q == o);
    // Tampon vide, titre plus court que prévu : silence, pas de plantage.
    CHECK(Stem::render(p, A.data(), 0, 0, sr, sr) == nullptr); auto e = Stem::render(p, A.data(), 100, 0, sr, sr); CHECK(e != nullptr); std::atomic<int32_t> stop{1}; CHECK(Stem::render(p, A.data(), 200 * 44100, 0, sr, sr, &stop) == nullptr);
}

/// Deux lecteurs simulés, chacun avec sa position, ses blocs et ses erreurs, comme sur un iPhone.
static void players() {
    std::mt19937 g(11);
    for (double ra : {44100.0, 48000.0}) for (double rb : {44100.0, 48000.0}) for (double bpm : {125.0, 125.01, 130.0}) for (double late : ra == rb ? std::vector<double>{-0.006, 0.0043} : std::vector<double>{0.0, 0.011}) {
        // Tout est mesuré à la cadence du second ; le premier (à la sienne) est rejoué par interpolation dans la somme.
        std::vector<float> A((size_t)(200 * ra) * 2), B((size_t)(210 * rb) * 2); for (size_t i = 0; i < A.size() / 2; i++) A[2 * i] = A[2 * i + 1] = 0.3f * (float)std::sin(2 * kPi * 150 * i / ra) + 0.1f * (float)std::sin(2 * kPi * 0.9 * i / ra * (1 + i / ra * 0.5)); for (size_t i = 0; i < B.size() / 2; i++) B[2 * i] = B[2 * i + 1] = 0.3f * (float)std::sin(2 * kPi * 210 * i / rb);
        Request q; q.gainA = -2; q.gainB = -5; if (bpm < 126) q.style = Style::soft; Plan p = plan(ideal(124, 200, 20, 160), ideal(bpm, 210, 32, 180), q); CHECK(p.mixes() && p.beatMatched && !p.head.empty() && (std::fabs(p.headTempo - 1) < 1e-9) == (bpm < 126)); if (bpm == 125) { p.head.clear(); p.hand = p.bHand = 0; } auto sa = full(p, A, B, ra, rb, ra), sb = ra == rb ? sa : Stem::render(p, A.data(), (long)A.size() / 2, 0, ra, rb); auto s = std::make_shared<Session>(p, sa, sb, rb, q.gainA, q.gainB);
        const double lagA = 0.0251, vol = fromDb(q.gainA); Deck da, db; da.setOut(s); db.setIn(s); db.setGain(q.gainB);
        // Le premier lecteur a son volume déjà dans le son : on l'écoute pour connaître décalage et niveau.
        const double T0 = -p.lead - 3, T1 = std::max(p.length, p.hand) + 3; long na = (long)((T1 - T0) * ra), nb = (long)((T1 - T0) * rb); std::vector<float> oa(na * 2, 0), ob(nb * 2, 0); const double wait = s->hand, stopA = wait + 2.2, at0 = std::max(wait - std::min(4.0, wait), wait - s->bHand);  // le second lecteur part un peu avant `hand`, muet
        da.listen(); bool set = false; double seam = 0;
        for (long i = 0; i < na;) { int n = (int)std::min<long>(na - i, 256 + g() % 1500); double t = T0 + i / ra; if (t > stopA) break; double at = p.aLead + p.lead + t; long k = std::lround(at * ra); at = k / ra; for (int j = 0; j < n; j++) for (int c = 0; c < 2; c++) oa[(i + j) * 2 + c] = k + j < (long)A.size() / 2 ? A[(k + j) * 2 + c] * (float)vol : 0;
            if (!set && da.heard()) { auto m = da.measure(A.data(), (long)A.size() / 2, 0, ra, 0.2); CHECK(m.ok); NEAR(m.lag * 1000, lagA * 1000, 0.02); NEAR(m.scale, vol, 0.01); da.setLag(m.lag); da.setScale(m.scale); set = true; }
            // La couture est décidée une fois les deux lecteurs en route.
            if (t > wait + (wait > 0 ? -2 : 0.6) && seam == 0) { seam = wait + 1.2; s->handOver(seam, late); }
            da.process(at + lagA, &oa[i * 2], &oa[i * 2 + 1], 2, n, ra); i += n; }
        long first = (long)((-T0 + at0 + late) * rb); for (long i = first; i < nb;) { int n = (int)std::min<long>(nb - i, 300 + g() % 900); long k = std::lround((s->bOrigin + at0) * rb) + i - first; for (int j = 0; j < n; j++) for (int c = 0; c < 2; c++) ob[(i + j) * 2 + c] = B[(k + j) * 2 + c]; db.process(k / rb, &ob[i * 2], &ob[i * 2 + 1], 2, n, rb); i += n; }
        // Somme entendue : lisse partout, y compris au passage de relais, quel que soit le décalage de départ.
        std::vector<float> sum = ob; for (long i = 0; i < nb; i++) { double x = i * ra / rb; long k = (long)x; float f = (float)(x - k); if (k > 1 && k + 2 < na) { const float* z = &oa[(k - 1) * 2]; float a = f * (-0.5f + f * (1 - 0.5f * f)), b = 1 + f * f * (-2.5f + 1.5f * f), c = f * (0.5f + f * (2 - 1.5f * f)), d = f * f * (-0.5f + 0.5f * f); for (int e = 0; e < 2; e++) sum[i * 2 + e] += a * z[e] + b * z[2 + e] + c * z[4 + e] + d * z[6 + e]; } }
        auto part = [&](double t0, double t1) { return roughness(std::vector<float>(sum.begin() + (long)((t0 - T0) * rb) * 2, sum.begin() + (long)((t1 - T0) * rb) * 2)); }; double before = part(T0 + 0.1, std::min(0.0, late) - 0.01), relay = part((wait > 0 ? 0 : late) + 0.05, T1 - 0.1); if (before > 0.0016) for (double z = T0 + 0.1; z < late - 0.02; z += 0.01) if (part(z, z + 0.012) > 0.0016) { std::cerr << "à " << z << " lead " << -p.lead << " " << part(z, z + 0.012) << "\n"; break; } if (before > 0.0016 || relay > 0.0016) std::cerr << "rugosité " << before << " " << relay << " (" << ra << " " << rb << " " << late << ")\n"; CHECK(before < 0.0016); CHECK(relay < 0.0018);  // la musique, elle, dépasse 0,1
        // Le premier lecteur est bien muet après la couture, et le second seul ensuite, à son volume.
        double rest = 0; for (long i = (long)((seam + 0.05 - T0) * ra); i < na; i++) rest = std::max(rest, (double)std::fabs(oa[i * 2])); CHECK(rest == 0); double peak = 0; for (long i = nb - (long)rb; i < nb; i++) peak = std::max(peak, (double)std::fabs(sum[i * 2])); NEAR(peak, 0.3 * fromDb(q.gainB), 0.003);
    }
    // Abandon avant l'entrée du second titre : retour lisse au titre d'origine, puis son intact.
    { const double sr = 44100; auto A = sine(150, sr, 200, 0.3f); Plan p = plan(ideal(124, 200, 20, 160), ideal(126, 210, 32, 180), {}); auto st = Stem::render(p, A.data(), (long)A.size() / 2, 0, sr, sr); auto s = std::make_shared<Session>(p, st, st, sr, 0, 0); Deck d; d.setOut(s); long k0 = std::lround((p.aLead - 1) * sr), n = (long)(p.lead * sr); std::vector<float> x(A.begin() + k0 * 2, A.begin() + (k0 + n) * 2);
      for (long i = 0; i < n; i += 512) { if (i > n / 2) s->release(); d.process((k0 + i) / sr, &x[i * 2], &x[i * 2 + 1], 2, (int)std::min<long>(512, n - i), sr); } CHECK(roughness(x) < 0.0016); double w = 0; for (long i = n / 2 + 10000; i < n; i++) w = std::max(w, (double)std::fabs(x[i * 2] - A[(k0 + i) * 2])); CHECK(w < 1e-6); }
}

/// Deux titres masterisés au plafond, comme un rap actuel : le mix ne sature pas, et la protection baisse le volume sans pomper.
static void hot() {
    const double sr = 44100; auto loud = [&](double f, double seconds, unsigned seed) { std::mt19937 g(seed); std::normal_distribution<float> n(0, 1); std::vector<float> v((size_t)(seconds * sr) * 2); double lp = 0; for (size_t i = 0; i < v.size() / 2; i++) { const double t = i / sr, k = std::fmod(t, 60 / 124.0); lp += 0.3 * (n(g) - lp); const double x = 1.6 * std::sin(2 * kPi * f * t) + 2.5 * std::exp(-k * 18) * std::sin(2 * kPi * 60 * k) + 0.9 * lp + 0.7 * std::sin(2 * kPi * f * 7.03 * t); v[2 * i] = v[2 * i + 1] = 0.97f * (float)std::tanh(1.5 * x); } return v; };
    auto A = loud(52, 200, 1), B = loud(58, 90, 2);
    for (double bpm : {124.0, 128.0}) for (double gain : {0.0, -6.0}) {
        Request q; q.gainA = q.gainB = gain; Plan p = plan(ideal(124, 200, 20, 160), ideal(bpm, 210, 32, 180), q); auto s = full(p, A, B, sr, sr, sr); if (!s) continue; Session m(p, s, s, sr, gain, gain); m.solo();
        CHECK(m.protect(p, B.data(), (long)B.size() / 2, 0, sr)); auto guard = Guard::make(p, *s, B.data(), (long)B.size() / 2, 0, sr, gain, gain); CHECK(guard != nullptr); if (!guard) continue;
        // Jamais plus vite que 0,5 dB en 5 ms : aucune arête audible.
        double jump = 0, low = 1; for (double t = -p.lead; t < s->end(); t += 0.005) { const double u = guard->at(t), v = guard->at(t + 0.005); jump = std::max(jump, std::fabs(20 * std::log10(u / v))); low = std::min(low, u); } CHECK(jump < 0.7); CHECK(gain < -3 || low < 0.95); NEAR(guard->at(s->end() + 5), 1, 1e-3);
        const long lead = std::lround(p.lead * sr), hand = std::lround(m.hand * sr), n = lead + std::lround(std::max(s->end(), m.hand + 1) * sr), b0 = std::lround(m.bHand * sr), a0 = std::lround(p.aLead * sr); std::vector<float> x(n * 2, 0); for (long i = 0; i < (lead + hand) * 2; i++) if (a0 * 2 + i < (long)A.size()) x[i] = A[a0 * 2 + i];
        for (long i = 0; i < lead + hand; i += 1000) m.processOut((i - lead) / sr, &x[i * 2], &x[i * 2 + 1], 2, (int)std::min(1000L, lead + hand - i), sr, (float)fromDb(gain));
        m.handOver(-1, 0); for (long i = lead + hand; i < n; i++) for (int c = 0; c < 2; c++) x[i * 2 + c] = B[(b0 + i - lead - hand) * 2 + c]; for (long i = lead + hand; i < n; i += 1000) m.processIn((i - lead) / sr, &x[i * 2], &x[i * 2 + 1], 2, (int)std::min(1000L, n - i));
        double peak = 0; for (long i = lead; i < n; i++) peak = std::max(peak, std::fabs(x[i * 2]) * (i < lead + hand ? 1 : fromDb(gain))); CHECK(peak < 1.0); CHECK(peak > 0.3);
        std::atomic<int32_t> stop{1}; CHECK(!Guard::make(p, *s, B.data(), (long)B.size() / 2, 0, sr, gain, gain, &stop));
    }
    // La position annoncée par le lecteur tremble de quelques millisecondes à chaque bloc : le son, lui, reste continu.
    auto a = sine(150, sr, 200, 0.3f); Plan p = plan(ideal(124, 200, 20, 160), ideal(128, 210, 32, 180), {}); auto b = sine(210, sr, 90, 0.3f); auto st = full(p, a, b, sr, sr, sr); if (!st) return; auto s = std::make_shared<Session>(p, st, st, sr, 0, 0); Deck d; d.setOut(s); std::mt19937 g(4); std::uniform_real_distribution<double> u(-0.0035, 0.0035);
    const long k0 = std::lround((p.aLead - 2) * sr), n = (long)((2 + p.lead + p.hand) * sr); std::vector<float> x(a.begin() + k0 * 2, a.begin() + (k0 + n) * 2); for (long i = 0; i < n; i += 1024) d.process((k0 + i) / sr + u(g), &x[i * 2], &x[i * 2 + 1], 2, (int)std::min(1024L, n - i), sr);
    const long in = std::lround((2 + p.lead) * sr); CHECK(roughness({x.begin(), x.begin() + (in - 300) * 2}) < 0.002); CHECK(roughness({x.begin() + (in + 2000) * 2, x.end()}) < 0.002);
}

static void race() {
    // Changer de mix pendant que le son tourne : rien ne doit être libéré sous le fil audio (vérifié par les sanitizers).
    Plan p = plan(ideal(124, 200, 20, 160), ideal(126, 210, 32, 180), {}); auto A = sine(150, 44100, 200); auto st = Stem::render(p, A.data(), 200 * 44100, 0, 44100, 44100); Deck d; std::atomic<bool> stop{false}; std::thread audio([&] { std::vector<float> x(1024); long i = 0; while (!stop) { std::fill(x.begin(), x.end(), 0.1f); d.process(p.aLead + (i++ % 1000) * 0.0116, &x[0], &x[1], 2, 512, 44100); } });
    for (int i = 0; i < 4000; i++) { auto s = i % 3 ? std::make_shared<Session>(p, st, st, 44100, 0, 0) : nullptr; if (i & 1) d.setOut(s); else d.setIn(s); if (s && i % 5 == 0) s->handOver(1, 0.002); if (s && i % 7 == 0) s->drop(); d.setGain(-(i % 9)); } stop = true; audio.join(); CHECK(true);
}

/// Fait passer un titre (son 16 bits, `pad` échantillons de remplissage devant et derrière) dans la sortie Android, par blocs.
static void feed(Line& l, std::vector<int16_t>& out, std::vector<double>* place, const std::vector<int16_t>& x, double rate, double offset, double from = 0, double to = 1e9, int pad = 0) {
    std::vector<int16_t> y(pad * 2, 9000); y.insert(y.end(), x.begin(), x.end()); y.insert(y.end(), pad * 2, 9000); long i = std::lround(from * rate), end = std::min((long)y.size() / 2, std::lround(std::min(to, 1e6) * rate));
    while (i < end) { long n = std::min(1152L, end - i); l.push((const uint8_t*)&y[i * 2], n, offset + i / rate); i += n; if (place) for (size_t k = 0; k < l.out().size() / 2; k += 200) place->push_back(l.position(l.outTime() + k / l.rate())); out.insert(out.end(), l.out().begin(), l.out().end()); l.taken(); }
}
static std::vector<int16_t> pack16(const std::vector<float>& x) { std::vector<int16_t> y(x.size()); for (size_t i = 0; i < x.size(); i++) y[i] = (int16_t)std::lrintf(x[i] * 32767); return y; }
static std::vector<float> unpack16(const std::vector<int16_t>& x) { std::vector<float> y(x.size()); for (size_t i = 0; i < x.size(); i++) y[i] = x[i] / 32768.0f; return y; }

static void line() {
    // Sans mix : deux titres se suivent sans blanc ni remplissage d'encodeur, le son est rendu tel quel.
    { auto A = pack16(sine(200, 44100, 6, 0.4f)), B = pack16(sine(200, 44100, 5, 0.4f)); Line l(44100); std::vector<int16_t> o; std::vector<double> at; l.stream(1, 100); CHECK(l.format(44100, 2, 2, 1105, 1105)); feed(l, o, &at, A, 44100, 100, 0, 1e9, 1105); l.stream(2, 106.05); l.format(44100, 2, 2, 1105, 1105); feed(l, o, &at, B, 44100, 106.05, 0, 1e9, 1105); l.finish(); o.insert(o.end(), l.out().begin(), l.out().end());
      auto want = A; want.insert(want.end(), B.begin(), B.end()); CHECK(o == want); for (size_t i = 1; i < at.size(); i++) CHECK(at[i] >= at[i - 1]); NEAR(at.front(), 100, 1e-6); CHECK(at.back() > 110.9); }
    // Cadences différentes, sans mix : raccord sans trou.
    { auto A = pack16(sine(200, 48000, 6, 0.4f)), B = pack16(sine(200, 44100, 6, 0.4f)); Line l(48000); std::vector<int16_t> o; l.stream(1, 0); l.format(48000, 2, 2, 0, 0); feed(l, o, nullptr, A, 48000, 0); l.stream(2, 6); l.format(44100, 2, 2, 0, 0); feed(l, o, nullptr, B, 44100, 6); l.finish(); o.insert(o.end(), l.out().begin(), l.out().end()); NEAR(o.size() / 2.0, 12 * 48000, 2); auto f = unpack16(o); f.erase(f.begin() + (12 * 48000 - 200) * 2, f.end()); CHECK(roughness(f) < 0.012); }
    // Formats : 24 bits, flottant, mono, 5.1 ; formats inconnus refusés.
    { Line l(48000); for (int e : {2, 3, 4, 21, 22}) for (int c : {1, 2, 4, 6, 8}) { CHECK(l.format(48000, c, e, 0, 0)); std::vector<uint8_t> z(4 * 8 * 500); l.stream(e * 10 + c, 0); l.push(z.data(), 500, 0); CHECK(l.out().size() == 1000); l.taken(); } CHECK(!l.format(48000, 2, 1000, 0, 0)); CHECK(!l.format(0, 2, 2, 0, 0)); CHECK(!l.format(48000, 0, 2, 0, 0)); }
    // Mix : le flux est exactement le rendu de référence, lisse, et la position suit ce qu'on entend.
    for (double bpm : {125.0, 125.01, 130.0}) for (double ra : {44100.0, 48000.0}) for (double rb : {44100.0, 48000.0}) {
        const double sr = ra; auto a = sine(150, ra, 200, 0.3f), b = sine(210, rb, 210, 0.3f); auto A = pack16(a), B = pack16(b); Request q; q.gainB = -3; if (bpm < 126) q.style = Style::soft; Plan p = plan(ideal(124, 200, 20, 160), ideal(bpm, 210, 32, 180, 8, 0.5), q); CHECK(p.mixes() && !p.head.empty()); if (bpm == 125) { p.head.clear(); p.hand = p.bHand = 0; } auto st = full(p, a, b, ra, rb, sr); if (!st) continue; const double hand = p.head.empty() ? 0 : p.hand, start = p.head.empty() ? p.bStart : p.bHand;  // avec une tête, le second lecteur commence plus loin
        auto session = [&] { return std::make_shared<Session>(p, st, st, sr, 0, -3); }; Line l(sr); l.setGain(2, -3); std::vector<int16_t> o; std::vector<double> at; const double from = p.aLead - 6, off = 1000, offB = off + 200, stop = start - hand + std::max(p.length, hand) + 8;
        l.stream(1, off); l.format(ra, 2, 2, 0, 0); l.arm(session(), p, 1, 2, 0); CHECK(l.state() == Line::armed); CHECK(l.cut() > 0); feed(l, o, &at, A, ra, off, from, p.aLead + p.lead + hand + 0.8); CHECK(l.state() == Line::gliding); l.stream(2, offB); l.format(rb, 2, 2, 0, 0); feed(l, o, &at, B, rb, offB, 0, stop); CHECK(l.state() == Line::finished || l.state() == Line::mixing);
        auto f = unpack16(o);
        // Lisse partout ; l'entrée nette du second titre (t = 0) est voulue et reste très faible.
        const size_t in = (size_t)((6 + p.lead) * sr); CHECK(roughness({f.begin(), f.begin() + (in - 30) * 2}) < 0.003); CHECK(roughness({f.begin() + (in + 30) * 2, f.end()}) < 0.003); CHECK(roughness({f.begin() + (in - 40) * 2, f.begin() + (in + 40) * 2}) < 0.01); NEAR(o.size() / 2 / sr, 6 + p.lead + hand + stop - start, 0.02);
        // Le temps s'écoule sans reculer ; il passe au second titre à l'entrée, à sa vraie position.
        bool back = false; size_t enter = 0; for (size_t i = 1; i < at.size(); i++) { back |= at[i] < at[i - 1] - 1e-6; if (!enter && at[i] >= offB) enter = i; } CHECK(!back); CHECK(enter > 0); NEAR(at[enter], offB + start, 0.006); NEAR(at[enter - 1], off + p.aEntry + hand, 0.012);
        double tail = 0; for (size_t i = f.size() - (size_t)sr; i < f.size(); i++) tail = std::max(tail, (double)std::fabs(f[i])); NEAR(tail, 0.3 * fromDb(-3), 0.002);

        // Saut en arrière avant le mix : il reste prêt. Saut au-delà du point de mix : le titre finit normalement.
        Line k(sr); k.stream(1, off); k.format(ra, 2, 2, 0, 0); k.arm(session(), p, 1, 2, 0); std::vector<int16_t> z; feed(k, z, nullptr, A, ra, off, p.aLead + 0.3 * p.lead, p.aLead + 0.7 * p.lead); k.flush(); CHECK(k.state() == Line::gliding); feed(k, z, nullptr, A, ra, off, 30, 31); CHECK(k.cut() > 0); k.flush(); z.clear(); feed(k, z, nullptr, A, ra, off, p.aLead + p.lead + hand + 2, p.aLead + p.lead + hand + 4); CHECK(k.state() == Line::dropped); CHECK(z.size() > (size_t)(1.9 * sr) * 2);
        // Saut pendant le mix : le second titre redevient intact.
        Line m(sr); m.stream(1, off); m.format(ra, 2, 2, 0, 0); m.arm(session(), p, 1, 2, 0); feed(m, z, nullptr, A, ra, off, from, p.aLead + p.lead + hand + 0.1); m.stream(2, offB); m.format(rb, 2, 2, 0, 0); feed(m, z, nullptr, B, rb, offB, 0, start + 2); CHECK(m.state() == Line::mixing); m.flush(); CHECK(m.state() == Line::dropped); z.clear(); feed(m, z, nullptr, B, rb, offB, 1, 3); double w = 0; auto g = unpack16(z); for (float v : g) w = std::max(w, (double)std::fabs(v)); NEAR(w, 0.3, 0.002);
        // Un autre titre que prévu, ou le même qui recommence : pas de mix, pas de silence.
        for (int64_t other : {7, 1}) { Line n(sr); n.stream(1, off); n.format(ra, 2, 2, 0, 0); n.arm(session(), p, 1, 2, 0); feed(n, z, nullptr, A, ra, off, from, p.aLead + p.lead + hand + 0.1); n.stream(other, offB); n.format(rb, 2, 2, 0, 0); z.clear(); feed(n, z, nullptr, B, rb, offB, 0, 2); CHECK(n.state() == Line::dropped); CHECK(z.size() > (size_t)(1.9 * sr) * 2); }
        // Abandon en plein glissement : lisse, puis le titre continue.
        Line r(sr); r.stream(1, off); r.format(ra, 2, 2, 0, 0); r.arm(session(), p, 1, 2, 0); z.clear(); feed(r, z, nullptr, A, ra, off, from, p.aLead + 0.5 * p.lead); r.disarm(); CHECK(r.cut() < 0); feed(r, z, nullptr, A, ra, off, p.aLead + 0.5 * p.lead, p.aLead + p.lead + 3); CHECK(r.state() == Line::dropped); CHECK(roughness(unpack16(z)) < 0.003); NEAR(z.size() / 2 / sr, 6 + p.lead + 3, 0.02);
    }
}

static void analyzer() {
    // Boîte à rythmes exacte : tempo, temps et mesures retrouvés.
    const double sr = 44100, bpm = 121.3; std::vector<float> x((size_t)(sr * 60) * 2, 0); std::mt19937 g(2); std::normal_distribution<float> n(0, 1);
    for (int k = 0; 0.4 + k * 60 / bpm < 59; k++) { size_t c = (size_t)((0.4 + k * 60 / bpm) * sr); for (int j = 0; j < 6000; j++) { float v = 0.6f * (float)(std::exp(-j / 2500.0) * std::sin(2 * kPi * (50 + 90 * std::exp(-j / 900.0)) * j / sr)); if (k % 4 == 1 || k % 4 == 3) v += 0.25f * n(g) * (float)std::exp(-j / 1500.0); if (k % 4 == 0) v += 0.15f * (float)(std::exp(-j / 5000.0) * std::sin(2 * kPi * (k / 4 % 2 ? 220 : 262) * j / sr)); x[(c + j) * 2] += v; x[(c + j) * 2 + 1] += v; } }
    am_analyzer* a = am_analyzer_new(sr, 2, nullptr); for (size_t i = 0; i < x.size() / 2; i += 3000) am_analyzer_push(a, &x[i * 2], (int)std::min<size_t>(3000, x.size() / 2 - i)); char* t = am_analyzer_finish(a, false); CHECK(t); Analysis r; CHECK(Analysis::parse(t, r)); am_free(t);
    NEAR(r.bpm, bpm, 0.05); CHECK(r.steady); double w = 0; for (size_t i = 4; i < r.beats.size() - 4; i++) { double q = (r.beats[i] - 0.4) * bpm / 60; w = std::max(w, std::fabs(q - std::round(q)) * 60 / bpm); } CHECK(w < 0.01); CHECK(!r.voiceKnown);
    // Silence, bruit, titre minuscule : une réponse, jamais un plantage.
    for (int kind = 0; kind < 3; kind++) { am_analyzer* b = am_analyzer_new(48000, 1, nullptr); std::vector<float> z(kind == 2 ? 100 : 48000 * 12); if (kind == 1) for (auto& v : z) v = 0.1f * n(g); am_analyzer_push(b, z.data(), (int)z.size()); char* o = am_analyzer_finish(b, false); CHECK(o); am_free(o); }
    CHECK(am_analyzer_finish(am_analyzer_new(44100, 2, nullptr), true) == nullptr); CHECK(am_analyzer_new(0, 2, nullptr) == nullptr); char* e = am_analyzer_finish(am_analyzer_new(44100, 2, nullptr), false); am_free(e);
}

/// Trap : grosses caisses en 3-3-2, souvent à contretemps, caisse claire sur le 3, accord sur le 1, voix brouillonne par-dessus.
static void trap() {
    const double sr = 22050, bpm = 140.3, off = 0.4, B = 60 / bpm; const int bars = 44;
    for (double loud : {0.0, 0.2}) {
        std::vector<float> x((size_t)(sr * (off + bars * 4 * B + 1)), 0); std::mt19937 g(5); std::normal_distribution<float> n(0, 1); std::uniform_real_distribution<double> u(0, 1);
        auto add = [&](double t, double len, auto f) { size_t c = (size_t)(t * sr); for (int j = 0; j < len * sr && c + j < x.size(); j++) x[c + j] += (float)f(j / sr); };
        for (int b = 0; b < bars; b++) {
            const double t0 = off + b * 4 * B, root = 220 * std::pow(2, (b % 4 == 1 ? -4 : b % 4 == 2 ? 3 : b % 4 == 3 ? -2 : 0) / 12.0);
            add(t0, 4 * B, [&](double t) { double v = 0; for (double k : {1.0, 1.1892, 1.4983}) v += std::sin(2 * kPi * root * k * t); return 0.06 * v * std::exp(-t / 0.7) * std::min(1.0, t / 0.004); });
            if (b < 4) continue;
            for (double q : b % 2 ? std::vector<double>{0.5, 2.5} : std::vector<double>{0, 1.5, 3.5}) add(t0 + q * B, 0.25, [&](double t) { return 0.5 * std::exp(-t / 0.09) * std::sin(2 * kPi * (48 + 90 * std::exp(-t / 0.02)) * t); });
            add(t0 + 2 * B, 0.15, [&](double t) { return 0.2 * n(g) * std::exp(-t / 0.05); });
            for (int h = 0; h < 8; h++) add(t0 + h * B / 2, 0.04, [&](double t) { return 0.06 * n(g) * std::exp(-t / 0.012); });
        }
        // Syllabes à des instants quelconques.
        for (double t = off + 16 * B; t < off + bars * 4 * B; t += 0.09 + 0.16 * u(g)) { const double hz = 110 + 60 * u(g); add(t, 0.12, [&](double q) { double v = 0; for (int k = 1; k < 9; k++) v += std::sin(2 * kPi * hz * k * q) / k; return loud * v * std::sin(kPi * std::min(1.0, q / 0.12)); }); }
        am_analyzer* a = am_analyzer_new(sr, 1, nullptr); am_analyzer_push(a, x.data(), (int)x.size()); char* t = am_analyzer_finish(a, false); CHECK(t); Analysis r; CHECK(Analysis::parse(t, r)); am_free(t);
        NEAR(r.bpm < 100 ? r.bpm * 2 : r.bpm, bpm, 0.2); CHECK(r.steady); CHECK(r.tempoConfidence >= 0.6f); CHECK(r.beats.size() > 60); if (r.beats.size() < 60) continue;  // lire 70 convient aussi
        std::vector<double> e; for (double q : r.beats) { q = (q - off) / B; e.push_back(std::fabs(q - std::round(q)) * B); } std::sort(e.begin(), e.end()); CHECK(e[e.size() / 2] < 0.015);
        const double one = (r.beats[r.downbeat] - off) / B / (r.bpm < 100 ? 2 : 4);  // une mesure à 70 en vaut deux CHECK(std::fabs(one - std::round(one)) < 0.02);
    }
}

static void vectors(const std::string& dir, bool update) {
    // Mêmes entrées, même plan : ces fichiers sont relus par les tests Swift et Kotlin.
    Json list; CHECK(Json::parse(slurp(dir + "/pairs.json"), list)); int n = 0;
    for (auto& v : list.a) {
        std::string a = slurp(dir + "/" + v["a"].str() + ".json"), b = slurp(dir + "/" + v["b"].str() + ".json"), r = slurp(dir + "/" + v["request"].str() + ".json"), want = dir + "/" + v["name"].str() + ".plan.json"; am_plan* p = am_plan_new(a.c_str(), b.c_str(), r.c_str()); CHECK(p); if (!p) continue;
        char* t = am_plan_json(p); if (update) std::ofstream(want) << t << "\n"; else CHECK(std::string(t) + "\n" == slurp(want)); am_free(t); am_plan_free(p); n++;
    }
    CHECK(n >= 10);
}

/// Style choisi d'après les deux titres : `hit` attaques, `deep` graves sous le niveau (dB).
static void styles() {
    auto song = [](double bpm, float hit, float deep, double loudness = -9) { Analysis a = ideal(bpm, 200, 20, 180); a.attack.assign(a.loud.size(), hit); a.bass = a.loud; for (auto& v : a.bass) v -= deep; a.loudness = loudness; return a; };
    const Analysis trap = song(70, 2.5f, 2), rap = song(92, 1.7f, 2), house = song(124, 2.4f, 2), pop = song(105, 1.2f, 3, -12), rock = song(125, 0.95f, 3, -13), ballad = song(66, 0.8f, 3, -14), guitar = song(96, 1.8f, 20, -14);
    CHECK(suited(trap, rap) == Style::energetic); CHECK(suited(house, trap) == Style::energetic); CHECK(suited(pop, rap) == Style::normal); CHECK(suited(rap, rock) == Style::normal);
    for (auto* q : {&trap, &pop, &ballad, &guitar}) { CHECK(suited(ballad, *q) == Style::soft); CHECK(suited(*q, guitar) == Style::soft); }
    // Rap qui finit au piano : c'est la fin qu'on entend dans le mix.
    Analysis fade = rap; for (size_t i = fade.attack.size() - 130; i < fade.attack.size(); i++) fade.attack[i] = 0.5f; CHECK(drive(fade, true).punch < drive(rap, true).punch - 0.3); NEAR(drive(fade, false).punch, drive(rap, false).punch, 0.25); CHECK(suited(fade, trap) != Style::energetic);
    // Une analyse sans attaques reste au milieu ; le plan suit le style annoncé.
    Analysis bare = rap; bare.attack.clear(); CHECK(suited(bare, trap) == Style::normal);
    Request r; r.style = Style::automatic; for (auto* q : {&rap, &pop, &ballad}) for (auto* n : {&trap, &house, &rock}) { Request s = r; s.style = suited(*q, *n); Plan p = plan(*q, *n, r), w = plan(*q, *n, s); CHECK(p.style == s.style); CHECK(p.technique == w.technique && p.aEntry == w.aEntry && p.length == w.length && p.score == w.score); CHECK(!p.mixes() || p.reasons.size() == w.reasons.size() + 1); }
    CHECK(parse("{\"style\":\"auto\"}", r) && r.style == Style::automatic); CHECK(parse("{}", r) && r.style == Style::normal);
}

/// Passage de relais : le second part de son vrai début sous les dernières phrases, prend les basses quand le vrai chant s'arrête (pas aux mots isolés
/// qui suivent), et la batterie du premier porte son passage calme jusqu'à la reprise.
static void relay() {
    const double barA = 240.0 / 130, barB = 2; auto at = [](std::vector<float>& c, double t0, double t1, float v) { for (int i = (int)std::lround(t0 / kStep); i < (int)std::lround(t1 / kStep) && i < (int)c.size(); i++) c[i] = v; };
    auto first = [&](double adlib) {
        Analysis a = ideal(130, 150, 20, 64 * barA, 8, 0.05); a.attack.assign(a.loud.size(), 1.8f); const double x = 64 * barA, y = 68 * barA; at(a.loud, x, y, -17); at(a.bass, x, y, -25); at(a.high, x, y, -40); at(a.attack, x, y, 0.9f); at(a.voice, x, 150, 0.1f); at(a.loud, 72 * barA, 150, -22); at(a.bass, 72 * barA, 150, -32); at(a.attack, 72 * barA, 150, 0.7f);  // refrain, creux, batterie seule, puis plus rien
        Request r; r.style = Style::energetic; r.lastLength = 9; for (double t = 20; t < x - 1.5; t += 2) r.lyricsA.push_back({t, 28}); for (double t = x + 4; adlib > 0 && t < x + 14; t += 3) r.lyricsA.push_back({t, (int)adlib}); return std::make_pair(a, r);
    };
    Analysis b = ideal(120, 170, 14, 160, 8, 0.05); b.attack.assign(b.loud.size(), 2.4f); at(b.attack, 0, 8, 3); at(b.attack, 8, 16, 1); at(b.loud, 8, 16, -15); at(b.high, 8, 16, -36); at(b.voice, 2.5, 4, 0.85f);  // un son martelé, pris pour une voix
    for (int adlib : {4, 8}) {
        auto [a, r] = first(adlib); const Plan p = plan(a, b, r); const double end = p.aAt(p.length);
        CHECK(p.beatMatched && p.bStart < 0.1 && !p.loopBars && !p.introTimes); CHECK(p.aEntry < 63 * barA && p.aEntry > 59 * barA); NEAR(end, p.aEntry + 8 * barA, 0.1); NEAR(p.bAt(p.length), 8 * barB, 0.15);  // rien de coupé ni de bouclé
        double takes = 0; while (takes < p.length && p.lanes[bLow].at(takes) < -1) takes += 0.05; NEAR(p.aAt(takes), 64 * barA, 0.5); CHECK(p.lanes[aLow].at(takes + 0.3) < -20);  // les basses changent de main à la fin du chant
        CHECK(p.lanes[aVolume].at(p.length - 1.2) > 0 && p.lanes[aVolume].at(p.length) < -60);  // la batterie tient, puis s'arrête net
        CHECK(std::any_of(p.reasons.begin(), p.reasons.end(), [](auto& s) { return s.find("dernières phrases") != std::string::npos; })); CHECK(std::any_of(p.reasons.begin(), p.reasons.end(), [](auto& s) { return s.find("passage calme") != std::string::npos; }));
    }
    // De vraies phrases jusqu'au bout : on ne prend pas leur début pour la fin du chant.
    { auto [a, r] = first(0); at(a.voice, 64 * barA, 150, 0.9f); for (double t = 64 * barA + 1; t < 146; t += 2) r.lyricsA.push_back({t, 28}); const Plan p = plan(a, b, r); CHECK(std::none_of(p.reasons.begin(), p.reasons.end(), [](auto& s) { return s.find("dernières phrases") != std::string::npos && s.find("second titre part") != std::string::npos; }) || p.aAt(p.length) > 140); }
    // Le second ne repart pas vraiment : la batterie n'est pas gardée, son arrêt ferait un trou.
    { auto [a, r] = first(8); Analysis c = b; at(c.loud, 16, 40, -24); at(c.high, 16, 40, -30); const Plan p = plan(a, c, r); CHECK(std::none_of(p.reasons.begin(), p.reasons.end(), [](auto& s) { return s.find("passage calme") != std::string::npos; })); }
}

/// Tempos trop éloignés : les dernières mesures tournent une fois, sans voix, puis le second titre tombe sur son premier temps.
static void apart() {
    int echo = 0, looped = 0, total = 0;
    for (Style s : {Style::normal, Style::energetic}) for (double ta : {84.0, 92.0, 124.0}) for (double tb : {70.0, 104.0, 174.0}) for (double d = 180; d < 190; d += 1.3) for (double v1 : {150.0, 171.0, 190.0}) for (double first : {0.0, 0.2, 1.1}) {
        Analysis a = ideal(ta, d, 20, std::min(v1, d)), b = ideal(tb, 200, 25, 180, 8, first); Request r; r.style = s; const Plan q = plan(a, b, r); if (!q.mixes() || q.beatMatched) continue; const bool plain = v1 < 160 && s == Style::energetic; total += plain;
        if (q.technique != Technique::echoOut) continue;
        echo += plain; NEAR(q.bStart + q.swap, first, first < 2.6 ? 0.01 : 9); const double bar = 240 / ta;
        CHECK(q.aAt(q.swap) > d - 12 * bar); double at = std::fmod(q.aAt(q.swap - 1e-6) - 0.2 + 1e-3, bar); if (q.loopBars) CHECK(at < 0.01 || at > bar - 0.01);
        NEAR(q.lanes[aVolume].at(q.swap + 0.05), kMute, 1); NEAR(q.lanes[aVolume].at(q.swap - 0.05), 0, 0.1);
        int jumps = 0; for (size_t i = 1; i < q.map.size(); i++) { CHECK(q.map[i].t >= q.map[i - 1].t); if (q.map[i].jump) { jumps++; NEAR(q.map[i - 1].a - q.map[i].a, q.loopBars * bar, 1e-3); CHECK(q.loopBars * bar > 2.9); for (double x = q.map[i].a; x < q.map[i - 1].a - 0.5; x += kStep) CHECK(a.voice[(int)(x / kStep)] < 0.5); } else NEAR(q.map[i].a - q.map[i - 1].a, q.map[i].t - q.map[i - 1].t, 1e-3); }
        if (q.loopBars) { looped += plain; CHECK(jumps == 1); CHECK(q.aLead + q.lead + q.swap <= a.duration + 0.01); }
    }
    std::cout << "tempos éloignés : " << echo << " échos dont " << looped << " sur boucle, sur " << total << " mix sans calage\n"; CHECK(echo > total * 0.6); CHECK(looped > echo * 0.4);
}

/// Tempos éloignés, fin sans voix : la boucle rejoint le tempo du second titre, et chaque frappe tombe sur la sienne.
static void ride() {
    int seen = 0, total = 0, over = 0, far = 0, loops = 0, quiet = 0, usual = 0, of = 0;
    for (Style s : {Style::normal, Style::energetic}) for (double ta : {92.0, 100.0, 124.0, 146.0}) for (double tb : {85.0, 106.0, 117.0, 135.0}) for (double d : {190.0, 191.3, 193.1}) for (double v1 : {150.0, 172.0, 181.0, 189.0}) for (double vb : {0.4, 9.0, 25.0}) for (int hole : {0, 1}) {
        Analysis a = ideal(ta, d, 12, v1), b = ideal(tb, 200, vb, 180); Request r; r.style = s;
        if (hole) for (int i = (int)(v1 / kStep); i < (int)a.loud.size(); i++) a.loud[i] = -22;  // la batterie s'arrête avec le chant : la boucle vient d'ailleurs, ou reste légère
        const Plan q = plan(a, b, r); total++; of += v1 < 185; usual += v1 < 185 && q.beatMatched; if (q.technique != Technique::ride) continue; seen++;
        const double pa = 60 / ta, pb = 60 / tb; CHECK(q.beatMatched && q.score > 0.5); CHECK(q.aLead + q.lead + 2.3 <= d); NEAR(q.aAt(-q.lead), q.aLead, 1e-6); over += q.swap > 3 * pb; far += std::fabs(q.tempo - 1) > 0.08; CHECK(std::fabs(std::log(q.tempo)) < 0.165);
        // Entrée muette : le second tourne sans s'entendre sur le début de son intro, qui est sans voix, et apparaît sur une mesure.
        const bool muted = q.lanes[bVolume].at(0) <= kMute && q.lanes[bVolume].at(0.01) <= kMute; double z = 0; if (muted) { while (z < q.swap && q.lanes[bVolume].at(z) <= kMute + 0.5) z += 0.001; quiet++; }
        if (muted && z > 0.1) { CHECK(q.lead <= 3 || q.aLead + q.lead + 2.5 >= d); CHECK(q.bStart >= 0 && q.bStart + z <= 12.3 && q.lead >= 0.5 - 1e-9); for (double t = 0; t < z - 0.1; t += kStep) CHECK(b.voice[(int)((q.bStart + t) / kStep)] < 0.5); }
        double before = 1; int jumps = 0;
        for (size_t i = 1; i < q.map.size(); i++) {
            auto& m = q.map[i - 1]; auto& n = q.map[i]; CHECK(n.t >= m.t - 1e-9);
            if (n.jump) { jumps++; double e = n.a; for (size_t k = i + 1; k < q.map.size() && !q.map[k].jump && q.map[k].t < q.swap + 0.01; k++) e = q.map[k].a; for (double x = n.a + 0.1; x < e - 0.6; x += kStep) CHECK(a.voice[(int)(x / kStep)] < 0.5); continue; }
            if (n.t - m.t < 1e-6) continue;
            const double v = (n.a - m.a) / (n.t - m.t); CHECK(v > 0.71 && v < 1.41); if (n.t <= q.swap + 1e-6) { CHECK(std::fabs(v / before - 1) < 0.03); before = v; }  // jamais d'à-coup
            const double beat = (n.a - 0.2) / pa; if (n.t < q.swap + 0.01) NEAR(2 * beat, std::round(2 * beat), 2e-3);
            if (n.t >= z + 0.06 - 1e-6 && n.t < q.swap + 0.01) { const double k = (q.bStart + n.t - 0.2) / pb; NEAR(2 * k, std::round(2 * k), 2e-3); }
        }
        loops += jumps > 0; NEAR(std::fmod((q.bStart + q.swap - 0.2) / pb + 1e-3, 2), 0, 0.01);
        for (double t = 0.1; t < q.swap - pb; t += kStep) if (b.voice[(int)((q.bStart + t) / kStep)] >= 0.5 && t <= q.swap - 1.2) { CHECK(!"voix avant le relais"); if (failures < 9) std::cerr << ta << " " << tb << " " << vb << " swap " << q.swap << " t " << t << "\n"; break; }
        NEAR(q.lanes[aVolume].at(q.swap + 0.02), kMute, 1); { const double v = q.lanes[aVolume].at(q.swap - 0.1); CHECK(v < 0.1 && v > -5.1); }
    }
    std::cout << "boucles qui rejoignent le tempo : " << seen << " sur " << total << ", dont " << over << " avec l'intro dessus et " << far << " à plus de 8 % d'écart, " << quiet << " à entrée muette\n"; CHECK(quiet > 20); CHECK(usual > of * 0.2); CHECK(over > seen * 0.3); CHECK(far > 20); CHECK(loops > seen * 0.8);
    // Le son : un claquement par temps ; après étirement, chacun tombe où le plan le dit, à moins de 5 ms.
    for (double tb : {107.0, 144.0}) for (double v1 : {165.0, 181.0}) { if (tb < 110 && v1 < 170) continue;  // 181 : chant jusqu'au bout, entrée muette
        const double sr = 44100, ta = 124, d = v1 > 180 ? 189 : 200; Request r; r.style = Style::energetic; Plan p = plan(ideal(ta, d, 20, v1), ideal(tb, 200, 25, 180), r); CHECK(p.technique == Technique::ride); if (p.technique != Technique::ride) continue; for (auto& l : p.lanes) l.points.clear();
        std::vector<float> x((size_t)(200 * sr) * 2, 0); for (double t = 0.2; t < 199; t += 60 / ta) { const size_t c = (size_t)std::lround(t * sr); for (int j = 0; j < 400; j++) for (int ch = 0; ch < 2; ch++) x[(c + j) * 2 + ch] = 0.7f * (float)(std::exp(-j / 60.0) * std::sin(2 * kPi * 900 * j / sr)); }
        auto st = Stem::render(p, x.data(), (long)x.size() / 2, 0, sr, sr); CHECK(st != nullptr); if (!st) continue; double worst = 0; int hits = 0;
        double ref = 0, rw = 0; for (int j = 0; j < 400; j++) { const double v = std::exp(-j / 60.0) * std::sin(2 * kPi * 900 * j / sr); ref += v * v * j; rw += v * v; }
        for (size_t i = 2; i + 1 < p.map.size(); i++) { if (p.map[i].jump || p.map[i].t > p.swap - 0.1) continue; const long c = std::lround((p.map[i].t + p.lead) * sr); double cen = 0, w = 0; for (long k = c - (long)(0.03 * sr); k < c + (long)(0.04 * sr); k++) { double v = st->data[k * 2]; v *= v; cen += v * (k - c); w += v; } worst = std::max(worst, std::fabs(cen / w - ref / rw) / sr); hits++; }
        CHECK(hits > 12); NEAR(worst * 1000, 0, 5); if (v1 > 180) CHECK(p.aLead + p.lead + 2.3 <= d);
    }
    // Intro très douce : la boucle, baissée, la porte jusqu'à la batterie, au lieu de s'arrêter dans le vide.
    { int bed = 0; for (double tb : {107.0, 110.0, 131.0, 138.0, 144.0}) for (double v1 : {150.0, 172.0, 185.0}) { Analysis b = ideal(tb, 200, 40, 180); const double drop = 0.2 + 8 * 240 / tb; for (int i = 0; i * kStep < drop - 0.1; i++) b.loud[i] = -28;
        const Analysis a = ideal(124, 192, 12, v1); const Plan q = plan(a, b, {}); double least = 0; for (double t = 0; t < std::min(q.length, q.swap - 1.5); t += kStep) least = std::min(least, std::max((double)a.loud[(int)(q.aAt(t) / kStep)] + q.lanes[aVolume].at(t), (double)b.loud[(int)(q.bAt(t) / kStep)] + q.lanes[bVolume].at(t))); CHECK(least > -23); if (q.technique != Technique::ride) continue; bed++; NEAR(q.bStart + q.swap, drop, 0.05); NEAR(q.lanes[aVolume].at(q.swap - 0.5), -5, 0.2); NEAR(q.lanes[bVolume].at(q.swap * 0.6), 0, 0.1); }
      CHECK(bed >= 3); }
    // Tonalités qui jurent : la boucle ne garde que sa batterie, ni basses ni médiums, sous l'intro douce, même chantée.
    { int lean = 0; for (double tb : {107.0, 110.0, 136.0, 140.0, 144.0}) for (double v1 : {150.0, 172.0, 185.0}) { Analysis a = ideal(124, 192, 12, v1), b = ideal(tb, 200, 1.5, 180); const double drop = 0.2 + 4 * 240 / tb; b.sections.insert(b.sections.begin() + 1, {drop, 0.8f}); for (int i = 0; i * kStep < drop - 0.1; i++) b.loud[i] = -28;
        a.attack.assign(a.loud.size(), 2); a.key = a.outroKey = {8, false, 0.9f}; b.key = b.introKey = {2, false, 0.9f}; const Plan q = plan(a, b, {}); if (q.technique != Technique::ride || q.swap < 4) continue; lean++; NEAR(q.bStart + q.swap, drop, 0.05);
        const double mid = 0.6 * q.swap; CHECK(q.lanes[aLow].at(mid) < -10 && q.lanes[aMid].at(mid) < -7 && q.lanes[aVolume].at(mid) > -1); }
      CHECK(lean >= 3); }
    // Un écho lancé avec la levée du second titre s'entend bien après le relais.
    { const double sr = 44100; auto X = sine(400, sr, 60, 0.4f); Plan p = straight(30, 0.5, 5, 1); p.technique = Technique::echoOut; p.beatMatched = false; p.swap = 1.5; p.echoTime = 0.36; p.lanes[aEcho].points = {{1.0, kMute}, {1.25, -7}}; p.lanes[aVolume].points = {{1.5, 0}, {1.52, kMute}};
      auto s = Stem::render(p, X.data(), (long)X.size() / 2, 0, sr, sr); double e = 0; for (long i = (long)(2.3 * sr); i < (long)(2.8 * sr); i++) e = std::max(e, std::fabs(s->data[i * 2] / 16384.0)); CHECK(e > 0.02); }
}

/// Départ avant la fin et boucles : paroles synchronisées, refrain repris, jamais au milieu d'une ligne.
static void leave() {
    int left = 0, before = 0, phrase = 0, fresh = 0, echo = 0, total = 0; const double bar = 240.0 / 124;
    for (Style s : {Style::soft, Style::normal, Style::energetic}) for (bool same : {true, false}) for (double d = 198.6; d < 205; d += 0.7) for (double v0 : {8.0, 15.6, 31.0}) for (double t : {125.0, 128.0, 152.0}) {
        // Des lignes de deux mesures jusqu'au bout ; `same` : les 16 dernières mesures reprennent un refrain déjà chanté.
        Analysis a = ideal(124, d, 20, d), b = ideal(t, 210, v0, 180); Request r; r.style = s; std::vector<double> starts, ends; const int lines = (int)((d - 0.2) / bar / 2);
        for (int i = 8; i < lines; i++) { const int back = lines - i; const int n = back <= 16 && same ? 20 + (i * 7) % 8 * 3 : 16 + (i * i * i * 7 + i * 13) % 61; const bool chorus = i >= 24 && i < 40; r.lyricsA.push_back({0.2 + i * 2 * bar, chorus && same ? 20 + (i * 7) % 8 * 3 : n}); starts.push_back(r.lyricsA.back().time); ends.push_back(std::min(starts.back() + std::min(8.0, 1 + 0.075 * r.lyricsA.back().length), starts.back() + 2 * bar)); }
        for (int i = 0; i < 40; i++) r.lyricsB.push_back({v0 + i * 4, 30});
        Plan q = plan(a, b, r); if (!q.mixes()) continue; total++;
        double out = 0; for (auto& m : q.map) out = std::max(out, m.a); if (!q.beatMatched) out = q.aEntry;
        if (s == Style::soft) { CHECK(q.left == 0 && !q.loopBars); continue; }
        if (q.left > 0.6) {
            left++; if (!same) fresh++; if (!q.beatMatched || q.technique == Technique::ride) { echo++; CHECK(q.technique == Technique::echoOut || q.technique == Technique::ride); CHECK(same || ends.back() <= out + 0.35); }
            CHECK(q.left <= (s == Style::normal ? 50.1 : 75.1)); CHECK(out >= (s == Style::normal ? 0.68 : 0.6) * d - 0.1); NEAR(out + q.left, d, 0.3);
            for (size_t i = 0; i < starts.size(); i++) CHECK(!(starts[i] < out - 0.4 && ends[i] > out + 0.35));  // aucune phrase coupée
        }
        bool borrowed = q.technique == Technique::ride;  // la première reprise peut venir d'ailleurs dans le titre
        for (size_t i = 1; i < q.map.size(); i++) if (q.map[i].jump) {
            if (borrowed) { borrowed = false; continue; }
            NEAR(q.map[i - 1].a - q.map[i].a, q.loopBars * bar, 1e-3);
            if (q.map[i].t < q.swap - 0.1) before++;
            // Une boucle chantée reprend entre deux phrases, et une seule fois.
            for (size_t k = 0; k < starts.size(); k++) if (starts[k] >= q.map[i].a - 0.05 && starts[k] < q.map[i - 1].a - 0.5) { phrase++; CHECK(q.loopBars == 4); break; }
            for (size_t k = 0; k < starts.size(); k++) CHECK(!(starts[k] < q.map[i].a - 0.4 && ends[k] > q.map[i].a + 0.35));
        }
    }
    std::cerr << "départs " << left << " (suite nouvelle " << fresh << ", en écho " << echo << "), boucles avant le relais " << before << " dont chantées " << phrase << ", sur " << total << " mix\n";
    CHECK(left > 0 && before > 0 && phrase > 0 && echo > 0); CHECK(fresh * 2 < left);
    // Sans paroles synchronisées, on ne sait pas où finit une phrase : le chant va jusqu'au bout.
    Request r; for (double d = 199; d < 204; d += 0.9) { Plan q = plan(ideal(124, d, 20, d), ideal(126, 210, 32, 180), r); CHECK(q.left == 0); }
}

/// Une boucle ne passe jamais par un trou, dure trois secondes au moins, ne ralentit pas trop, et le premier titre s'en va quand le second chante.
static void taste() {
    int loops = 0, seen = 0; double slow = 0, over = 0;
    for (Style s : {Style::normal, Style::energetic}) for (double ta : {92.0, 124.0, 146.0, 170.0}) for (double tb : {76.0, 119.0, 131.0, 172.0}) for (double v1 : {150.0, 172.0}) for (double vb : {0.4, 10.0, 25.0}) for (int hole : {0, 1, 2}) {
        const double d = 191.3, bar = 240 / ta; Analysis a = ideal(ta, d, 12, v1), b = ideal(tb, 200, vb, 180); b.steady = a.steady = true;
        std::vector<Lyric> words; for (double t = vb; t < 178; t += 3) { Lyric l; l.time = t; l.length = 30; words.push_back(l); }
        // Un trou de 2 s dans les basses, ou dans toute la musique, toutes les 16 mesures.
        auto empty = [&](double t) { return hole && t > v1 && std::fmod(t - v1, 16 * bar) > 6 * bar && std::fmod(t - v1, 16 * bar) < 6 * bar + 2.2; };
        for (int i = 0; i < (int)a.loud.size(); i++) if (empty(i * kStep)) { a.bass[i] = -45; if (hole == 2) a.loud[i] = -30; }
        Request r; r.style = s; r.lyricsB = words; const Plan q = plan(a, b, r); if (!q.mixes() || q.technique == Technique::none) continue; seen++;
        for (size_t i = 1; i < q.map.size(); i++) if (q.map[i].jump) {
            loops++; const double a0 = q.map[i].a; CHECK(q.map[i - 1].a - a0 > 2.9);
            double run = 0, worst = 0; for (double t = a0; t < q.map[i - 1].a - 0.1; t += kStep) { run = empty(std::floor(t / kStep) * kStep) ? run + kStep : 0; worst = std::max(worst, run); } CHECK(worst < 1.6);
        }
        if (q.technique == Technique::ride) slow = std::max(slow, std::fabs(std::log(q.tempo)));
        if (q.beatMatched) { double tail = 0; for (double t = 0; t < q.length; t += 0.05) { const double x = q.bAt(t); if (x >= (vb < 1 ? 0 : vb) && x < 178) tail += 0.05; } over = std::max(over, tail); if (tail > 7.2) std::cerr << name(q.technique) << " " << ta << " " << tb << " " << vb << " reste " << tail << "\n"; }
    }
    std::cout << "goût : " << seen << " mix, " << loops << " reprises, vitesse changée de " << slow * 100 << " % au plus, " << over << " s au plus après les paroles\n";
    CHECK(seen > 100); CHECK(loops > 40); CHECK(slow < 0.165); CHECK(over < 7.2);
}

/// Second titre chanté dès le début : un passage sans voix pris plus loin le précède, calé, et décodé à part.
static void borrow() {
    const double sr = 44100; auto X = sine(210, sr, 215, 0.3f), Y = sine(150, sr, 200, 0.3f); int seen = 0, away = 0, swaps = 0;
    for (Style s : {Style::normal, Style::energetic}) for (double tb : {119.0, 124.0, 125.0, 131.0}) for (double from : {60.0, 150.0}) {
        const Analysis a = ideal(124, 200, 20, 165), b = ideal(tb, 210, 0.6, from); Request r; r.style = s; const Plan p = plan(a, b, r); CHECK(p.mixes()); if (!p.introTimes) continue; seen++;
        size_t real = 0; for (size_t i = 0; i < p.head.size(); i++) if (p.head[i].jump) real = i;
        CHECK(p.beatMatched && real > 0); if (!real) continue; const double before = p.head[real].t; CHECK(before > 6.5 && before < 26); CHECK(p.head[real].a < 0.25);
        for (double t = 0.05; t < before - 0.1; t += 0.25) CHECK(b.voice[(int)(p.bAt(t) / kStep)] < 0.5);
        for (double t = 0.3; t < std::min(p.length, 30.0); t += 0.43) { double fa = (p.aAt(t) - 0.2) * 124 / 60, fb = (p.bAt(t) - 0.2) * tb / 60; if (p.loopBars) break; fa -= std::floor(fa); fb -= std::floor(fb); double d = std::fabs(fa - fb); CHECK(std::min(d, 1 - d) * 60 / tb < 0.006); }
        // Échange au milieu : sur le « 1 » du second, après un temps sans basses, et jamais les deux ensemble.
        const double h = p.lanes[bLow].points.empty() ? p.swap : p.lanes[bLow].points.back().t;
        if (h < p.swap - 3) { swaps++; double f = (p.bAt(h) - 0.2) * tb / 240; f -= std::floor(f); CHECK(std::min(f, 1 - f) * 240 / tb < 0.03); CHECK(p.lanes[aLow].at(h - 30 / tb) < -15); for (double t = 0; t < p.length; t += 0.02) CHECK(std::min(p.lanes[aLow].at(t), p.lanes[bLow].at(t)) < -7); }
        const auto n = p.needed(); CHECK(n.from >= 0 && n.to > p.bHand + kHold && n.to - n.from < 90); auto cut = [&](double u, double v) { return std::vector<float>(X.begin() + (long)(u * sr) * 2, X.begin() + std::min((long)X.size(), (long)(v * sr) * 2)); };
        if (n.farTo <= n.farFrom) continue; away++; CHECK(n.farFrom > n.to && n.farTo - n.farFrom < 40);
        const auto near = cut(n.from, n.to), far = cut(n.farFrom, n.farTo); const double u = (long)(n.from * sr) / sr, v = (long)(n.farFrom * sr) / sr;
        auto whole = Stem::renderHead(p, X.data(), (long)X.size() / 2, 0, sr, sr), parts = Stem::renderHead(p, near.data(), (long)near.size() / 2, u, sr, sr, nullptr, {far.data(), (long)far.size() / 2, v});
        CHECK(whole && parts); if (!whole || !parts) continue; double worst = 0; for (double t = 0.1; t < p.hand + 5; t += 0.01) { float x = 0, y = 0, z = 0; whole->add(t, &x, &z, 1, 1, 1, 1); parts->add(t, &y, &z, 1, 1, 1, 1); worst = std::max(worst, (double)std::fabs(x - y)); } CHECK(worst < 0.004);
        auto st = Stem::render(p, Y.data(), (long)Y.size() / 2, 0, sr, sr); CHECK(st != nullptr); if (!st) continue; st->head = parts; Session m(p, st, st, sr, 0, 0); CHECK(m.protect(p, near.data(), (long)near.size() / 2, u, sr));
    }
    std::cout << "passages empruntés : " << seen << " sur 16, dont " << away << " décodés à part, et " << swaps << " échanges au milieu\n"; CHECK(seen > 10); CHECK(away > 5); CHECK(swaps > 5);
    // Longueurs alternées : court après un long, long après un court, et la même paire donne toujours le même mix.
    { double shorts = 0, longs = 0; int n = 0; for (double tb : {119.0, 121.0, 124.0, 126.0, 128.0, 131.0}) for (double v0 : {8.0, 32.0}) { const Analysis a = ideal(124, 200, 20, 165), b = ideal(tb, 210, v0, 180); Request r; const Plan x = plan(a, b, r); CHECK(x.json() == plan(a, b, r).json());
        r.lastLength = 20; const Plan u = plan(a, b, r); r.lastLength = 9; const Plan v = plan(a, b, r); if (!u.beatMatched || !v.beatMatched) continue; n++; CHECK(u.length < 14.5); CHECK(v.length < 23); shorts += u.length; longs += v.length; } CHECK(n > 6); CHECK(longs > 1.35 * shorts); std::cout << "longueurs : " << shorts / n << " s après un long, " << longs / n << " s après un court\n"; }
    // Le passage emprunté reflue jusqu'au niveau du vrai début, dans sa seule bande, et le titre repart à son plein niveau.
    { auto G = sine(80, sr, 60, 0.3f), H = sine(7000, sr, 60, 0.3f); Plan p; p.technique = Technique::eq; p.beatMatched = true; p.hand = 12; p.head = {{0, 30}, {8, 38}, {8, 0.1, true}, {12, 4.1}, {21, 13.1}}; p.bHand = 4.1; p.introTimes = 1; p.ebbFrom = 4; p.ebbTo = 8; p.ebb[0] = -15;
      auto low = Stem::renderHead(p, G.data(), (long)G.size() / 2, 0, sr, sr), high = Stem::renderHead(p, H.data(), (long)H.size() / 2, 0, sr, sr); CHECK(low && high);
      if (low && high) { auto rms = [&](const Stem& st, double t) { double e = 0; const long i0 = (long)((t + st.lead) * sr), n = (long)(0.1 * sr); for (long i = i0; i < i0 + n; i++) e += st.data[i * 2] * st.data[i * 2]; return 10 * std::log10(e / n + 1e-12); };
        NEAR(rms(*low, 7.85) - rms(*low, 3), -13.5, 2.5); NEAR(rms(*low, 8.2) - rms(*low, 3), 0, 0.5); NEAR(rms(*high, 7.85) - rms(*high, 3), 0, 0.7); double last = 1; for (double t = 3.9; t < 7.85; t += 0.2) { const double v = rms(*low, t); if (last <= 0) CHECK(v < last + 0.2 && v > last - 3); last = v; } } }
    // Un titre dont le tout premier temps n'est pas repéré emprunte aussi : sa grille ne perd pas de temps au raccord.
    { const Analysis a = ideal(124, 200, 20, 165); Analysis b = ideal(125, 210, 0.6, 150); b.beats.erase(b.beats.begin()); b.downbeat = b.meter - 1; Request r; r.style = Style::normal; const Plan p = plan(a, b, r); CHECK(p.introTimes > 0); }
}

static void splice() {
    // Boucle dont un repère tombe à quelques millisecondes du raccord : le fondu va jusqu'au bout, sans clic, dans les deux sens de lecture.
    const double sr = 44100; auto X = sine(210, sr, 60, 0.3f); auto worst = [&](const Stem& st, double from, double to) { double w = 0; for (long i = std::max(3L, (long)((from + st.lead) * sr)); i < std::min(st.frames, (long)((to + st.lead) * sr)); i++) w = std::max(w, std::fabs(st.data[i * 2] - 3.0 * st.data[i * 2 - 2] + 3.0 * st.data[i * 2 - 4] - st.data[i * 2 - 6])); return w; };
    for (double speed : {1.0, 1.0116, 0.97}) for (double gap : {0.002, 0.0099, 0.3}) for (int side : {-1, 1}) {
        const double at = 7.0592, back = 5.5814; std::vector<double> t{0, 2, 4, 6}; if (side < 0) t.push_back(at - gap);
        auto path = [&](double a0, double rate, double end) { std::vector<MapPoint> k; for (double v : t) k.push_back({v, a0 + v * rate}); k.push_back({at, a0 + at * rate}); k.push_back({at, a0 + at * rate - back, true}); if (side > 0) k.push_back({at + gap, a0 + (at + gap) * rate - back}); k.push_back({end, a0 + end * rate - back}); return k; };
        Plan p; p.technique = Technique::eq; p.beatMatched = true; p.hand = 12; p.head = path(10, speed, 12); p.bHand = p.head.back().a; p.head.push_back({21, p.bHand + 9});
        auto h = Stem::renderHead(p, X.data(), (long)X.size() / 2, 0, sr, sr); CHECK(h != nullptr); if (h) { const double w = worst(*h, 6.5, 7.6); if (w > 90) std::cerr << "tête " << speed << " " << gap << " " << side << " : " << w << "\n"; CHECK(w <= 90); }
        Plan q; q.technique = Technique::eq; q.beatMatched = true; q.lead = 0.5; q.length = 12; q.map = path(20, speed, 12); q.map.insert(q.map.begin(), {-0.5, 19.5}); q.aLead = 19.5; q.aEntry = 20;
        auto a = Stem::render(q, X.data(), (long)X.size() / 2, 0, sr, sr); CHECK(a != nullptr); if (a) { const double w = worst(*a, 6.5, 7.6); if (w > 90) std::cerr << "fin " << speed << " " << gap << " " << side << " : " << w << "\n"; CHECK(w <= 90); }
    }
}

static void meet() {
    // Fondu entre deux tempos : là où les titres se croisent, un temps de l'un tombe sur un temps de l'autre.
    Request r; r.style = Style::soft; int seen = 0; double worst = 0;
    for (double x : {92.0, 101.0, 118.0, 127.0}) for (double y : {74.0, 88.0, 109.0, 143.0}) for (double start : {0.0, 0.31}) {
        Analysis a = ideal(x, 200, 20, 190), b = ideal(y, 210, 32, 180); for (auto& t : b.beats) t += start;
        const Plan p = plan(a, b, r); if (p.technique != Technique::fade) continue;
        const double at = 0.45 * p.length; auto near = [](const std::vector<double>& v, double t) { double d = 1e9; for (double z : v) if (std::fabs(z - t) < std::fabs(d)) d = z - t; return d; };
        const double d = near(b.beats, p.bStart + at), e = near(a.beats, p.aEntry + at + d); seen++; worst = std::max(worst, std::fabs(e)); CHECK(std::fabs(e) < 0.02);
    }
    std::cerr << "fondus " << seen << ", écart au croisement " << worst * 1000 << " ms au plus\n"; CHECK(seen >= 8);
}

static void dsp() {
    // Le spectre rapide donne celui de la définition, à toutes les tailles utilisées.
    for (int n : {8, 256, 512, 1024, 8192}) {
        std::vector<float> x(n), p(n / 2 + 1); unsigned z = 7; for (auto& v : x) { z = z * 1103515245 + 12345; v = (float)((z >> 16 & 32767) / 16384.0 - 1); }
        RealSpectrum(n).power(x.data(), p.data()); double bad = 0;
        for (int k = 0; k <= n / 2; k += std::max(1, n / 64)) { std::complex<double> c = 0; for (int i = 0; i < n; i++) c += (double)x[i] * std::polar(1.0, -2 * kPi * k * i / n); bad = std::max(bad, std::fabs(std::norm(c) - p[k])); }
        CHECK(bad < 2e-3 * n);
    }
    // Les filtres préparés d'avance rendent le même son que le calcul au vol, quelle que soit la taille des blocs.
    for (auto [from, to] : {std::pair(44100.0, 16000.0), std::pair(48000.0, 16000.0), std::pair(44100.0, 48000.0), std::pair(48000.0, 44100.0)}) {
        Resampler quick(from, to), slow(from + 1e-6, to); std::vector<float> x(60000), a, b; for (size_t i = 0; i < x.size(); i++) x[i] = (float)(0.4 * std::sin(0.05 * i) + 0.2 * std::sin(0.31 * i));
        for (size_t i = 0, m = 1; i < x.size(); i += m, m = m * 7 % 3001 + 1) quick.push(&x[i], (int)std::min(m, x.size() - i), [&](float v) { a.push_back(v); });
        slow.push(x.data(), (int)x.size(), [&](float v) { b.push_back(v); }); quick.finish([&](float v) { a.push_back(v); }); slow.finish([&](float v) { b.push_back(v); });
        CHECK(std::labs((long)a.size() - (long)b.size()) <= 1); double bad = 0; for (size_t i = 0; i < std::min(a.size(), b.size()); i++) bad = std::max(bad, (double)std::fabs(a[i] - b[i])); if (bad > 1e-3) std::cerr << from << " → " << to << " : " << bad << "\n"; CHECK(bad < 1e-3);
    }
}

int main(int argc, char** argv) {
    const char* only = std::getenv("ONLY"); auto run = [&](const char* n, auto f) { if (!only || std::string(only) == n) f(); };
    run("json", json); run("rules", rules); run("raw", raw); run("stretched", stretched); run("head", head); run("crisp", crisp); run("smooth", smooth); run("splice", splice); run("taste", taste); run("borrow", borrow); run("leave", leave); run("styles", styles); run("relay", relay); run("apart", apart); run("ride", ride); run("meet", meet); run("dsp", dsp); run("resume", resume); run("players", players); run("hot", hot); run("race", race); run("line", line); run("analyzer", analyzer); run("trap", trap); run("vectors", [&] { if (argc > 1) vectors(argv[1], argc > 2); });
    std::cout << checks << " vérifications, " << failures << " échec(s)\n"; return failures ? 1 : 0;
}
