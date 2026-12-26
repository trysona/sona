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

std::shared_ptr<Stem> Stem::render(const Plan& plan, const float* pcm, long frames, double origin, double rateIn, double rateOut, const std::atomic<int32_t>* cancelled) {
    if (!plan.mixes() || plan.map.size() < 2 || frames <= 0 || rateIn < 8000 || rateOut < 8000) return nullptr;
    const double sr = rateIn; auto stopped = [&] { return cancelled && cancelled->load(std::memory_order_relaxed); };
    const bool echo = plan.technique == Technique::echoOut, reverb = plan.technique == Technique::reverbOut; const double tail = echo ? 2.5 : reverb ? 1.5 : 0;
    const double total = plan.lead + plan.length + tail; const long n = (long)std::ceil(total * sr); if (n <= 0 || total > 120) return nullptr;
    std::vector<float> x[2]; for (auto& v : x) v.assign(n, 0);
    auto sample = [&](long i, int c) { return i >= 0 && i < frames ? pcm[i * 2 + c] : 0.0f; };
    auto sinc = [&](double pos, int c) { long i = (long)std::floor(pos); double f = pos - i; if (f < 1e-7) return sample(i, c); if (f > 1 - 1e-7) return sample(i + 1, c); double s = 0, k = std::sin(kPi * f) / kPi; for (int j = -11; j <= 12; j++) { double d = f - j, w = 0.5 + 0.5 * std::cos(kPi * d / 12.5); s += sample(i + j, c) * (j & 1 ? -k : k) / d * w; } return (float)s; };

    // Trajet en échantillons, ramené à une position entière au départ : la jonction avec la lecture normale est exacte.
    const double shift = std::round((plan.map[0].a - origin) * sr) - (plan.map[0].a - origin) * sr;
    struct Seg { double t0, t1, a0, a1; bool jump; }; std::vector<Seg> segs;
    for (size_t i = 1; i < plan.map.size(); i++) { auto& p = plan.map[i - 1]; auto& q = plan.map[i]; if (q.t - p.t < 1e-6) continue; segs.push_back({(p.t + plan.lead) * sr, (q.t + plan.lead) * sr, (p.a - origin) * sr + shift, (q.a - origin) * sr + shift, p.jump}); }
    if (segs.empty()) return nullptr;
    auto where = [&](size_t& i, double t) { while (i + 1 < segs.size() && t >= segs[i].t1) i++; while (i > 0 && t < segs[i].t0) i--; auto& s = segs[i]; return s.a0 + (s.a1 - s.a0) * (t - s.t0) / (s.t1 - s.t0); };
    double worst = 0; for (auto& s : segs) worst = std::max(worst, std::fabs((s.a1 - s.a0) / (s.t1 - s.t0) - 1));

    if (worst < 1e-6 || (worst <= 0.0055 && plan.beatMatched)) {
        // Vitesse (presque) d'origine : simple lecture, 9 centièmes de demi-ton d'écart au plus.
        size_t s = 0; const int fade = (int)(0.012 * sr);
        for (long i = 0; i < n; i++) {
            if ((i & 65535) == 0 && stopped()) return nullptr;
            double p = where(s, (double)i); x[0][i] = sinc(p, 0); x[1][i] = sinc(p, 1);
            if (segs[s].jump && i - segs[s].t0 < fade) { double g = smoothstep((i - segs[s].t0) / fade), q = segs[s - 1].a1 + (i - segs[s].t0); for (int c = 0; c < 2; c++) x[c][i] = (float)(x[c][i] * g + sinc(q, c) * (1 - g)); }
        }
    } else {
        // Étirement sans changer la hauteur. Les boucles sont dépliées avant : l'étireur ne voit qu'un signal continu.
        std::vector<float> flat[2]; std::vector<Seg> line; double u = 0; const long pre = (long)(0.4 * sr); const int fade = (int)(0.012 * sr);
        double run0 = segs[0].a0 - pre; for (auto& v : flat) v.reserve((size_t)(n * 1.1 + 2 * pre));
        auto copy = [&](double a0, double a1, bool jump, double old) { long i0 = std::lround(a0), i1 = std::lround(a1); for (long i = i0; i < i1; i++) { long k = i - i0; double g = jump && k < fade ? smoothstep((double)k / fade) : 1; for (int c = 0; c < 2; c++) flat[c].push_back((float)(sample(i, c) * g + (g < 1 ? sample(std::lround(old) + k, c) * (1 - g) : 0))); } };
        copy(run0, segs[0].a0, false, 0); u = (double)flat[0].size();
        for (size_t i = 0; i < segs.size(); i++) { bool j = segs[i].jump && i > 0; double before = (double)flat[0].size(); copy(segs[i].a0, segs[i].a1, j, i ? segs[i - 1].a1 : 0); line.push_back({segs[i].t0, segs[i].t1, i ? line.back().a1 : u, before + (segs[i].a1 - segs[i].a0), false}); (void)before; }
        { double end = segs.back().a1; copy(end, end + (tail + 0.5) * sr, false, 0); }
        signalsmith::stretch::SignalsmithStretch<float> st(1); st.presetDefault(2, (float)sr); const int in = st.inputLatency(), outLat = st.outputLatency();
        segs = line; size_t s = 0; auto pos = [&](double t) { if (t < 0) return segs[0].a0 + t; return where(s, t); };
        const long roll = std::min<long>(pre - 64, (long)(0.2 * sr)); const long len = (long)flat[0].size(); std::vector<float> ib[2], ob[2]; const int block = 512; for (int c = 0; c < 2; c++) { ib[c].assign(block * 3 + 64, 0); ob[c].assign(block, 0); }
        long at = (long)std::lround(pos((double)-roll)) + in; { long from = std::max(0L, at - 2L * (in + outLat)); int m = (int)(at - from); float* q[2] = {flat[0].data() + from, flat[1].data() + from}; st.seek(q, m, 1.0); }
        for (long t = -roll; t < n + outLat; t += block) {
            if (stopped()) return nullptr;
            long next = std::lround(pos((double)(t + block))) + in; int m = clamp((int)(next - at), 0, block * 3); for (int c = 0; c < 2; c++) for (int i = 0; i < m; i++) { long k = at + i; ib[c][i] = k >= 0 && k < len ? flat[c][k] : 0; }
            at += m; float* a[2] = {ib[0].data(), ib[1].data()}; float* b[2] = {ob[0].data(), ob[1].data()}; st.process(a, m, b, block);
            for (int i = 0; i < block; i++) { long o = t + i - outLat; if (o >= 0 && o < n) { x[0][o] = ob[0][i]; x[1][o] = ob[1][i]; } }
        }
        // Jonction : le vrai signal, puis l'étiré, en 40 ms (ils disent la même chose au même moment).
        const long join = (long)(0.04 * sr); for (long i = 0; i < join && i < n; i++) { float g = (float)smoothstep((double)i / join); for (int c = 0; c < 2; c++) { size_t k = (size_t)(segs[0].a0 + i); float raw = k < flat[c].size() ? flat[c][k] : 0; x[c][i] = raw + g * (x[c][i] - raw); } }
    }
    if (stopped()) return nullptr;

    // Filtres, volume et effets.
    Automation au(plan, -plan.lead, plan.length + tail); Biquad low[2], mid[2], high[2], hp[2]; std::unique_ptr<Echo> ec(echo ? new Echo(plan.echoTime > 0.05 ? plan.echoTime : 0.35, sr) : nullptr); std::unique_ptr<Reverb> rv(reverb ? new Reverb(sr, 2.2) : nullptr);
    const bool eL = au.used(aLow), eM = au.used(aMid), eH = au.used(aHigh), eP = au.used(aHighPass); const int step = 64; const long last = (long)((plan.lead + plan.length) * sr);
    float v0 = (float)fromDb(au.at(aVolume, -plan.lead) + au.at(makeUp, -plan.lead));
    for (long i = 0; i < n; i += step) {
        if ((i & 65535) == 0 && stopped()) return nullptr;
        double t = i / sr - plan.lead, t1 = t + step / sr; for (int c = 0; c < 2; c++) { if (eL) low[c].lowShelf(sr, kLowHz, au.at(aLow, t)); if (eM) mid[c].peak(sr, kMidHz, kMidQ, au.at(aMid, t)); if (eH) high[c].highShelf(sr, kHighHz, au.at(aHigh, t)); if (eP) hp[c].highPass(sr, std::max(20.0f, au.at(aHighPass, t))); }
        auto vol = [&](double q) { float d = au.at(aVolume, q); return d <= kMute + 0.5f ? 0.0f : (float)fromDb(d + au.at(makeUp, q)); }; float v1 = vol(t1); auto snd = [&](int k) { float d = au.at(k, t); return d <= kMute + 0.5f ? 0.0f : (float)fromDb(d); }; float se = ec ? snd(aEcho) : 0, sr2 = rv ? snd(aReverb) : 0;
        if (t > 0.03) se = sr2 = 0;
        for (long j = i; j < std::min(n, i + step); j++) {
            float y[2]; for (int c = 0; c < 2; c++) { float q = x[c][j]; if (eL) q = low[c].run(q); if (eM) q = mid[c].run(q); if (eH) q = high[c].run(q); if (eP) q = hp[c].run(q); y[c] = q; }
            float g = v0 + (v1 - v0) * (float)(j - i) / step, wl = 0, wr = 0; if (!ec && !rv && j >= last) g = 0;
            if (ec) ec->run(y[0] * g * se * 1.6f, y[1] * g * se * 1.6f, wl, wr); if (rv) rv->run(0.5f * (y[0] + y[1]) * g * sr2 * 2.2f, wl, wr);
            x[0][j] = y[0] * g + wl; x[1][j] = y[1] * g + wr;
        }
        v0 = v1;
    }
    { Limiter m; m.set(sr); for (long i = 0; i < n; i++) m.run(x[0][i], x[1][i]); }
    // Toujours finir à zéro.
    { long m = std::min<long>(n, (long)((tail > 0 ? 0.8 : 0.01) * sr)); for (long i = 0; i < m; i++) { float g = (float)smoothstep((double)i / m); x[0][n - 1 - i] *= g; x[1][n - 1 - i] *= g; } }

    auto st = std::make_shared<Stem>(); st->rate = rateOut; st->lead = plan.lead;
    if (std::fabs(rateOut - sr) < 0.5) { st->frames = n; st->data.resize((size_t)n * 2); for (long i = 0; i < n; i++) { st->data[i * 2] = pack(x[0][i]); st->data[i * 2 + 1] = pack(x[1][i]); } }
    else { std::vector<float> y[2]; for (int c = 0; c < 2; c++) { Resampler r(sr, rateOut); r.push(x[c].data(), (int)n, [&](float v) { y[c].push_back(v); }); r.finish([&](float v) { y[c].push_back(v); }); } st->frames = (long)std::min(y[0].size(), y[1].size()); st->data.resize((size_t)st->frames * 2); for (long i = 0; i < st->frames; i++) { st->data[i * 2] = pack(y[0][i]); st->data[i * 2 + 1] = pack(y[1][i]); } }
    return st;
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
    : auto_(p, 0, p.length), stem_(std::move(s)), rate_(rate), end_(std::max(p.length, stem_ ? stem_->end() : 0) + 0.02), length_(p.length), ratio_((float)fromDb(gainA - gainB)) { limiter_.set(rate); }

void Mixer::process(double t, float* l, float* r, int stride, int n, double shift, double step, float g0, float g1) {
    if (t >= end_ || t + n / rate_ < 0) return;
    if (std::fabs(t - expected_) > 0.01) { for (int c = 0; c < 2; c++) { low_[c].reset(); mid_[c].reset(); high_[c].reset(); } float d = auto_.at(bVolume, t); volume_ = d <= kMute + 0.5f ? 0 : (float)fromDb(d + auto_.at(makeUp, t)); limiter_.env = 0; }
    expected_ = t + n / rate_; const bool eL = auto_.used(bLow), eM = auto_.used(bMid), eH = auto_.used(bHigh);
    for (int i = 0; i < n; i += 64) {
        int m = std::min(64, n - i); double q = t + i / rate_, q1 = q + m / rate_; float* a = l + i * stride; float* b = r + i * stride;
        for (int c = 0; c < 2; c++) { if (eL) low_[c].lowShelf(rate_, kLowHz, auto_.at(bLow, q)); if (eM) mid_[c].peak(rate_, kMidHz, kMidQ, auto_.at(bMid, q)); if (eH) high_[c].highShelf(rate_, kHighHz, auto_.at(bHigh, q)); }
        float d = auto_.at(bVolume, q1), v1 = d <= kMute + 0.5f ? 0 : (float)fromDb(d + auto_.at(makeUp, q1)), dv = (v1 - volume_) / m;
        for (int j = 0; j < m; j++) { float x = a[j * stride], y = b[j * stride]; if (eL) { x = low_[0].run(x); y = low_[1].run(y); } if (eM) { x = mid_[0].run(x); y = mid_[1].run(y); } if (eH) { x = high_[0].run(x); y = high_[1].run(y); } float g = volume_ + dv * j; a[j * stride] = x * g; b[j * stride] = y * g; }
        volume_ = v1; if (stem_) stem_->add(q + shift, a, b, stride, m, ratio_ * (g0 + (g1 - g0) * i / n), ratio_ * (g0 + (g1 - g0) * (i + m) / n), step);
        // Le limiteur se retire en douceur avant la fin du mix.
        float w = (float)clamp((end_ - q) / 0.2, 0.0, 1.0); for (int j = 0; j < m; j++) { float x = a[j * stride], y = b[j * stride], u = x, z = y; limiter_.run(u, z); a[j * stride] = x + w * (u - x); b[j * stride] = y + w * (z - y); }
    }
}

}  // namespace automix
