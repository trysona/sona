#include "analysis.hpp"
#include "dsp.hpp"
#include "voice.hpp"
#include <array>
#include <numeric>

namespace automix {
namespace {

constexpr int kRate = 16000, kHop = 160, kWin = 1024, kBands = 40;
constexpr double kFps = 100;           // trames par seconde
constexpr double kMaxSeconds = 900;    // au-delà (mix, podcast), pas d'analyse musicale

// MARK: - Trames

struct Frames {
    int n = 0;
    std::vector<float> flux, low, body;      // attaques : tout le spectre, graves seuls, sous 1 kHz (caisses, sans charleston)
    std::vector<float> fine;                 // attaques toutes les 2 ms
    std::vector<float> bands;                // n × kBands, log
    std::vector<float> pBass, pMid, pHigh;   // puissances
    std::vector<std::array<float, 12>> chroma, chromaBass;  // toutes les 0,25 s
};

std::vector<float> normalized(const std::vector<float>& x, int radius) {
    int n = (int)x.size(); std::vector<double> c(n + 1, 0), c2(n + 1, 0);
    for (int i = 0; i < n; i++) { c[i + 1] = c[i] + x[i]; c2[i + 1] = c2[i] + (double)x[i] * x[i]; }
    std::vector<float> y(n);
    double global = n ? std::sqrt(std::max(0.0, c2[n] / n - (c[n] / n) * (c[n] / n))) : 0;
    for (int i = 0; i < n; i++) {
        int a = std::max(0, i - radius), b = std::min(n, i + radius + 1), m = b - a;
        double mean = (c[b] - c[a]) / m, sd = std::sqrt(std::max(0.0, (c2[b] - c2[a]) / m - mean * mean));
        y[i] = (float)std::max(0.0, (x[i] - mean) / (sd + 0.25 * global + 1e-9));
    }
    return y;
}

Frames frames(const std::vector<float>& x) {
    Frames f; f.n = (int)(x.size() / kHop) + 1;
    RealSpectrum rs(kWin); auto w = hann(kWin); std::vector<float> buf(kWin), p(kWin / 2 + 1);
    // Bandes mel de 30 à 7600 Hz.
    auto mel = [](double hz) { return 1127 * std::log(1 + hz / 700); };
    auto inv = [](double m) { return 700 * (std::exp(m / 1127) - 1); };
    std::array<float, kBands + 2> edge; double lo = mel(30), hi = mel(7600), bin = (double)kWin / kRate;
    for (int b = 0; b < kBands + 2; b++) edge[b] = (float)(inv(lo + (hi - lo) * b / (kBands + 1)) * bin);
    f.bands.resize((size_t)f.n * kBands); f.flux.assign(f.n, 0); f.low.assign(f.n, 0); f.body.assign(f.n, 0);
    f.pBass.resize(f.n); f.pMid.resize(f.n); f.pHigh.resize(f.n);
    int b150 = (int)(150 * bin), b2500 = (int)(2500 * bin);
    for (int i = 0; i < f.n; i++) {
        long s = (long)i * kHop - kWin / 2;
        for (int k = 0; k < kWin; k++) { long j = s + k; buf[k] = j >= 0 && j < (long)x.size() ? x[j] * w[k] : 0; }
        rs.power(buf.data(), p.data());
        float* row = &f.bands[(size_t)i * kBands];
        for (int b = 0; b < kBands; b++) {
            double e = 0; int k0 = (int)std::ceil(edge[b]), k1 = (int)std::floor(edge[b + 2]);
            for (int k = std::max(1, k0); k <= std::min(kWin / 2, k1); k++) {
                double up = (k - edge[b]) / std::max(1e-3f, edge[b + 1] - edge[b]), down = (edge[b + 2] - k) / std::max(1e-3f, edge[b + 2] - edge[b + 1]);
                e += p[k] * std::max(0.0, std::min(up, down));
            }
            if (k1 < k0) e = p[std::max(1, (int)std::lround(edge[b + 1]))];
            row[b] = (float)std::log10(1 + 20 * std::sqrt(e));
        }
        double q[3] = {0, 0, 0};
        for (int k = 1; k <= kWin / 2; k++) q[k <= b150 ? 0 : k <= b2500 ? 1 : 2] += p[k];
        double norm = 1.0 / (kWin * kWin * 0.375 / 2);
        f.pBass[i] = (float)(q[0] * norm); f.pMid[i] = (float)(q[1] * norm); f.pHigh[i] = (float)(q[2] * norm);
        if (i >= 2) {
            const float* prev = row - 2 * kBands; double all = 0, bass = 0, body = 0;
            for (int b = 0; b < kBands; b++) {
                float m = prev[b]; if (b) m = std::max(m, prev[b - 1]); if (b + 1 < kBands) m = std::max(m, prev[b + 1]);
                float d = std::max(0.0f, row[b] - m); all += d; if (edge[b + 1] < 1000 * bin) body += d; if (edge[b + 1] < 150 * bin) bass += std::max(0.0f, row[b] - prev[b]);
            }
            f.flux[i] = (float)all; f.low[i] = (float)bass; f.body[i] = (float)body;
        }
    }
    // Attaques fines, pour caler la phase à quelques millisecondes.
    {
        constexpr int win = 256, hop = 32; RealSpectrum r2(win); auto w2 = hann(win); std::vector<float> b2(win), p2(win / 2 + 1), last(8, 0), cur(8);
        int m = (int)(x.size() / hop) + 1; f.fine.assign(m, 0);
        static const int e[9] = {1, 2, 4, 8, 14, 24, 40, 70, 128};
        for (int i = 0; i < m; i++) {
            long s = (long)i * hop - win / 2;
            for (int k = 0; k < win; k++) { long j = s + k; b2[k] = j >= 0 && j < (long)x.size() ? x[j] * w2[k] : 0; }
            r2.power(b2.data(), p2.data()); double d = 0;
            for (int g = 0; g < 8; g++) { double q = 0; for (int k = e[g]; k < e[g + 1]; k++) q += p2[k]; cur[g] = (float)std::log10(1 + 20 * std::sqrt(q)); d += std::max(0.0f, cur[g] - last[g]); }
            f.fine[i] = (float)d; last = cur;
        }
    }
    // Chroma : 65 à 2000 Hz, et graves seuls pour la fondamentale.
    {
        constexpr int win = 8192, hop = kRate / 4; RealSpectrum r3(win); auto w3 = hann(win); std::vector<float> b3(win), p3(win / 2 + 1);
        int m = (int)(x.size() / hop) + 1; f.chroma.resize(m); f.chromaBass.resize(m); double res = (double)kRate / win;
        for (int i = 0; i < m; i++) {
            long s = (long)i * hop - win / 2;
            for (int k = 0; k < win; k++) { long j = s + k; b3[k] = j >= 0 && j < (long)x.size() ? x[j] * w3[k] : 0; }
            r3.power(b3.data(), p3.data()); std::array<float, 12> c{}, l{};
            for (int k = (int)(55 / res); k < (int)(2000 / res); k++) {
                if (!(p3[k] > p3[k - 1] && p3[k] >= p3[k + 1])) continue;  // sommets seulement
                double a = std::log(p3[k - 1] + 1e-9), b = std::log(p3[k] + 1e-9), d = std::log(p3[k + 1] + 1e-9), off = 0.5 * (a - d) / (a - 2 * b + d + 1e-12);
                double hz = (k + clamp(off, -0.5, 0.5)) * res, note = 69 + 12 * std::log2(hz / 440); int pc = ((int)std::lround(note) % 12 + 12) % 12;
                double tune = 1 - std::min(1.0, std::fabs(note - std::lround(note)) * 1.6);
                float v = (float)(std::sqrt(p3[k]) * tune);
                c[pc] += v / (float)(1 + hz / 800); if (hz < 200) l[pc] += v;
            }
            auto comp = [](std::array<float, 12>& a) { float mx = *std::max_element(a.begin(), a.end()); if (mx > 1e-4f) for (auto& v : a) v = std::sqrt(v / mx); else a.fill(0); };
            comp(c); comp(l); f.chroma[i] = c; f.chromaBass[i] = l;
        }
    }
    return f;
}

// MARK: - Temps

/// Autocorrélation de `o` sur [a, b) pour les décalages 0…maxLag.
std::vector<float> autocorr(const std::vector<float>& o, int a, int b, int maxLag) {
    std::vector<float> r(maxLag + 1, 0); double mean = 0; for (int i = a; i < b; i++) mean += o[i]; mean /= std::max(1, b - a);
    for (int l = 0; l <= maxLag; l++) { double s = 0; for (int i = a + l; i < b; i++) s += (o[i] - mean) * (o[i - l] - mean); r[l] = (float)(s / std::max(1, b - a - l)); }
    if (r[0] > 0) { float z = r[0]; for (auto& v : r) v /= z; }
    return r;
}
inline float at(const std::vector<float>& v, double x) {
    if (x < 0 || x >= v.size() - 1) return 0;
    int i = (int)x; float f = (float)(x - i); return v[i] * (1 - f) + v[i + 1] * f;
}

struct Grid { std::vector<double> beats; double bpm = 0; float confidence = 0; bool steady = false; double contrast = 0; };
/// Ce qui ne dépend pas du tempo retenu : attaques, périodes essayées et leur note, fenêtre par fenêtre.
struct Pulse { int a = 0, b = 0, hop = 200, win = 1000; std::vector<float> e, total; std::vector<double> periods; std::vector<std::vector<float>> local; };

/// Note d'une période (en trames) dans une autocorrélation : ses multiples doivent aussi répondre.
float comb(const std::vector<float>& r, double p) {
    double s = 0, w = 0; for (int k = 1; k <= 4; k++) { if (p * k >= r.size() - 1) break; double g = 1.0 / k; s += g * std::max({at(r, p * k), at(r, p * k - 1), at(r, p * k + 1)}); w += g; }
    return w > 0 ? (float)(s / w) : 0;
}

Pulse pulse(const Frames& f, double start, double end) {
    Pulse u; const int a = u.a = clamp((int)(start * kFps), 0, f.n), b = u.b = clamp((int)(end * kFps), 0, f.n);
    if (b - a < 1200) return u;
    auto o = normalized(f.flux, 60), l = normalized(f.low, 60);
    auto& e = u.e; e.resize(f.n); for (int i = 0; i < f.n; i++) e[i] = std::min(4.0f, o[i]) + 0.6f * std::min(4.0f, l[i]);
    // Tempo par fenêtres de 10 s, puis chemin le plus régulier.
    constexpr int maxLag = 480; const int hop = u.hop, win = u.win; std::vector<std::vector<float>> acs;
    for (int s = a; s + win <= b; s += hop) acs.push_back(autocorr(e, s, s + win, maxLag));
    if (acs.empty()) return u;
    auto& periods = u.periods; for (double q = 55; q <= 215; q *= 1.0075) periods.push_back(6000 / q);
    int P = (int)periods.size(), T = (int)acs.size(); auto& total = u.total; total.assign(P, 0); auto& local = u.local; local.assign(T, std::vector<float>(P));
    for (int t = 0; t < T; t++) for (int p = 0; p < P; p++) {
        double q = 6000 / periods[p], prior = std::exp(-0.5 * std::pow(std::log2(q / 118) / 0.75, 2));
        local[t][p] = std::max(0.0f, comb(acs[t], periods[p])) * (float)(0.35 + 0.65 * prior); total[p] += local[t][p] / T;
    }
    return u;
}

/// Suit les temps autour de la période n° `best`.
Grid follow(const Frames& f, const Pulse& u, double start, double end, int best) {
    Grid g; const int a = u.a, b = u.b, hop = u.hop, win = u.win, P = (int)u.periods.size(), T = (int)u.local.size();
    const auto& e = u.e; const auto& total = u.total; const auto& periods = u.periods; const auto& local = u.local;
    // Chemin : le tempo reste à moins de 15 % du tempo dominant et bouge peu d'une fenêtre à l'autre.
    int span = 19; int lo = std::max(0, best - span), hi = std::min(P - 1, best + span), W = hi - lo + 1;
    std::vector<std::vector<float>> cost(T, std::vector<float>(W)); std::vector<std::vector<int>> from(T, std::vector<int>(W, 0));
    for (int t = 0; t < T; t++) for (int p = 0; p < W; p++) {
        float bestV = -1e9f; int bi = p;
        if (t) for (int d = -3; d <= 3; d++) { int q = p + d; if (q < 0 || q >= W) continue; float v = cost[t - 1][q] - 0.06f * d * d; if (v > bestV) { bestV = v; bi = q; } } else bestV = 0;
        cost[t][p] = bestV + local[t][lo + p] - 0.0006f * (float)((lo + p - best) * (lo + p - best)); from[t][p] = bi;
    }
    std::vector<int> path(T); path[T - 1] = (int)(std::max_element(cost[T - 1].begin(), cost[T - 1].end()) - cost[T - 1].begin());
    for (int t = T - 1; t > 0; t--) path[t - 1] = from[t][path[t]];
    auto period = [&](int i) { int t = clamp((i - a - win / 2 + hop / 2) / hop, 0, T - 1); return periods[lo + path[t]]; };
    // Programmation dynamique (Ellis) : attaques fortes, espacées de la période locale.
    std::vector<float> sm(f.n, 0); for (int i = a; i < b; i++) { double s = 0; for (int k = -3; k <= 3; k++) if (i + k >= 0 && i + k < f.n) s += e[i + k] * std::exp(-0.5 * k * k / 2.0); sm[i] = (float)s; }
    std::vector<float> D(f.n, 0); std::vector<int> back(f.n, -1);
    for (int i = a; i < b; i++) {
        double p = period(i), bv = 0; int bi = -1;
        for (int j = i - (int)(p * 2); j <= i - (int)(p * 0.5); j++) { if (j < a) continue; double d = std::log((i - j) / p), v = D[j] - 160 * d * d; if (v > bv) { bv = v; bi = j; } }
        D[i] = (float)(sm[i] + bv); back[i] = bi;
    }
    int last = b - 1; { int from2 = std::max(a, b - (int)(period(b - 1) * 1.5)); for (int i = from2; i < b; i++) if (D[i] > D[last]) last = i; }
    std::vector<int> raw; for (int i = last; i >= 0; i = back[i]) raw.push_back(i);
    std::reverse(raw.begin(), raw.end()); if (raw.size() < 12) return g;
    // Affinage sur les attaques à 2 ms.
    std::vector<double> bt; for (int i : raw) bt.push_back(i / kFps);
    auto fineAt = [&](double t, double r) { int c = (int)std::lround(t * 500), R = (int)(r * 500), bi = c; float bv = -1; for (int k = c - R; k <= c + R; k++) if (k >= 0 && k < (int)f.fine.size() && f.fine[k] > bv) { bv = f.fine[k]; bi = k; } return std::pair<double, float>(bi / 500.0, bv); };
    std::vector<double> hit(bt.size()); std::vector<float> power(bt.size());
    for (size_t i = 0; i < bt.size(); i++) { auto h = fineAt(bt[i], 0.03); hit[i] = h.first; power[i] = h.second; }
    float pm = median(power) + 1e-6f;
    // Grille constante : période et phase qui expliquent le mieux les attaques de tout le titre, passages sans batterie compris.
    std::vector<double> gaps; for (size_t i = 4; i < bt.size(); i++) gaps.push_back((bt[i] - bt[i - 4]) / 4);
    double T0 = median(gaps);
    struct Hit { double t; float w; }; std::vector<Hit> hits;
    { double m = 0; for (float v : f.fine) m += v; m /= std::max<size_t>(1, f.fine.size()); int i0 = std::max(2, (int)(start * 500)), i1 = std::min((int)f.fine.size() - 2, (int)(end * 500));
      for (int i = i0; i < i1; i++) { float v = f.fine[i]; if (v > 2 * m && v >= f.fine[i - 1] && v > f.fine[i + 1] && v >= f.fine[i - 2] && v > f.fine[i + 2]) { float d = f.fine[i - 1] + f.fine[i + 1] - 2 * v, off = d < 0 ? 0.5f * (f.fine[i - 1] - f.fine[i + 1]) / d : 0; hits.push_back({(i + clamp(off, -0.5f, 0.5f)) / 500, std::min(v, 8 * (float)m)}); } } }
    double ref = (start + end) / 2, span2 = std::max(20.0, end - start);
    auto spectrum = [&](double per) { double s = 0; for (int h : {1, 2, 4}) { double c = 0, d = 0, w = 2 * kPi * h / per; for (auto& x : hits) { double q = w * (x.t - ref); c += x.w * std::cos(q); d += x.w * std::sin(q); } s += std::sqrt(c * c + d * d) * (h == 1 ? 1.0 : 0.5); } return s; };
    double P1 = T0, bs = -1; { double step = T0 * T0 / span2 / 6; int n = std::min(400, (int)(T0 * 0.02 / step)); for (int i = -n; i <= n; i++) { double v = spectrum(T0 + i * step); if (v > bs) { bs = v; P1 = T0 + i * step; } } for (double q = step / 2; q > 1e-7; q /= 2) { double u = spectrum(P1 - q), v = spectrum(P1 + q); if (u > bs) { bs = u; P1 -= q; } else if (v > bs) { bs = v; P1 += q; } } }
    // Phase : noyau étroit autour des temps, puis la même mesure par tranches de 12 s pour vérifier que rien ne dérive.
    auto phaseIn = [&](double from, double to, double guess, double reach, double& score) {
        std::vector<Hit> r; for (auto& x : hits) if (x.t >= from && x.t < to) { double d = (x.t - ref) / P1; r.push_back({(d - std::floor(d)) * P1, x.w}); }
        double bp = guess; score = -1; for (double q = guess - reach; q <= guess + reach; q += 0.001) { double v = 0; for (auto& x : r) { double d = std::fabs(x.t - q); d = std::fmod(d, P1); d = std::min(d, P1 - d); if (d < 0.03) v += x.w * std::exp(-0.5 * d * d / 0.000036); } if (v > score) { score = v; bp = q; } } return bp;
    };
    double sc, phase = 0; { std::vector<double> r; double c = 0, d = 0; for (size_t i = 0; i < bt.size(); i++) { double q = 2 * kPi * (hit[i] - ref) / P1; c += power[i] * std::cos(q); d += power[i] * std::sin(q); } phase = phaseIn(start, end, std::atan2(d, c) / (2 * kPi) * P1, P1 * 0.12, sc); }
    // Part des tranches de `length` secondes calées à 12 ms près sur la grille, et écart médian.
    auto agree = [&](double length, double& off) {
        int n = 0, ok = 0; std::vector<float> e; off = 1;
        for (double t = start; t + length <= end; t += length / 2) { double v, q = phaseIn(t, t + length, phase, std::min(0.06, P1 * 0.2), v); if (v < sc / span2 * length * 0.35) continue; n++; double d = std::fabs(q - phase); ok += d < 0.012; e.push_back((float)d); }
        if (n) off = median(e); return n ? (double)ok / n : 0.0;
    };
    double off = 1, inl = agree(12, off);
    // Une voix forte brouille les tranches courtes : sur 36 s elle se moyenne, alors qu'un tempo joué à la main continue de dériver.
    // `contrast` : attaques tombant sur la grille, contre le hasard (1).
    double all = 0; for (auto& x : hits) all += x.w; const double contrast = all > 0 ? sc / (all * std::sqrt(2 * kPi) * 0.006 / P1) : 0;
    g.contrast = contrast; double offLong = 1, half = 1; const bool firm = contrast >= 1.4 && off < 0.008 && agree(36, offLong) > 0.99 && offLong < 0.006 && agree(24, half) > 0.85;
    double tr = total[best]; float strength = 0; { double s = 0; for (size_t i = 0; i < bt.size(); i++) s += std::min(1.5, (double)sm[raw[i]] / 6); strength = (float)(s / bt.size()); }
    if (inl > 0.85 || firm) {
        // Dernier réglage aux moindres carrés, sur les seules attaques de la grille.
        for (int it = 0; it < 6; it++) {
            double sw = 0, sk = 0, st = 0, skk = 0, skt = 0, c = it < 2 ? 0.012 : 0.006;
            for (auto& x : hits) { double q = (x.t - ref - phase) / P1, k = std::round(q), d = (q - k) * P1; if (std::fabs(d) > 0.02) continue; double w = x.w * std::exp(-0.5 * d * d / (c * c)); sw += w; sk += w * k; st += w * (x.t - ref); skk += w * k * k; skt += w * k * (x.t - ref); }
            double den = sw * skk - sk * sk; if (den <= 0) break;
            double np = (sw * skt - sk * st) / den; if (std::fabs(np / P1 - 1) > 0.001) break; P1 = np; phase = (st - P1 * sk) / sw;
        }
        g.steady = true; double t = ref + phase; t -= std::floor((t - start + 0.03) / P1) * P1;
        for (; t < end + 0.02; t += P1) if (t >= 0) g.beats.push_back(t);
        g.bpm = 60 / P1;
        g.confidence = (float)clamp(0.35 * inl + 0.35 * std::min(1.0f, strength) + 0.6 * std::min(0.5, tr), 0.0, 1.0);
        // Batterie discrète sous la voix : une grille vérifiée d'un bout à l'autre suffit.
        if (firm) g.confidence = std::max(g.confidence, (float)(0.7 + 0.15 * clamp((contrast - 1.4) / 0.2, 0.0, 1.0) * clamp((inl - 0.7) / 0.2, 0.0, 1.0)));
    } else {
        // Tempo vivant : chaque temps suit ses voisins (droite locale sur 9 temps).
        std::vector<double> s(bt.size()); double res = 0;
        for (int i = 0; i < (int)bt.size(); i++) {
            double sw = 0, sk = 0, st = 0, skk = 0, skt = 0;
            for (int j = std::max(0, i - 4); j <= std::min((int)bt.size() - 1, i + 4); j++) { double k = j - i, d = std::fabs(hit[j] - bt[j]), w = std::exp(-0.5 * k * k / 5) * std::min(2.0f, power[j] / pm) / (1 + d * d * 2500); sw += w; sk += w * k; st += w * hit[j]; skk += w * k * k; skt += w * k * hit[j]; }
            double den = sw * skk - sk * sk; s[i] = den > 1e-9 ? (st * skk - sk * skt) / den : hit[i]; res += std::min(0.06, std::fabs(s[i] - hit[i]));
        }
        for (size_t i = 1; i < s.size(); i++) if (s[i] <= s[i - 1] + 0.1) s[i] = s[i - 1] + T0;
        res /= bt.size(); g.beats = s; g.bpm = 60 / T0;
        g.confidence = (float)clamp((0.3 * std::min(1.0f, strength) + 0.5 * std::min(0.5, tr) + 0.2) * (1 - res / 0.05), 0.0, 0.75);
    }
    // Bon niveau : une caisse aussi forte entre les temps que dessus, c'est que le tempo réel est double (drum and bass).
    auto body = normalized(f.body, 80); auto hitAt = [&](double t) { int c = (int)std::lround(t * kFps); float v = 0; for (int j = c - 3; j <= c + 4; j++) if (j >= 0 && j < f.n) v = std::max(v, body[j]); return std::min(4.0f, v); };
    if (g.beats.size() > 24) {
        double on = 0, off = 0; for (size_t i = 0; i + 1 < g.beats.size(); i++) { on += hitAt(g.beats[i]); off += hitAt((g.beats[i] + g.beats[i + 1]) / 2); }
        if (g.bpm < 95 && off > 0.6 * on && on / g.beats.size() > 0.5) { std::vector<double> d; for (size_t i = 0; i < g.beats.size(); i++) { d.push_back(g.beats[i]); if (i + 1 < g.beats.size()) d.push_back((g.beats[i] + g.beats[i + 1]) / 2); } g.beats = d; g.bpm *= 2; }
    }
    return g;
}

Grid track(const Frames& f, double start, double end) {
    const Pulse u = pulse(f, start, end); if (u.total.empty()) return {};
    const int P = (int)u.periods.size(); Grid g = follow(f, u, start, end, (int)(std::max_element(u.total.begin(), u.total.end()) - u.total.begin()));
    if (g.steady || g.bpm <= 0) return g;
    // Grosses caisses en 3-3-2 (trap, drill, afro) : la période la plus nette vaut un temps et demi. On garde le rapport dont la grille tient
    // d'un bout à l'autre ; un tempo joué à la main n'en a aucun et reste tel quel.
    // Elle doit tenir à peu près aussi bien que la première période : sans cela, trois erreurs sur 124 morceaux réels (180 lu pour 120).
    Grid kept = g; for (double ratio : {1.5, 2 / 3.0, 4 / 3.0, 0.75}) {
        const double q = 6000 / (g.bpm * ratio); if (q > u.periods.front() || q < u.periods.back()) continue;
        int best = 0; for (int i = 0; i < P; i++) if (std::fabs(u.periods[i] / q - 1) < 0.03 && (std::fabs(u.periods[best] / q - 1) >= 0.03 || u.total[i] > u.total[best])) best = i;
        Grid h = follow(f, u, start, end, best); if (h.steady && h.contrast >= 1.4 && h.contrast > (kept.steady ? kept.contrast : 0.85 * g.contrast)) kept = std::move(h);
    }
    return kept;
}

// MARK: - Tonalité

Key keyOf(const Frames& f, double from, double to) {
    static const double maj[12] = {6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88};
    static const double min[12] = {6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17};
    static const int camMaj[12] = {8, 3, 10, 5, 12, 7, 2, 9, 4, 11, 6, 1}, camMin[12] = {5, 12, 7, 2, 9, 4, 11, 6, 1, 8, 3, 10};
    std::array<double, 12> c{}; int n = 0;
    for (int i = std::max(0, (int)(from * 4)); i < std::min((int)f.chroma.size(), (int)(to * 4)); i++) { for (int k = 0; k < 12; k++) c[k] += f.chroma[i][k] + 0.5 * f.chromaBass[i][k]; n++; }
    if (n < 16) return {};
    auto corr = [&](const double* p, int r) {
        double mc = 0, mp = 0; for (int k = 0; k < 12; k++) { mc += c[k]; mp += p[k]; } mc /= 12; mp /= 12; double s = 0, a = 0, b = 0;
        for (int k = 0; k < 12; k++) { double u = c[(k + r) % 12] - mc, v = p[k] - mp; s += u * v; a += u * u; b += v * v; } return s / std::sqrt(a * b + 1e-12);
    };
    double best = -2, second = -2; Key key;
    for (int m = 0; m < 2; m++) for (int r = 0; r < 12; r++) {
        double v = corr(m ? min : maj, r); if (v > best) { second = best; best = v; key.number = m ? camMin[r] : camMaj[r]; key.minor = m; } else second = std::max(second, v);
    }
    key.confidence = (float)clamp((best - 0.35) * 1.1 * clamp((best - second) / 0.06, 0.35, 1.0), 0.0, 1.0);
    return key;
}

}  // namespace

// MARK: - Assemblage

struct Analyzer::Impl {
    double rate; int channels; const VoiceNet* voice; std::function<void()> rest;
    Resampler rs; std::vector<float> mono, tmp;
    // Sonie BS.1770 sur le signal d'origine.
    Biquad pre[2], rlb[2]; double acc = 0; int count = 0, block; std::vector<double> blocks; long total = 0; bool tooLong = false;

