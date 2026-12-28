#include "voice.hpp"
#include "dsp.hpp"
#include <algorithm>

namespace automix {
namespace {
constexpr int kFrames = 96, kMel = 64, kPatch = 15600;
struct Reader {
    const uint8_t* p; const uint8_t* end; bool ok = true;
    template <class T> bool get(T* out, size_t n) { if ((size_t)(end - p) < n * sizeof(T)) return ok = false; std::memcpy(out, p, n * sizeof(T)); p += n * sizeof(T); return true; }
};
/// o += in × w, quatre entrées à la fois : la sortie est lue et écrite quatre fois moins souvent.
void mix(float* __restrict o, const float* __restrict in, const float* __restrict w, int n, int out) {
    int c = 0;
    for (; c + 4 <= n; c += 4, w += 4 * out) {
        const float a = in[c], b = in[c + 1], d = in[c + 2], e = in[c + 3]; if (a == 0 && b == 0 && d == 0 && e == 0) continue;
        const float *p = w, *q = w + out, *r = w + 2 * out, *s = w + 3 * out; for (int k = 0; k < out; k++) o[k] += a * p[k] + b * q[k] + d * r[k] + e * s[k];
    }
    for (; c < n; c++, w += out) for (int k = 0; k < out; k++) o[k] += in[c] * w[k];
}
}

std::unique_ptr<VoiceNet> VoiceNet::load(const void* data, size_t size) {
    Reader r{(const uint8_t*)data, (const uint8_t*)data + size}; char magic[4]; int32_t head[2];
    if (!data || !r.get(magic, 4) || std::memcmp(magic, "YVN1", 4) || !r.get(head, 2) || head[0] < 1 || head[0] > 64 || head[1] < 1 || head[1] > 64) return nullptr;
    std::unique_ptr<VoiceNet> net(new VoiceNet); net->classes_ = head[1];
    for (int l = 0; l < head[0]; l++) {
        int32_t h[5]; if (!r.get(h, 5)) return nullptr;
        if (h[0] < 0 || h[0] > 2 || h[1] < 1 || h[1] > 4096 || h[2] < 1 || h[2] > 4096 || h[3] < 1 || h[3] > 7 || h[4] < 1 || h[4] > 2) return nullptr;
        Layer y{h[0], h[1], h[2], h[3], h[4], {}, {}}; std::vector<float> scale(y.out); y.bias.resize(y.out);
        size_t per = (size_t)y.k * y.k * (y.kind == 1 ? 1 : y.in); std::vector<int8_t> w(per * y.out);
        if (!r.get(scale.data(), y.out) || !r.get(y.bias.data(), y.out) || !r.get(w.data(), w.size())) return nullptr;
        y.weights.resize(w.size());
        // Rangés [noyau][entrée][sortie] : la boucle interne parcourt les sorties et se vectorise.
        if (y.kind == 1) for (int o = 0; o < y.out; o++) for (size_t i = 0; i < per; i++) y.weights[i * y.out + o] = w[o * per + i] * scale[o];
        else for (int o = 0; o < y.out; o++) for (size_t i = 0; i < per; i++) y.weights[i * y.out + o] = w[o * per + i] * scale[o];
        net->layers_.push_back(std::move(y));
    }
    // Banc mel de TensorFlow : 64 bandes de 125 à 7500 Hz.
    auto mel = [](double f) { return 1127 * std::log(1 + f / 700); }; double lo = mel(125), hi = mel(7500);
    net->mel_.assign(257 * kMel, 0);
    for (int k = 1; k < 257; k++) { double m = mel(k * 16000.0 / 512); for (int b = 0; b < kMel; b++) { double c0 = lo + (hi - lo) * b / (kMel + 1), c1 = lo + (hi - lo) * (b + 1) / (kMel + 1), c2 = lo + (hi - lo) * (b + 2) / (kMel + 1); net->mel_[k * kMel + b] = (float)std::max(0.0, std::min((m - c0) / (c1 - c0), (c2 - m) / (c2 - c1))); } }
    return net;
}

std::vector<float> VoiceNet::scores(const float* wave) const {
    static const std::vector<float> win = hann(400); RealSpectrum rs(512); std::vector<float> buf(512, 0), pw(257), x((size_t)kFrames * kMel);
    for (int t = 0; t < kFrames; t++) {
        for (int i = 0; i < 400; i++) buf[i] = wave[t * 160 + i] * win[i];
        rs.power(buf.data(), pw.data()); float* row = &x[(size_t)t * kMel]; std::fill(row, row + kMel, 0.001f);
        for (int k = 1; k < 257; k++) { float m = std::sqrt(pw[k]); const float* w = &mel_[(size_t)k * kMel]; for (int b = 0; b < kMel; b++) row[b] += m * w[b]; }
        for (int b = 0; b < kMel; b++) row[b] = std::log(row[b]);
    }
    int H = kFrames, W = kMel; std::vector<float> y;
    for (const Layer& l : layers_) {
        if (l.kind == 2) {  // moyenne spatiale puis couche dense
            std::vector<float> m(l.in, 0); for (int i = 0; i < H * W; i++) for (int c = 0; c < l.in; c++) m[c] += x[(size_t)i * l.in + c]; for (auto& v : m) v /= (float)(H * W);
            y = l.bias; for (int c = 0; c < l.in; c++) { const float* w = &l.weights[(size_t)c * l.out]; for (int o = 0; o < l.out; o++) y[o] += m[c] * w[o]; }
            for (auto& v : y) v = 1 / (1 + std::exp(-v)); return y;
        }
        int h = (H + l.stride - 1) / l.stride, w2 = (W + l.stride - 1) / l.stride;
        int ph = std::max(0, (h - 1) * l.stride + l.k - H) / 2, pwid = std::max(0, (w2 - 1) * l.stride + l.k - W) / 2; y.assign((size_t)h * w2 * l.out, 0);
        for (int i = 0; i < h; i++) for (int j = 0; j < w2; j++) {
            float* o = &y[((size_t)i * w2 + j) * l.out]; for (int c = 0; c < l.out; c++) o[c] = l.bias[c];
            for (int a = 0; a < l.k; a++) for (int b = 0; b < l.k; b++) {
                int r = i * l.stride + a - ph, s = j * l.stride + b - pwid; if (r < 0 || s < 0 || r >= H || s >= W) continue;
                const float* in = &x[((size_t)r * W + s) * l.in];
                if (l.kind == 1) { const float* wt = &l.weights[(size_t)(a * l.k + b) * l.out]; for (int c = 0; c < l.out; c++) o[c] += in[c] * wt[c]; }
else mix(o, in, &l.weights[(size_t)(a * l.k + b) * l.in * l.out], l.in, l.out);
            }
            for (int c = 0; c < l.out; c++) o[c] = clamp(o[c], 0.0f, 6.0f);
        }
        x.swap(y); H = h; W = w2;
    }
    return y;
}

std::vector<float> VoiceNet::curve(const std::vector<float>& mono, int steps, const std::function<void()>& rest) const {
    if (steps <= 0) return {};
    // YAMNet note des bruits du quotidien : sous une production forte, une voix rappée n'y dépasse guère 0,05, mais un instrumental reste
    // cent fois plus bas. On lit donc deux classes en logarithme, pesées sur de vrais titres aux paroles synchronisées (AUTOMIX_RECHERCHE).
    constexpr float kNone = -6; std::vector<float> z(steps, kNone), wave(kPatch);
    auto look = [&](int i) {
        long s = (long)((i + 0.5) * 8000) - kPatch / 2; float e = 0;
        for (int k = 0; k < kPatch; k++) { long j = s + k; wave[k] = j >= 0 && j < (long)mono.size() ? mono[j] : 0; e = std::max(e, std::fabs(wave[k])); }
        if (e < 1e-3f) return;
        const auto p = scores(wave.data()); z[i] = weigh(p); if (rest) rest();
    };
    // Une fenêtre sur deux d'abord. Entre deux réponses semblables, celle du milieu est connue ; ailleurs, on écoute.
    for (int i = 0; i < steps; i += 2) look(i);
    for (int i = 1; i < steps; i += 2) { if (i + 1 < steps && std::fabs(z[i - 1] - z[i + 1]) < 1.5f) z[i] = 0.5f * (z[i - 1] + z[i + 1]); else look(i); }
    std::vector<float> y(steps); for (int i = 0; i < steps; i++) y[i] = 0.25f * z[std::max(0, i - 1)] + 0.5f * z[i] + 0.25f * z[std::min(steps - 1, i + 1)];
    // Le niveau d'une voix dépend du mixage : le seuil suit les passages les plus vocaux du titre, sauf s'il n'en a aucun (instrumental).
    std::vector<float> sorted = y; const size_t top = (size_t)(0.8 * (steps - 1)); std::nth_element(sorted.begin(), sorted.begin() + top, sorted.end()); const float q = sorted[top];
    float edge = 0.5f * q - 1.8f; if (q < 0) edge *= clamp((q + 1.5f) / 0.7f, 0.0f, 1.0f);
    for (auto& v : y) v = 1 / (1 + std::exp(edge - v)); return y;
}

float VoiceNet::weigh(const std::vector<float>& p) const {
    if (p.size() <= 10) return -6;  // autre modèle
    return -6.1f + 2.55f * (std::log10(p[4] + 1e-4f) + 4) + 1.89f * (std::log10(p[10] + 1e-4f) + 4);
}

}  // namespace automix
