#include "render.hpp"
#include "signalsmith-stretch.h"

namespace automix {
namespace {
constexpr double kLowHz = 220, kMidHz = 1100, kMidQ = 0.55, kHighHz = 4200;
inline int16_t pack(float x) { return (int16_t)std::lrintf(clamp(x * 0.5f, -1.0f, 0.9999f) * 32767); }

struct Echo {  // ping-pong, assombri à chaque retour
    std::vector<float> d[2]; size_t pos = 0; Biquad hp[2], lp[2]; float feedback = 0.45f;
    Echo(double sec, double sr) { size_t n = std::max<size_t>(16, (size_t)(sec * sr)); for (int c = 0; c < 2; c++) { d[c].assign(n, 0); hp[c].highPass(sr, 260); lp[c].lowPass(sr, 3800); } }
    void run(float l, float r, float& ol, float& orr) { float a = d[0][pos], b = d[1][pos]; ol += a; orr += b; float x = 0.5f * (l + r); d[0][pos] = lp[0].run(hp[0].run(x + b * feedback)); d[1][pos] = lp[1].run(hp[1].run(a)) ; pos = pos + 1 == d[0].size() ? 0 : pos + 1; }
};

struct Reverb {  // réseau de 8 retards
    std::vector<float> d[8]; size_t p[8]{}; float g[8], s[8]{}; Biquad hp;
    Reverb(double sr, double decay) { static const int n[8] = {1117, 1327, 1523, 1733, 1949, 2203, 2503, 2797}; for (int i = 0; i < 8; i++) { size_t m = (size_t)(n[i] * sr / 44100); d[i].assign(m, 0); g[i] = (float)std::pow(10, -3.0 * m / sr / decay); } hp.highPass(sr, 220); }
    void run(float x, float& l, float& r) {
        float o[8], sum = 0; x = hp.run(x); for (int i = 0; i < 8; i++) { s[i] += 0.55f * (d[i][p[i]] * g[i] - s[i]); o[i] = s[i]; sum += o[i]; } sum *= 0.25f;
        for (int i = 0; i < 8; i++) { d[i][p[i]] = o[i] - sum + (i & 1 ? -x : x) * 0.35f; p[i] = p[i] + 1 == d[i].size() ? 0 : p[i] + 1; }
        l += (o[0] + o[2] + o[4] + o[6]) * 0.9f; r += (o[1] + o[3] + o[5] + o[7]) * 0.9f;
    }
};

struct Tail { bool on; double seconds; };
}  // namespace

Automation::Automation(const Plan& p, double from, double to) : from_(from) {
    size_t n = (size_t)std::max(2.0, std::ceil((to - from) / kGrid) + 2); neutral_[aHighPass] = 20; neutral_[aEcho] = neutral_[aReverb] = kMute;
    for (int k = 0; k < kParams; k++) { if (p.lanes[k].points.empty()) continue; tables_[k].resize(n); for (size_t i = 0; i < n; i++) tables_[k][i] = p.lanes[k].at(from + i * kGrid); }
}

namespace {
struct Seg { double t0, t1, a0, a1; bool jump; };

/// L'étirement ramollit la batterie : chaque coup s'étale sur les 100 ms de sa fenêtre. Autour de chaque attaque on remet le son
/// d'origine, à sa vitesse, posé à l'instant exact du coup, et seulement dans la bande où il frappe : une basse tenue sous un
/// charley n'est pas touchée. `src` : ce que l'étireur a lu ; `segs` : trajet du rendu dans `src`.
template <class Stop> void sharpen(const std::vector<float> (&src)[2], const std::vector<Seg>& segs, std::vector<float> (&x)[2], long n, double sr, const Stop& stopped) {
    constexpr int kHop = 64, kSides = 9; const long len = (long)src[0].size(), H = len / kHop; if (H < 4 * kSides) return;
    // Énergie cumulée par bande : grave, milieu, aigu.
    std::vector<double> sum[3]; for (auto& v : sum) v.assign(H + 1, 0);
    { Biquad lp, hp; lp.lowPass(sr, 160); hp.highPass(sr, 2500); for (long h = 0; h < H; h++) { double e[3]{}; for (int j = 0; j < kHop; j++) { const float m = 0.5f * (src[0][h * kHop + j] + src[1][h * kHop + j]), l = lp.run(m), t = hp.run(m), c = m - l - t; e[0] += l * l; e[1] += c * c; e[2] += t * t; } for (int z = 0; z < 3; z++) sum[z][h + 1] = sum[z][h] + e[z]; } }
    std::vector<float> rise[3], top(H, 0); for (int z = 0; z < 3; z++) { rise[z].assign(H, 0); const double mean = sum[z][H] / H * kSides + 1e-9; for (long h = kSides; h + kSides < H; h++) { const double after = sum[z][h + kSides] - sum[z][h], before = sum[z][h] - sum[z][h - kSides]; if (after < 0.4 * mean) continue; rise[z][h] = (float)(10 * std::log10((after + 0.003 * mean) / (before + 0.003 * mean))); top[h] = std::max(top[h], rise[z][h]); } }
    struct Hit { long at; int cut; }; std::vector<Hit> hits; const int apart = (int)(0.045 * sr / kHop);
    for (long h = kSides; h + kSides < H; h++) {
        if (top[h] < 5) continue; bool best = true; for (long j = std::max(0L, h - apart); j <= std::min(H - 1, h + apart) && best; j++) best = j < h ? top[j] < top[h] : top[j] <= top[h]; if (!best) continue;
        float low = 0, mid = 0; for (long j = h - 4; j <= h + 4; j++) { low = std::max(low, rise[0][j]); mid = std::max(mid, rise[1][j]); }
        hits.push_back({h * kHop, low >= 5 ? 0 : mid >= 5 ? 200 : 2000});
    }
    // Instant de chaque coup dans le rendu.
    struct Mark { double t; long at; int cut; bool on; }; std::vector<Mark> marks; { size_t s = 0; for (auto& h : hits) { while (s < segs.size() && h.at >= segs[s].a1) s++; if (s == segs.size()) break; auto& g = segs[s]; if (h.at < g.a0 || g.a1 <= g.a0) continue; const double v = (g.a1 - g.a0) / (g.t1 - g.t0); marks.push_back({g.t0 + (h.at - g.a0) / v, h.at, h.cut, std::fabs(v - 1) > 0.012}); } }
    const long in = (long)(0.006 * sr), out = (long)(0.022 * sr); double busy = 0;
    for (size_t k = 0; k < marks.size(); k++) {
        if (stopped()) return; const auto& m = marks[k]; if (!m.on) continue;
        const long t = std::lround(m.t); const double room = k + 1 < marks.size() ? marks[k + 1].t - m.t : 1e9;
        // Là où les deux sons se ressemblent le plus, le passage de l'un à l'autre ne s'entend pas.
        auto alike = [&](long o, long w) { double ab = 0, aa = 1e-9, bb = 1e-9; for (long j = o; j < o + w; j += 4) { const long p = t + j, q = m.at + j; if (p < 0 || q < 0 || p >= n || q >= len) return -1.0; const double a = x[0][p] + x[1][p], b = src[0][q] + src[1][q]; ab += a * b; aa += a * a; bb += b * b; } return ab / std::sqrt(aa * bb); };
        auto find = [&](double lo, double hi, long w, double aim) { long best = std::lround(aim * sr); double bv = -9; for (double o = lo; o <= hi + 1e-9; o += 0.0015) { const long i = std::lround(o * sr); const double v = alike(i, w) - 4 * std::fabs(o - aim); if (v > bv) { bv = v; best = i; } } return best; };
        const double last = clamp(room / sr - 0.034, 0.02, 0.075); long a = find(-0.024, -0.009, in, -0.018), b = find(std::min(0.036, last), last, out, last);
        a = std::max(a, (long)std::ceil(busy - m.t)); if (a > -(long)(0.002 * sr) - in || b + out <= 0) a = std::min(a, -(long)(0.002 * sr) - in);
        const long size = b + out - a; Biquad hp[2]; if (m.cut) for (auto& f : hp) f.highPass(sr, m.cut);
        for (int c = 0; c < 2; c++) for (long j = 0; j < size; j++) {
            const long p = t + a + j, q = m.at + a + j; if (p < 0 || p >= n || q < 0 || q >= len) continue;
            const double w = j < in ? smoothstep((j + 0.5) / in) : j > size - out ? smoothstep((size - j - 0.5) / out) : 1; float e = (float)(w * (src[c][q] - x[c][p])); if (m.cut) e = hp[c].run(e); x[c][p] += e;
        }
        busy = m.t + b + out;
    }
}

/// Lit `sample` en suivant un trajet donné en échantillons, sans changer la hauteur : `n` échantillons dans `x`. Les premiers sont
/// identiques à la source. `extra` : échantillons lus après la fin du trajet. Faux si abandonné.
template <class Sample, class Stop> bool follow(std::vector<Seg> segs, const Sample& sample, long n, double sr, bool close, bool crisp, double extra, std::vector<float> (&x)[2], const Stop& stopped) {
    for (auto& v : x) v.assign(n, 0);
    auto sinc = [&](double pos, int c) { long i = (long)std::floor(pos); double f = pos - i; if (f < 1e-7) return sample(i, c); if (f > 1 - 1e-7) return sample(i + 1, c); double s = 0, k = std::sin(kPi * f) / kPi; for (int j = -11; j <= 12; j++) { double d = f - j, w = 0.5 + 0.5 * std::cos(kPi * d / 12.5); s += sample(i + j, c) * (j & 1 ? -k : k) / d * w; } return (float)s; };
    auto where = [&](size_t& i, double t) { while (i + 1 < segs.size() && t >= segs[i].t1) i++; while (i > 0 && t < segs[i].t0) i--; auto& s = segs[i]; return s.a0 + (s.a1 - s.a0) * (t - s.t0) / (s.t1 - s.t0); };
    double worst = 0; for (auto& s : segs) worst = std::max(worst, std::fabs((s.a1 - s.a0) / (s.t1 - s.t0) - 1));
    if (worst < 1e-6 || (worst <= 0.0055 && close)) {
        // Vitesse (presque) d'origine : simple lecture, 9 centièmes de demi-ton d'écart au plus.
        size_t s = 0; const int fade = (int)(0.014 * sr); double cut = -1e18, old = 0;  // dernier raccord : le fondu peut dépasser le morceau qui le suit
        size_t last = 0;
        for (long i = 0; i < n; i++) {
            if ((i & 65535) == 0 && stopped()) return false;
            double p = where(s, (double)i); x[0][i] = sinc(p, 0); x[1][i] = sinc(p, 1);
            for (; last < s;) if (segs[++last].jump) { cut = segs[last].t0; old = segs[last - 1].a1; }
            if (i - cut < fade) { double g = smoothstep((i - cut) / fade), q = old + (i - cut); for (int c = 0; c < 2; c++) x[c][i] = (float)(x[c][i] * g + sinc(q, c) * (1 - g)); }
        }
    } else {
        // Étirement sans changer la hauteur. Les boucles sont dépliées avant : l'étireur ne voit qu'un signal continu.
        std::vector<float> flat[2]; std::vector<Seg> line; double u = 0; const long pre = (long)(0.4 * sr); const int fade = (int)(0.014 * sr);
        double run0 = segs[0].a0 - pre; for (auto& v : flat) v.reserve((size_t)(n * 1.1 + 2 * pre));
        long since = fade, from = 0;  // échantillons depuis le dernier raccord, et suite de ce qu'il quitte : le fondu peut dépasser le morceau
        auto copy = [&](double a0, double a1, bool jump, double old) {
            if (jump) { since = 0; from = std::lround(old); }
            for (long i = std::lround(a0), i1 = std::lround(a1); i < i1; i++, since++) { const double g = since < fade ? smoothstep((double)since / fade) : 1; for (int c = 0; c < 2; c++) flat[c].push_back((float)(sample(i, c) * g + (g < 1 ? sample(from + since, c) * (1 - g) : 0))); }
        };
        copy(run0, segs[0].a0, false, 0); u = (double)flat[0].size();
        for (size_t i = 0; i < segs.size(); i++) { bool j = segs[i].jump && i > 0; double before = (double)flat[0].size(); copy(segs[i].a0, segs[i].a1, j, i ? segs[i - 1].a1 : 0); line.push_back({segs[i].t0, segs[i].t1, i ? line.back().a1 : u, before + (segs[i].a1 - segs[i].a0), false}); (void)before; }
        { double end = segs.back().a1; copy(end, end + extra, false, 0); }
        signalsmith::stretch::SignalsmithStretch<float> st(1); st.presetDefault(2, (float)sr); const int in = st.inputLatency(), outLat = st.outputLatency();
        segs = line; size_t s = 0; auto pos = [&](double t) { if (t < 0) return segs[0].a0 + t; return where(s, t); };
        const long roll = std::min<long>(pre - 64, (long)(0.2 * sr)); const long len = (long)flat[0].size(); std::vector<float> ib[2], ob[2]; const int block = 512; for (int c = 0; c < 2; c++) { ib[c].assign(block * 3 + 64, 0); ob[c].assign(block, 0); }
        long at = (long)std::lround(pos((double)-roll)) + in; { long from = std::max(0L, at - 2L * (in + outLat)); int m = (int)(at - from); float* q[2] = {flat[0].data() + from, flat[1].data() + from}; st.seek(q, m, 1.0); }
        for (long t = -roll; t < n + outLat; t += block) {
            if (stopped()) return false;
            long next = std::lround(pos((double)(t + block))) + in; int m = clamp((int)(next - at), 0, block * 3); for (int c = 0; c < 2; c++) for (int i = 0; i < m; i++) { long k = at + i; ib[c][i] = k >= 0 && k < len ? flat[c][k] : 0; }
            at += m; float* a[2] = {ib[0].data(), ib[1].data()}; float* b[2] = {ob[0].data(), ob[1].data()}; st.process(a, m, b, block);
            for (int i = 0; i < block; i++) { long o = t + i - outLat; if (o >= 0 && o < n) { x[0][o] = ob[0][i]; x[1][o] = ob[1][i]; } }
        }
        if (crisp) { sharpen(flat, segs, x, n, sr, stopped); if (stopped()) return false; }
        // Jonction : le vrai signal, puis l'étiré, en 40 ms (ils disent la même chose au même moment).
        const long join = (long)(0.04 * sr); for (long i = 0; i < join && i < n; i++) { float g = (float)smoothstep((double)i / join); for (int c = 0; c < 2; c++) { size_t k = (size_t)(segs[0].a0 + i); float raw = k < flat[c].size() ? flat[c][k] : 0; x[c][i] = raw + g * (x[c][i] - raw); } }
    }
    return true;
}

/// Rendu fini, à la cadence du lecteur.
void store(Stem& st, std::vector<float> (&x)[2], long n, double sr, double rateOut) {
    st.rate = rateOut;
    if (std::fabs(rateOut - sr) < 0.5) { st.frames = n; st.data.resize((size_t)n * 2); for (long i = 0; i < n; i++) { st.data[i * 2] = pack(x[0][i]); st.data[i * 2 + 1] = pack(x[1][i]); } }
    else { std::vector<float> y[2]; for (int c = 0; c < 2; c++) { Resampler r(sr, rateOut); r.push(x[c].data(), (int)n, [&](float v) { y[c].push_back(v); }); r.finish([&](float v) { y[c].push_back(v); }); } st.frames = (long)std::min(y[0].size(), y[1].size()); st.data.resize((size_t)st.frames * 2); for (long i = 0; i < st.frames; i++) { st.data[i * 2] = pack(y[0][i]); st.data[i * 2 + 1] = pack(y[1][i]); } }
}
}  // namespace

std::shared_ptr<Stem> Stem::render(const Plan& plan, const float* pcm, long frames, double origin, double rateIn, double rateOut, const std::atomic<int32_t>* cancelled) {
    if (!plan.mixes() || plan.map.size() < 2 || frames <= 0 || rateIn < 8000 || rateOut < 8000) return nullptr;
    const double sr = rateIn; auto stopped = [&] { return cancelled && cancelled->load(std::memory_order_relaxed); };
    const bool echo = plan.technique == Technique::echoOut || !plan.lanes[aEcho].points.empty(), reverb = plan.technique == Technique::reverbOut || !plan.lanes[aReverb].points.empty(); const double tail = echo || plan.technique != Technique::reverbOut && reverb ? 3.2 : reverb ? 1.5 : 0;
    const double total = plan.lead + plan.length + tail; const long n = (long)std::ceil(total * sr); if (n <= 0 || total > 120) return nullptr;
    std::vector<float> x[2]; auto sample = [&](long i, int c) { return i >= 0 && i < frames ? pcm[i * 2 + c] : 0.0f; };
    // Trajet en échantillons, ramené à une position entière au départ : la jonction avec la lecture normale est exacte.
    const double shift = std::round((plan.map[0].a - origin) * sr) - (plan.map[0].a - origin) * sr; std::vector<Seg> segs;
    for (size_t i = 1; i < plan.map.size(); i++) { auto& p = plan.map[i - 1]; auto& q = plan.map[i]; if (q.t - p.t < 1e-6) continue; segs.push_back({(p.t + plan.lead) * sr, (q.t + plan.lead) * sr, (p.a - origin) * sr + shift, (q.a - origin) * sr + shift, p.jump}); }
    // Le raccord d'une boucle se fait juste avant son premier coup : l'attaque revient entière, et à l'heure.
    { const double w = 0.014 * sr; for (size_t i = 1; i < segs.size(); i++) if (segs[i].jump) { Seg& p = segs[i - 1]; Seg& q = segs[i]; const double lp = p.t1 - p.t0, lq = q.t1 - q.t0, vp = (p.a1 - p.a0) / lp, vq = (q.a1 - q.a0) / lq; if (lp < 3 * w || q.a0 < 2 * w) continue; p.t1 -= w; p.a1 -= w * vp; q.t0 -= w; q.a0 -= w * vq; } }
    if (segs.empty() || !follow(segs, sample, n, sr, plan.beatMatched, true, (tail + 0.5) * sr, x, stopped)) return nullptr;
    if (stopped()) return nullptr;

    // Filtres, volume et effets.
    Automation au(plan, -plan.lead, plan.length + tail); Biquad low[2], mid[2], high[2], hp[2]; std::unique_ptr<Echo> ec(echo ? new Echo(plan.echoTime > 0.05 ? plan.echoTime : 0.35, sr) : nullptr); std::unique_ptr<Reverb> rv(reverb ? new Reverb(sr, 2.2) : nullptr);
    const bool eL = au.used(aLow), eM = au.used(aMid), eH = au.used(aHigh), eP = au.used(aHighPass); const int step = 64; const long last = (long)((plan.lead + plan.length) * sr);
    // D'ordinaire l'écho n'écoute plus après le relais ; une sortie en écho plus tardive se ferme elle-même.
    const bool late = echo && !plan.lanes[aEcho].points.empty() && plan.lanes[aEcho].points.back().v <= kMute + 0.5f;
    float v0 = (float)fromDb(au.at(aVolume, -plan.lead) + au.at(makeUp, -plan.lead));
    for (long i = 0; i < n; i += step) {
        if ((i & 65535) == 0 && stopped()) return nullptr;
        double t = i / sr - plan.lead, t1 = t + step / sr; for (int c = 0; c < 2; c++) { if (eL) low[c].lowShelf(sr, kLowHz, au.at(aLow, t)); if (eM) mid[c].peak(sr, kMidHz, kMidQ, au.at(aMid, t)); if (eH) high[c].highShelf(sr, kHighHz, au.at(aHigh, t)); if (eP) hp[c].highPass(sr, std::max(20.0f, au.at(aHighPass, t))); }
        auto vol = [&](double q) { float d = au.at(aVolume, q); return d <= kMute + 0.5f ? 0.0f : (float)fromDb(d + au.at(makeUp, q)); }; float v1 = vol(t1); auto snd = [&](int k) { float d = au.at(k, t); return d <= kMute + 0.5f ? 0.0f : (float)fromDb(d); }; float se = ec ? snd(aEcho) : 0, sr2 = rv ? snd(aReverb) : 0;
        if (t > plan.swap + 0.03) { sr2 = 0; if (!late) se = 0; }
        for (long j = i; j < std::min(n, i + step); j++) {
            float y[2]; for (int c = 0; c < 2; c++) { float q = x[c][j]; if (eL) q = low[c].run(q); if (eM) q = mid[c].run(q); if (eH) q = high[c].run(q); if (eP) q = hp[c].run(q); y[c] = q; }
            float g = v0 + (v1 - v0) * (float)(j - i) / step, wl = 0, wr = 0; if (!ec && !rv && j >= last) g = 0;
            if (ec) ec->run(y[0] * g * se * 1.6f, y[1] * g * se * 1.6f, wl, wr); if (rv) rv->run(0.5f * (y[0] + y[1]) * g * sr2 * 2.2f, wl, wr);
            x[0][j] = y[0] * g + wl; x[1][j] = y[1] * g + wr;
        }
        v0 = v1;
    }
    // Toujours finir à zéro.
    { long m = std::min<long>(n, (long)((tail > 0 ? 0.8 : 0.01) * sr)); for (long i = 0; i < m; i++) { float g = (float)smoothstep((double)i / m); x[0][n - 1 - i] *= g; x[1][n - 1 - i] *= g; } }

    auto st = std::make_shared<Stem>(); st->lead = plan.lead; store(*st, x, n, sr, rateOut);
    return st;
}

std::shared_ptr<Guard> Guard::make(const Plan& plan, const Stem& stem, const float* pcm, long frames, double origin, double rate, double gainA, double gainB, const std::atomic<int32_t>* cancelled) {
    if (frames <= 0 || !pcm || rate < 8000) return nullptr;
    // La somme, telle qu'elle sortira du téléphone, corrections de sonie comprises.
    auto g = std::make_shared<Guard>(); g->from = -plan.lead; Mixer m(plan, nullptr, rate, gainA, gainB); m.bare(); const double end = std::max({plan.length, stem.end(), plan.head.empty() ? 0 : plan.hand}) + 0.5, start = plan.head.empty() ? 0 : plan.hand, zero = (plan.head.empty() ? plan.bStart : plan.bHand) - start; const float ga = (float)fromDb(gainA), gb = (float)fromDb(gainB);
    const size_t slots = (size_t)std::ceil((end + plan.lead) / kGrid) + 1; std::vector<float> need(slots, 1); const int block = 1024; std::vector<float> x(block * 2); const double ceiling = 0.96;
    for (long i = 0; i / rate < end + plan.lead; i += block) {
        if (cancelled && cancelled->load(std::memory_order_relaxed)) return nullptr;
        const double t = i / rate - plan.lead; const long k0 = std::lround((t + zero - origin) * rate); std::fill(x.begin(), x.end(), 0.f);
        // Le vrai second titre n'entre qu'après sa tête ; avant, c'est elle qui compte.
        for (int j = 0; j < block; j++) if (t + j / rate >= start && k0 + j >= 0 && k0 + j < frames) { x[2 * j] = pcm[(k0 + j) * 2]; x[2 * j + 1] = pcm[(k0 + j) * 2 + 1]; }
        if (t + block / rate > start) m.process(t, &x[0], &x[1], 2, block);
        for (auto& v : x) v *= gb;
        stem.add(t, &x[0], &x[1], 2, block, ga, ga, stem.rate / rate);
        if (stem.head && t < start) { const int n = (int)clamp((start - t) * rate, 0.0, (double)block); if (n > 0) stem.head->add(t, &x[0], &x[1], 2, n, gb, gb, stem.head->rate / rate); }
        for (int j = 0; j < block; j++) { const float p = std::max(std::fabs(x[2 * j]), std::fabs(x[2 * j + 1])); if (p > ceiling) { const size_t s = std::min(slots - 1, (size_t)((i + j) / rate / kGrid)); need[s] = std::min(need[s], (float)(ceiling / p)); } }
    }
    // Tenue sur deux périodes de basse, descente et remontée lentes : le volume bouge, jamais la forme d'onde.
    const int hold = (int)(0.045 / kGrid), soft = (int)(0.030 / kGrid); std::vector<float> low(slots), slow(slots);
    { std::vector<size_t> q; size_t h = 0; for (size_t i = 0; i < slots + hold; i++) { if (i < slots) { while (q.size() > h && need[q.back()] >= need[i]) q.pop_back(); q.push_back(i); } if (i >= (size_t)hold) { const size_t c = i - hold; while (q[h] + hold < c) h++; low[c] = need[q[h]]; } } }
    const float up = (float)(kGrid / 0.30); for (size_t i = 0; i < slots; i++) slow[i] = i ? std::min(low[i], slow[i - 1] + up * (1.02f - slow[i - 1])) : low[i]; for (auto& v : slow) v = std::min(1.f, v);
    g->gain.resize(slots); double sum = 0; int n = 0; size_t a = 0, b = 0; for (size_t i = 0; i < slots; i++) { while (b < slots && b <= i + soft) sum += slow[b++], n++; while (a + soft < i) sum -= slow[a++], n--; g->gain[i] = (float)(sum / n); }
    // Avant le rendu et après le mix, le son est celui des titres : la courbe y rejoint 1.
    const size_t in = std::min(slots / 4, (size_t)(0.08 / kGrid)), out = std::min(slots / 4, (size_t)(0.45 / kGrid)); for (size_t i = 0; i < in; i++) { const float w = (float)smoothstep((double)i / in); g->gain[i] = 1 + w * (g->gain[i] - 1); } for (size_t i = 0; i < out; i++) { const float w = (float)smoothstep((double)i / out); auto& v = g->gain[slots - 1 - i]; v = 1 + w * (v - 1); }
    return g;
}

std::shared_ptr<Stem> Stem::renderHead(const Plan& plan, const float* pcm, long frames, double origin, double rateIn, double rateOut, const std::atomic<int32_t>* cancelled, Far other) {
    if (plan.head.size() < 2 || frames <= 0 || rateIn < 8000 || rateOut < 8000) return nullptr;
    const double sr = rateIn; auto stopped = [&] { return cancelled && cancelled->load(std::memory_order_relaxed); };
    // Rendu à rebours, depuis la fin : c'est là, à vitesse d'origine, que le son doit être identique à celui du lecteur.
    const long K = std::min(frames, (long)std::ceil((plan.bHand + kHold - origin) * sr)); const double tEnd = plan.hand + K / sr + origin - plan.bHand;
    // Un passage emprunté peut venir de plus loin que la suite du titre.
    const long at = std::lround((other.origin - origin) * sr), last = other.pcm ? std::max(frames, at + other.frames) : frames;
    long far = K; for (auto& p : plan.head) far = std::max(far, std::min(last, (long)std::ceil((p.a + 0.6 - origin) * sr))); const long off = far - K; const long n = (long)std::ceil(tEnd * sr);
    if (n <= 0 || tEnd <= plan.hand || tEnd > 90) return nullptr;
    auto sample = [&](long i, int c) { const long k = far - 1 - i, j = k - at; return k >= 0 && k < frames ? pcm[k * 2 + c] : other.pcm && j >= 0 && j < other.frames ? other.pcm[j * 2 + c] : 0.0f; };
    std::vector<Seg> segs; segs.push_back({0, (tEnd - plan.hand) * sr, (double)off, off + (tEnd - plan.hand) * sr, false}); bool jump = false;
    for (size_t i = plan.head.size() - 1; i > 0; i--) { auto p = plan.head[i - 1]; auto& q = plan.head[i]; if (p.t >= plan.hand - 1e-6) continue; if (q.t - p.t < 1e-6) { jump = true; continue; } segs.push_back({(tEnd - q.t) * sr, (tEnd - p.t) * sr, far - (q.a - origin) * sr, far - (p.a - origin) * sr, jump}); jump = false; }
    std::vector<float> x[2]; if (!follow(segs, sample, n, sr, true, false, 0.5 * sr, x, stopped)) return nullptr;
    for (auto& v : x) std::reverse(v.begin(), v.end());
    // Reflux du passage emprunté, avec les filtres du mix : ils sont revenus à plat, et vides, au raccord.
    if (plan.ebbTo > plan.ebbFrom && (plan.ebb[0] < 0 || plan.ebb[1] < 0 || plan.ebb[2] < 0)) {
        const double t0 = tEnd - n / sr, end = plan.ebbTo - 0.005, back = 0.012; const long i0 = std::max(0L, (long)((plan.ebbFrom - t0) * sr)), i1 = std::min(n, (long)((plan.ebbTo - t0) * sr));
        for (auto& v : x) { Biquad f[3]; for (long i = i0; i < i1; i += 16) {
            const double t = t0 + i / sr, u = smoothstep((t - plan.ebbFrom) / (end - back - plan.ebbFrom)) * (1 - smoothstep((t - end + back) / back));
            f[0].lowShelf(sr, kLowHz, plan.ebb[0] * u); f[1].peak(sr, kMidHz, kMidQ, plan.ebb[1] * u); f[2].highShelf(sr, kHighHz, plan.ebb[2] * u);
            for (long j = i; j < std::min(i1, i + 16); j++) v[j] = f[2].run(f[1].run(f[0].run(v[j])));
        } }
    }
    // Mêmes filtres et même volume que ceux du lecteur du second titre (`Mixer`).
    const double t0 = tEnd - n / sr; Automation au(plan, 0, tEnd); Biquad low[2], mid[2], high[2]; const bool eL = au.used(bLow), eM = au.used(bMid), eH = au.used(bHigh); const int step = 64;
    auto vol = [&](double q) { float d = au.at(bVolume, q); return d <= kMute + 0.5f ? 0.0f : (float)fromDb(d + au.at(makeUp, q)); }; float v0 = vol(t0);
    for (long i = 0; i < n; i += step) {
        if ((i & 65535) == 0 && stopped()) return nullptr;
        const double t = t0 + i / sr; const float v1 = vol(t + step / sr); for (int c = 0; c < 2; c++) { if (eL) low[c].lowShelf(sr, kLowHz, au.at(bLow, t)); if (eM) mid[c].peak(sr, kMidHz, kMidQ, au.at(bMid, t)); if (eH) high[c].highShelf(sr, kHighHz, au.at(bHigh, t)); }
        for (long j = i; j < std::min(n, i + step); j++) for (int c = 0; c < 2; c++) { float q = x[c][j]; if (eL) q = low[c].run(q); if (eM) q = mid[c].run(q); if (eH) q = high[c].run(q); x[c][j] = q * (v0 + (v1 - v0) * (float)(j - i) / step); }
        v0 = v1;
    }
    for (long i = 0, m = std::min<long>(n, (long)(0.005 * sr)); i < m; i++) { const float g = (float)smoothstep((double)i / m); for (auto& v : x) { v[i] *= g; v[n - 1 - i] *= g; } }
    auto st = std::make_shared<Stem>(); st->lead = -t0; store(*st, x, n, sr, rateOut); return st;
}

void Stem::add(double t, float* l, float* r, int stride, int n, float g0, float g1, double step) const {
    double p = (t + lead) * rate; if (p >= frames || p + n * step < 0 || (g0 == 0 && g1 == 0)) return;
    const float k = 2.0f / 32767; double near = std::round(p); const float dg = (g1 - g0) / n;
    if (std::fabs(p - near) < 0.02 && step == 1) { long i = (long)near; for (int j = 0; j < n; j++, i++) if (i >= 0 && i < frames) { float g = (g0 + dg * j) * k; l[j * stride] += data[i * 2] * g; r[j * stride] += data[i * 2 + 1] * g; } return; }
    // Décalage fractionnaire : interpolation cubique.
    if (step != 1) { for (int j = 0; j < n; j++) { const double x = p + j * step; const long i = (long)std::floor(x); if (i < 1 || i + 2 >= frames) continue; const float f = (float)(x - i), a = f * (-0.5f + f * (1 - 0.5f * f)), b = 1 + f * f * (-2.5f + 1.5f * f), c = f * (0.5f + f * (2 - 1.5f * f)), d = f * f * (-0.5f + 0.5f * f), g = (g0 + dg * j) * k; const int16_t* q = &data[(size_t)(i - 1) * 2]; l[j * stride] += g * (a * q[0] + b * q[2] + c * q[4] + d * q[6]); r[j * stride] += g * (a * q[1] + b * q[3] + c * q[5] + d * q[7]); } return; }
    long i = (long)std::floor(p); float f = (float)(p - i), a = f * (-0.5f + f * (1 - 0.5f * f)), b = 1 + f * f * (-2.5f + 1.5f * f), c = f * (0.5f + f * (2 - 1.5f * f)), d = f * f * (-0.5f + 0.5f * f);
    for (int j = 0; j < n; j++, i++) if (i >= 1 && i + 2 < frames) { float g = (g0 + dg * j) * k; const int16_t* q = &data[(size_t)(i - 1) * 2]; l[j * stride] += g * (a * q[0] + b * q[2] + c * q[4] + d * q[6]); r[j * stride] += g * (a * q[1] + b * q[3] + c * q[5] + d * q[7]); }
}

Mixer::Mixer(const Plan& p, std::shared_ptr<const Stem> s, double rate, double gainA, double gainB)
    : auto_(p, 0, p.length), stem_(std::move(s)), rate_(rate), end_(std::max(p.length, stem_ ? stem_->end() : 0) + 0.02), length_(p.length), ratio_((float)fromDb(gainA - gainB)) { limiter_.set(rate); limiter_.ceiling = (float)(0.99 / fromDb(std::min(0.0, gainB))); }  // la correction de sonie vient après : c'est le niveau final qui compte

void Mixer::process(double t, float* l, float* r, int stride, int n, double shift, double step, float g0, float g1) {
    if (t >= end_ || t + n / rate_ < 0) return;
    if (std::fabs(t - expected_) > 0.01) { for (int c = 0; c < 2; c++) { low_[c].reset(); mid_[c].reset(); high_[c].reset(); } float d = auto_.at(bVolume, t); volume_ = d <= kMute + 0.5f ? 0 : (float)fromDb(d + auto_.at(makeUp, t)); limiter_.env = carried; carried = 0; }
    expected_ = t + n / rate_; const bool eL = auto_.used(bLow), eM = auto_.used(bMid), eH = auto_.used(bHigh);
    for (int i = 0; i < n; i += 64) {
        int m = std::min(64, n - i); double q = t + i / rate_, q1 = q + m / rate_; float* a = l + i * stride; float* b = r + i * stride;
        for (int c = 0; c < 2; c++) { if (eL) low_[c].lowShelf(rate_, kLowHz, auto_.at(bLow, q)); if (eM) mid_[c].peak(rate_, kMidHz, kMidQ, auto_.at(bMid, q)); if (eH) high_[c].highShelf(rate_, kHighHz, auto_.at(bHigh, q)); }
        float d = auto_.at(bVolume, q1), v1 = d <= kMute + 0.5f ? 0 : (float)fromDb(d + auto_.at(makeUp, q1)), dv = (v1 - volume_) / m;
        for (int j = 0; j < m; j++) { float x = a[j * stride], y = b[j * stride]; if (eL) { x = low_[0].run(x); y = low_[1].run(y); } if (eM) { x = mid_[0].run(x); y = mid_[1].run(y); } if (eH) { x = high_[0].run(x); y = high_[1].run(y); } float g = volume_ + dv * j; a[j * stride] = x * g; b[j * stride] = y * g; }
        volume_ = v1; if (stem_) stem_->add(q + shift, a, b, stride, m, ratio_ * (g0 + (g1 - g0) * i / n), ratio_ * (g0 + (g1 - g0) * (i + m) / n), step);
        if (tail_ && q < tail1_) { auto k = [&](double x) { return (float)clamp((tail1_ - x) / (tail1_ - tail0_), 0.0, 1.0); }; tail_->add(q + shift, a, b, stride, m, k(q), k(q1), step); }
        if (guard) { const float g = guard->at(q), dg = (guard->at(q1) - g) / m; for (int j = 0; j < m; j++) { a[j * stride] *= g + dg * j; b[j * stride] *= g + dg * j; } }
        if (!limit_) continue;
        // Le limiteur se retire en douceur avant la fin du mix.
        float w = (float)clamp((end_ - q) / 0.2, 0.0, 1.0); for (int j = 0; j < m; j++) { float x = a[j * stride], y = b[j * stride], u = x, z = y; limiter_.run(u, z); a[j * stride] = x + w * (u - x); b[j * stride] = y + w * (z - y); }
    }
}

}  // namespace automix