    Impl(double r, int c, const VoiceNet* v) : rate(r), channels(c), voice(v), rs(r, kRate), block((int)std::lround(r / 10)) {
        for (int i = 0; i < 2; i++) { pre[i].highShelf(r, 1681, 4.0); rlb[i].highPass(r, 38.1, 0.5); }
    }
    void push(const float* x, int n) {
        total += n; if (total > kMaxSeconds * rate) { tooLong = true; }
        tmp.resize(n);
        for (int i = 0; i < n; i++) {
            float l = x[i * channels], r = channels > 1 ? x[i * channels + 1] : l; tmp[i] = 0.5f * (l + r);
            float a = rlb[0].run(pre[0].run(l)), b = rlb[1].run(pre[1].run(r)); acc += (double)a * a + (double)b * b;
            if (++count == block) { blocks.push_back(acc / block); acc = 0; count = 0; }
        }
        if (!tooLong) rs.push(tmp.data(), n, [&](float v) { mono.push_back(v); });
    }
    Analysis finish();
};

Analyzer::Analyzer(double r, int c, const VoiceNet* v) : p_(new Impl(r, c, v)) {}
Analyzer::~Analyzer() = default;
void Analyzer::push(const float* x, int n) { p_->push(x, n); }
Analysis Analyzer::finish() { return p_->finish(); }
void Analyzer::rest(std::function<void()> f) { p_->rest = std::move(f); }

static double integrated(const std::vector<double>& b) {
    std::vector<double> z; for (size_t i = 0; i + 4 <= b.size(); i++) z.push_back((b[i] + b[i + 1] + b[i + 2] + b[i + 3]) / 4);
    auto lufs = [](double p) { return -0.691 + 10 * std::log10(p + 1e-12); };
    auto mean = [&](double gate) { double s = 0; int n = 0; for (double v : z) if (lufs(v) > gate) { s += v; n++; } return n ? s / n : 0; };
    double m = mean(-70); return m > 0 ? lufs(mean(lufs(m) - 10)) : -70;
}

Analysis Analyzer::Impl::finish() {
    Analysis a; a.duration = total / rate; a.loudness = integrated(blocks);
    int steps = std::max(1, (int)std::ceil(a.duration / kStep));
    a.loud.assign(steps, -70); for (int i = 0; i < steps; i++) { double s = 0; int n = 0; for (int k = i * 5; k < (i + 1) * 5 && k < (int)blocks.size(); k++) { s += blocks[k]; n++; } if (n) a.loud[i] = (float)std::max(-70.0, -0.691 + 10 * std::log10(s / n + 1e-12)); }
    // Premier et dernier son : 38 dB sous la sonie, jamais plus haut que -50.
    double gate = std::max(-60.0, std::min(-46.0, a.loudness - 34)); a.start = 0; a.end = a.duration;
    auto level = [&](size_t i) { return -0.691 + 10 * std::log10(blocks[i] + 1e-12); };
    for (size_t i = 0; i < blocks.size(); i++) if (level(i) > gate) { a.start = i * 0.1; break; }
    for (size_t i = blocks.size(); i-- > 0;) if (level(i) > gate) { a.end = std::min(a.duration, (i + 1) * 0.1); break; }
    if (tooLong || a.end - a.start < 5) { a.start = 0; a.end = a.duration; return a; }
    rs.finish([&](float v) { mono.push_back(v); });

    Frames f = frames(mono);
    auto curve = [&](const std::vector<float>& p) { std::vector<float> c(steps, -70); for (int i = 0; i < steps; i++) { double s = 0; int n = 0; for (int k = i * 50; k < (i + 1) * 50 && k < f.n; k++) { s += p[k]; n++; } if (n) c[i] = std::max(-70.0f, dB(s / n)); } return c; };
    a.bass = curve(f.pBass); a.mid = curve(f.pMid); a.high = curve(f.pHigh);
    a.attack.assign(steps, 0); for (int i = 0; i < steps; i++) { double s = 0; int n = 0; for (int k = i * 50; k < (i + 1) * 50 && k < f.n; k++) { s += f.flux[k]; n++; } if (n) a.attack[i] = (float)(s / n); }
    if (voice) { a.voice = voice->curve(mono, steps, rest); a.voiceKnown = true; } else a.voice.assign(steps, 0);

    Grid g = track(f, a.start, a.end); a.beats = g.beats; a.bpm = g.bpm; a.tempoConfidence = g.confidence; a.steady = g.steady;
    a.key = keyOf(f, a.start, a.end);
    double third = std::min(45.0, (a.end - a.start) / 3); a.introKey = keyOf(f, a.start, a.start + third); a.outroKey = keyOf(f, a.end - third, a.end);

    // Mesure et ruptures lues sur une suite de temps.
    struct Bars { int meter = 4, downbeat = 0; float confidence = 0; double strength = 0, attack = 0; std::vector<float> peak, novelty; };
    auto barsOf = [&](const std::vector<double>& beats) {
        Bars o; const int B = (int)beats.size();
        // Par temps : attaque des graves, changement d'accord, timbre.
        auto low = normalized(f.low, 80), all = normalized(f.flux, 80);
        std::vector<float> kick(B), snare(B), chord(B, 0); auto& novelty = o.novelty; novelty.assign(B, 0); std::vector<std::array<float, kBands>> tim(B); std::vector<std::array<float, 12>> chr(B);
        for (int i = 0; i < B; i++) {
            int c = (int)std::lround(beats[i] * kFps), e = i + 1 < B ? (int)std::lround(beats[i + 1] * kFps) : c + 50; float k = 0, s = 0;
            for (int j = c - 3; j <= c + 4; j++) if (j >= 0 && j < f.n) { k = std::max(k, low[j]); s = std::max(s, all[j]); }
            kick[i] = std::min(3.0f, k); snare[i] = std::min(3.0f, s);
            tim[i].fill(0); int n = 0; for (int j = std::max(0, c); j < std::min(e, f.n); j++) { for (int b = 0; b < kBands; b++) tim[i][b] += f.bands[(size_t)j * kBands + b]; n++; } if (n) for (auto& v : tim[i]) v /= n;
            chr[i].fill(0); n = 0; for (int j = std::max(0, (int)std::ceil(beats[i] * 4)); j <= std::min((int)f.chroma.size() - 1, (int)((e / kFps) * 4)); j++) { for (int b = 0; b < 12; b++) chr[i][b] += f.chroma[j][b] + f.chromaBass[j][b]; n++; }
        }
        auto cosd = [](const float* x, const float* y, int n) { double s = 0, p = 0, q = 0; for (int i = 0; i < n; i++) { s += x[i] * y[i]; p += x[i] * x[i]; q += y[i] * y[i]; } return p > 0 && q > 0 ? 1 - s / std::sqrt(p * q) : 0; };
        for (int i = 2; i + 2 < B; i++) {
            std::array<float, 12> p{}, q{}; for (int b = 0; b < 12; b++) { p[b] = chr[i - 2][b] + chr[i - 1][b]; q[b] = chr[i][b] + chr[i + 1][b]; } chord[i] = (float)cosd(p.data(), q.data(), 12);
        }
        for (float v : snare) o.attack += v / B;
        // Ruptures de timbre et d'accompagnement : 16 temps avant contre 16 temps après.
        for (int i = 8; i + 8 < B; i++) {
            std::array<float, kBands> p{}, q{}; int R = std::min({16, i, B - i}); for (int k = 1; k <= R; k++) for (int b = 0; b < kBands; b++) { p[b] += tim[i - k][b] / R; q[b] += tim[i + k - 1][b] / R; }
            double d = 0; for (int b = 0; b < kBands; b++) d += (p[b] - q[b]) * (p[b] - q[b]); novelty[i] = (float)(std::sqrt(d / kBands) * R / 16);  // près des bords, peu de recul : moins de poids
        }
        auto unit = [](std::vector<float> v) { double m = 0; for (float x : v) m += x; m /= v.size(); double s = 0; for (float x : v) s += (x - m) * (x - m); s = std::sqrt(s / v.size()) + 1e-9; for (auto& x : v) x = (float)((x - m) / s); return v; };
        auto K = unit(kick), S = unit(snare), C = unit(chord);
        auto& peak = o.peak; peak.assign(B, 0); for (int i = 1; i + 1 < B; i++) if (novelty[i] >= novelty[i - 1] && novelty[i] > novelty[i + 1]) { bool top = true; for (int k = -6; k <= 6; k++) if (i + k >= 0 && i + k < B && novelty[i + k] > novelty[i]) top = false; if (top) peak[i] = novelty[i]; }
        auto N = unit(peak);
        auto phaseScore = [&](int meter, int ph) { double s = 0; int n = 0; for (int i = ph; i < B; i += meter) { s += 0.5 * K[i] + 1.0 * C[i] + 0.9 * N[i] + 0.15 * S[i]; if (meter == 4 && i + 2 < B) s -= 0.0 * S[i + 1]; n++; } return n ? s / n : 0; };
        double best = -9, second = -9, four_[4]; for (int ph = 0; ph < 4; ph++) { four_[ph] = phaseScore(4, ph); if (four_[ph] > best) { best = four_[ph]; o.downbeat = ph; } }
        const double odd = std::max(four_[(o.downbeat + 1) % 4], four_[(o.downbeat + 3) % 4]), half = four_[(o.downbeat + 2) % 4];
        double t3 = -9; int p3 = 0; for (int ph = 0; ph < 3; ph++) { double v = phaseScore(3, ph); if (v > t3) { t3 = v; p3 = ph; } }
        if (t3 > best * 1.2 + 0.02) { o.meter = 3; o.downbeat = p3; second = best; best = t3; o.confidence = (float)clamp((best - second) / 0.55, 0.0, 1.0); }
        // Se tromper d'une demi-mesure (trap lue à la moitié du tempo) est bénin ; d'un temps, non.
        else o.confidence = (float)(clamp((best - odd) / 0.55, 0.0, 1.0) * (0.55 + 0.45 * clamp((best - half) / 0.55, 0.0, 1.0)));
        o.strength = best; return o;
    };
    int B = (int)a.beats.size();
    if (B > 24) {
        Bars m = barsOf(a.beats);
        // Grosses caisses à contretemps (trap) : la grille peut tomber pile entre les temps, et le « 1 » n'y ressort pas. S'il devient plus fort
        // une demi-période plus loin, sur des attaques au moins aussi marquées, c'est là que sont les temps.
        if (a.steady) {
            std::vector<double> between; for (int i = 0; i + 1 < B; i++) between.push_back((a.beats[i] + a.beats[i + 1]) / 2);
            const double step = a.beats[1] - a.beats[0]; if (between[0] - step > a.start - 0.03) between.insert(between.begin(), between[0] - step);
            if (between.back() + step < a.end + 0.02) between.push_back(between.back() + step);
            Bars n = barsOf(between); if (n.meter == m.meter && n.confidence >= m.confidence && n.strength > 1.25 * m.strength && n.attack > 0.98 * m.attack) { m = std::move(n); a.beats = std::move(between); B = (int)a.beats.size(); }
        }
        // Boom bap lu au double (croches aussi fortes que les temps) : un temps sur deux donne un « 1 » bien plus net. La drum and bass, elle, garde le sien.
        if (a.steady && a.bpm > 150) {
            for (int k : {0, 1}) {
                std::vector<double> z; for (int i = k; i < B; i += 2) z.push_back(a.beats[i]);
                Bars n = barsOf(z); if (n.meter == 4 && n.confidence >= m.confidence && n.strength > 1.65 * m.strength) { m = std::move(n); a.beats = std::move(z); B = (int)a.beats.size(); a.bpm /= 2; break; }
            }
        }
        a.meter = m.meter; a.downbeat = m.downbeat; a.downbeatConfidence = m.confidence; const auto &peak = m.peak, &novelty = m.novelty;
        // Phrases de 8 mesures : la position qui tombe le plus souvent sur les ruptures.
        int bars = a.bars(); std::vector<double> ph(8, 0);
        for (int b = 0; b < bars; b++) { int i = a.downbeat + b * a.meter; double v = 0; for (int k = -2; k <= 1; k++) if (i + k >= 0 && i + k < B) v = std::max(v, (double)peak[i + k]); ph[b % 8] += v; }
        std::vector<double> four(4); for (int i = 0; i < 4; i++) four[i] = ph[i] + ph[i + 4];
        int q = (int)(std::max_element(four.begin(), four.end()) - four.begin()); double sum = four[0] + four[1] + four[2] + four[3] + 1e-9;
        a.phraseConfidence = (float)clamp((four[q] / sum - 0.3) / 0.4, 0.0, 1.0); a.phrase = ph[q] >= ph[q + 4] ? q : q + 4;
        double pk = quantile(novelty, 0.95) + 1e-6;
        for (int i = 0; i < B; i++) if (peak[i] > 0.35 * pk) { int bar = (int)std::lround((double)(i - a.downbeat) / a.meter); double t = a.barStart(bar); if (t >= 0 && (a.sections.empty() || t - a.sections.back().time > 1)) a.sections.push_back({t, (float)std::min(1.0, peak[i] / pk)}); }
    }

    // MARK: Fin et début
    int e1 = clamp((int)(a.end / kStep), 1, steps); auto ref = quantile(std::vector<float>(a.loud.begin() + (int)(a.start / kStep), a.loud.begin() + e1), 0.6);
    {
        // Fondu : baisse régulière d'au moins 9 dB sur 4 s ou plus, jusqu'au bout.
        int i = e1 - 1; auto sm = [&](int k) { double s = 0; int n = 0; for (int j = k - 1; j <= k + 1; j++) if (j >= 0 && j < steps) { s += a.loud[j]; n++; } return s / n; };
        int k = i - 1; while (k > 2 && sm(k - 2) > sm(k) + 0.15 && (i - k) * kStep < 40) k--;
        double fall = sm(std::max(0, k)) - a.loud[i], len = (i - k) * kStep;
        double lastLoud = a.start; for (int j = 0; j < e1; j++) if (a.loud[j] > ref - 8) lastLoud = (j + 1) * kStep;
        double tail = a.end - lastLoud;
        if (len >= 4 && fall >= 9 && sm(std::max(0, k)) > ref - 14) { a.ending = Ending::fade; a.endingStart = k * kStep; a.endingConfidence = (float)clamp(fall / 24 + len / 30, 0.3, 1.0); }
        else if (tail < 1.2) { a.ending = Ending::cut; a.endingStart = std::min(a.end, lastLoud); a.endingConfidence = 0.8f; }
        else { a.ending = Ending::tail; a.endingStart = lastLoud; a.endingConfidence = (float)clamp(1 - tail / 40, 0.3, 0.9); }
        if (a.duration - a.end > 3) a.ending = a.ending == Ending::fade ? Ending::fade : Ending::silence;
    }
    {
        int s0 = (int)(a.start / kStep); double head = 0; int n = 0; for (int j = s0; j < std::min(steps, s0 + 6); j++) { head += a.loud[j]; n++; } head /= std::max(1, n);
        double v = 0; for (int j = s0; j < std::min(steps, s0 + 6); j++) v = std::max(v, (double)a.voice[j]);
        a.opening = a.voiceKnown && v > 0.5 ? Opening::voice : head > ref - 7 ? Opening::beat : Opening::ambient;
    }
    return a;
}

}  // namespace automix

// MARK: - Enregistrement

#include "json.hpp"

namespace automix {

static const char* const kEndings[] = {"unknown", "fade", "cut", "tail", "silence"};
static const char* const kOpenings[] = {"unknown", "beat", "ambient", "voice"};
const char* name(Ending e) { return kEndings[(int)e]; }
const char* name(Opening o) { return kOpenings[(int)o]; }

static void write(JsonWriter& w, const char* k, const Key& v) { w.open(k).num("number", v.number, 0).flag("minor", v.minor).num("confidence", v.confidence, 2).close(); }
static Key readKey(const Json& j) { Key k; k.number = (int)j["number"].num(); if (k.number < 0 || k.number > 12) k.number = 0; k.minor = j["minor"].flag(); k.confidence = (float)j["confidence"].num(); return k; }

std::string Analysis::json() const {
    JsonWriter w; w.open();
    w.num("version", version, 0).num("duration", duration).num("start", start, 2).num("end", end, 2).num("loudness", loudness, 2);
    w.num("bpm", bpm).num("tempoConfidence", tempoConfidence, 2).flag("steady", steady).num("meter", meter, 0).num("downbeat", downbeat, 0).num("downbeatConfidence", downbeatConfidence, 2);
    w.num("phrase", phrase, 0).num("phraseConfidence", phraseConfidence, 2).nums("beats", beats, 4);
    w.nums("loud", loud, 1).nums("bass", bass, 1).nums("mid", mid, 1).nums("high", high, 1).nums("attack", attack, 2).flag("voiceKnown", voiceKnown).nums("voice", voice, 2);
    w.openArray("sections"); for (auto& s : sections) w.open().num("time", s.time).num("strength", s.strength, 2).close(); w.closeArray();
    w.str("ending", name(ending)).num("endingStart", endingStart, 2).num("endingConfidence", endingConfidence, 2).str("opening", name(opening));
    write(w, "key", key); write(w, "introKey", introKey); write(w, "outroKey", outroKey);
    return w.close().out;
}

bool Analysis::parse(const std::string& t, Analysis& a) {
    Json j; if (!Json::parse(t, j) || j.type != Json::object) return false;
    a = Analysis(); a.version = (int)j["version"].num(); a.duration = j["duration"].num(); a.start = j["start"].num(); a.end = j["end"].num(a.duration); a.loudness = j["loudness"].num(-14);
    a.bpm = j["bpm"].num(); a.tempoConfidence = (float)j["tempoConfidence"].num(); a.steady = j["steady"].flag(); a.meter = std::max(1, (int)j["meter"].num(4)); a.downbeat = std::max(0, (int)j["downbeat"].num()); a.downbeatConfidence = (float)j["downbeatConfidence"].num();
    a.phrase = (int)j["phrase"].num(); a.phraseConfidence = (float)j["phraseConfidence"].num(); a.beats = j["beats"].nums<double>();
    a.loud = j["loud"].nums<float>(); a.bass = j["bass"].nums<float>(); a.mid = j["mid"].nums<float>(); a.high = j["high"].nums<float>(); a.attack = j["attack"].nums<float>(); a.voiceKnown = j["voiceKnown"].flag(); a.voice = j["voice"].nums<float>();
    for (auto& s : j["sections"].a) a.sections.push_back({s["time"].num(), (float)s["strength"].num()});
    auto find = [](const std::string& v, const char* const* l, int n) { for (int i = 0; i < n; i++) if (v == l[i]) return i; return 0; };
    a.ending = (Ending)find(j["ending"].str(), kEndings, 5); a.endingStart = j["endingStart"].num(a.end); a.endingConfidence = (float)j["endingConfidence"].num(); a.opening = (Opening)find(j["opening"].str(), kOpenings, 4);
    a.key = readKey(j["key"]); a.introKey = readKey(j["introKey"]); a.outroKey = readKey(j["outroKey"]);
    // Une grille désordonnée ferait diverger le calage.
    for (size_t i = 1; i < a.beats.size(); i++) if (!(a.beats[i] > a.beats[i - 1])) { a.beats.clear(); a.bpm = 0; a.tempoConfidence = 0; break; }
    return a.duration > 0 && a.end > a.start && a.end <= a.duration + 1;
}

}  // namespace automix
