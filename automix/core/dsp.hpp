// Briques de traitement du signal, sans dépendance.
#pragma once
#include <algorithm>
#include <cmath>
#include <complex>
#include <cstdint>
#include <cstring>
#include <vector>

namespace automix {

constexpr double kPi = 3.14159265358979323846;
inline float dB(double power) { return (float)(10 * std::log10(power + 1e-12)); }
inline double fromDb(double db) { return std::pow(10, db / 20); }
template <class T> T clamp(T v, T lo, T hi) { return v < lo ? lo : v > hi ? hi : v; }
inline double smoothstep(double x) { x = clamp(x, 0.0, 1.0); return x * x * (3 - 2 * x); }

/// FFT complexe de taille 2^k, sur place. Réels et imaginaires à part, facteurs rangés étage par étage : les boucles se vectorisent.
class FFT {
public:
    explicit FFT(int n) : n_(n), rev_(n) {
        for (int len = 4; len <= n; len <<= 1) for (int part = 0; part < 2; part++) for (int j = 0; j < len / 2; j++) { const auto w = std::polar(1.0f, (float)(-2 * kPi * j / len)); w_.push_back(part ? w.imag() : w.real()); }
        int bits = 0; while ((1 << bits) < n) bits++;
        for (int i = 0; i < n; i++) { int r = 0; for (int b = 0; b < bits; b++) if (i >> b & 1) r |= 1 << (bits - 1 - b); rev_[i] = r; }
    }
    /// Place de l'échantillon `i` avant `run`.
    int at(int i) const { return rev_[i]; }
    void run(float* re, float* im) const {
        for (int i = 0; i + 1 < n_; i += 2) { const float a = re[i], b = re[i + 1], c = im[i], d = im[i + 1]; re[i] = a + b; re[i + 1] = a - b; im[i] = c + d; im[i + 1] = c - d; }
        const float* w = w_.data();
        for (int len = 4; len <= n_; w += len, len <<= 1) for (int i = 0; i < n_; i += len) stage(re + i, im + i, re + i + len / 2, im + i + len / 2, w, w + len / 2, len / 2);
    }
    void run(std::complex<float>* x) const {
        std::vector<float> re(n_), im(n_); for (int i = 0; i < n_; i++) { re[rev_[i]] = x[i].real(); im[rev_[i]] = x[i].imag(); }
        run(re.data(), im.data()); for (int i = 0; i < n_; i++) x[i] = {re[i], im[i]};
    }
    int size() const { return n_; }
private:
    static void stage(float* __restrict ar, float* __restrict ai, float* __restrict br, float* __restrict bi, const float* __restrict wr, const float* __restrict wi, int half) {
        for (int j = 0; j < half; j++) { const float tr = br[j] * wr[j] - bi[j] * wi[j], ti = br[j] * wi[j] + bi[j] * wr[j]; br[j] = ar[j] - tr; bi[j] = ai[j] - ti; ar[j] += tr; ai[j] += ti; }
    }
    int n_; std::vector<float> w_; std::vector<int> rev_;
};

/// Spectre de puissance d'un signal réel de taille 2n par une FFT complexe de taille n.
class RealSpectrum {
public:
    explicit RealSpectrum(int size) : fft_(size / 2), re_(size / 2), im_(size / 2), tw_(size / 4 + 1), n_(size) {
        for (int i = 0; i <= size / 4; i++) tw_[i] = std::polar(1.0f, (float)(-2 * kPi * i / size));
    }
    /// `out` : size/2 + 1 puissances.
    void power(const float* x, float* out) {
        int h = n_ / 2;
        for (int i = 0; i < h; i++) { const int k = fft_.at(i); re_[k] = x[2 * i]; im_[k] = x[2 * i + 1]; }
        fft_.run(re_.data(), im_.data());
        const float r0 = re_[0], i0 = im_[0];
        out[0] = (r0 + i0) * (r0 + i0); out[h] = (r0 - i0) * (r0 - i0);
        for (int k = 1; k <= h / 2; k++) {
            const float ar = re_[k], ai = im_[k], br = re_[h - k], bi = -im_[h - k], er = (ar + br) * 0.5f, ei = (ai + bi) * 0.5f, or_ = (ai - bi) * 0.5f, oi = (br - ar) * 0.5f;
            const float wr = tw_[k].real(), wi = tw_[k].imag(), tr = or_ * wr - oi * wi, ti = or_ * wi + oi * wr;
            out[k] = (er + tr) * (er + tr) + (ei + ti) * (ei + ti); out[h - k] = (er - tr) * (er - tr) + (ei - ti) * (ei - ti);
        }
    }
private:
    FFT fft_; std::vector<float> re_, im_; std::vector<std::complex<float>> tw_; int n_;
};

inline std::vector<float> hann(int n) {
    std::vector<float> w(n);
    for (int i = 0; i < n; i++) w[i] = (float)(0.5 - 0.5 * std::cos(2 * kPi * i / n));
    return w;
}

/// Filtre du second ordre (RBJ), forme transposée II : supporte des coefficients qui bougent.
struct Biquad {
    float b0 = 1, b1 = 0, b2 = 0, a1 = 0, a2 = 0, z1 = 0, z2 = 0;
    inline float run(float x) { float y = b0 * x + z1; z1 = b1 * x - a1 * y + z2; z2 = b2 * x - a2 * y; return y; }
    void reset() { z1 = z2 = 0; }
    void set(double B0, double B1, double B2, double A0, double A1, double A2) {
        b0 = (float)(B0 / A0); b1 = (float)(B1 / A0); b2 = (float)(B2 / A0); a1 = (float)(A1 / A0); a2 = (float)(A2 / A0);
    }
    void lowShelf(double sr, double f, double gainDb) { shelf(sr, f, gainDb, false); }
    void highShelf(double sr, double f, double gainDb) { shelf(sr, f, gainDb, true); }
    void peak(double sr, double f, double q, double gainDb) {
        double A = std::pow(10, gainDb / 40), w = 2 * kPi * f / sr, c = std::cos(w), al = std::sin(w) / (2 * q);
        set(1 + al * A, -2 * c, 1 - al * A, 1 + al / A, -2 * c, 1 - al / A);
    }
    void highPass(double sr, double f, double q = 0.7071) {
        double w = 2 * kPi * f / sr, c = std::cos(w), al = std::sin(w) / (2 * q);
        set((1 + c) / 2, -(1 + c), (1 + c) / 2, 1 + al, -2 * c, 1 - al);
    }
    void lowPass(double sr, double f, double q = 0.7071) {
        double w = 2 * kPi * std::min(f, sr * 0.45) / sr, c = std::cos(w), al = std::sin(w) / (2 * q);
        set((1 - c) / 2, 1 - c, (1 - c) / 2, 1 + al, -2 * c, 1 - al);
    }
private:
    void shelf(double sr, double f, double gainDb, bool high) {
        double A = std::pow(10, gainDb / 40), w = 2 * kPi * f / sr, c = std::cos(w) * (high ? -1 : 1);
        double al = std::sin(w) / 2 * std::sqrt(2.0), k = 2 * std::sqrt(A) * al, s = high ? -1 : 1;
        set(A * ((A + 1) - (A - 1) * c + k), s * 2 * A * ((A - 1) - (A + 1) * c), A * ((A + 1) - (A - 1) * c - k),
            (A + 1) + (A - 1) * c + k, s * -2 * ((A - 1) + (A + 1) * c), (A + 1) + (A - 1) * c - k);
    }
};

/// Rééchantillonneur par sinus cardinal fenêtré, au fil de l'eau (mono).
class Resampler {
public:
    Resampler(double from, double to) : step_(from / to), cut_(std::min(1.0, to / from) * 0.95) {
        half_ = (int)std::ceil(12 / cut_);
        table_.resize((size_t)(half_ * kPhases + 2));
        for (size_t i = 0; i < table_.size(); i++) {
            double x = (double)i / kPhases, w = x < half_ ? 0.5 + 0.5 * std::cos(kPi * x / half_) : 0, a = kPi * x * cut_;
            table_[i] = (float)((a < 1e-9 ? 1 : std::sin(a) / a) * cut_ * w);
        }
        hist_.assign(half_, 0);
        // Rapport simple (44,1 → 16 kHz : 160 phases) : tous les filtres sont prêts d'avance, il ne reste qu'un produit scalaire.
        const long a = std::lround(from), b = std::lround(to); if (a > 0 && b > 0 && std::fabs(from - a) < 1e-9 && std::fabs(to - b) < 1e-9) {
            long x = a, y = b; while (y) { const long z = x % y; x = y; y = z; }
            if (b / x <= 640) { up_ = (int)(b / x); down_ = (int)(a / x); ready_.resize((size_t)up_ * 2 * half_); for (int p = 0; p < up_; p++) for (int k = -half_ + 1; k <= half_; k++) ready_[(size_t)p * 2 * half_ + k + half_ - 1] = tap(std::fabs(k - (double)p / up_)); }
        }
    }
    template <class F> void push(const float* x, int n, F&& out) {
        hist_.insert(hist_.end(), x, x + n);
        if (up_) {
            const int taps = 2 * half_; size_t i = whole_; const size_t size = hist_.size();
            for (; i + taps < size; ) { out(dot(&hist_[i + 1], &ready_[(size_t)phase_ * taps], taps)); phase_ += down_; i += phase_ / up_; phase_ %= up_; }
            whole_ = i; const size_t drop = std::min(i, size); if (drop > 8192) { hist_.erase(hist_.begin(), hist_.begin() + (long)drop); whole_ -= drop; }
            return;
        }
        while (pos_ + half_ + 1 < (double)hist_.size() - half_ + half_) {
            int i = (int)pos_; double f = pos_ - i, acc = 0; int c = i + half_;
            if (c + half_ >= (int)hist_.size()) break;
            for (int k = -half_ + 1; k <= half_; k++) {
                int j = c + k; if (j < 0) continue;
                double d = std::fabs(k - f) * kPhases; int t = (int)d; float r = (float)(d - t);
                if (t + 1 < (int)table_.size()) acc += hist_[j] * (table_[t] + r * (table_[t + 1] - table_[t]));
            }
            out((float)acc); pos_ += step_;
        }
        int drop = std::min((int)pos_, (int)hist_.size() - 2 * half_ - 2);
        if (drop > 8192) { hist_.erase(hist_.begin(), hist_.begin() + drop); pos_ -= drop; }
    }
    template <class F> void finish(F&& out) { std::vector<float> z(half_ + 2, 0); push(z.data(), (int)z.size(), out); }
private:
    static constexpr int kPhases = 64;
    float tap(double x) const { const double d = x * kPhases; const int t = (int)d; const float r = (float)(d - t); return t + 1 < (int)table_.size() ? table_[t] + r * (table_[t + 1] - table_[t]) : 0; }
    static float dot(const float* __restrict x, const float* __restrict h, int n) {
        float s[8] = {0}; int i = 0; for (; i + 8 <= n; i += 8) for (int k = 0; k < 8; k++) s[k] += x[i + k] * h[i + k];
        float t = 0; for (; i < n; i++) t += x[i] * h[i]; for (float v : s) t += v; return t;
    }
    int up_ = 0, down_ = 0, phase_ = 0; size_t whole_ = 0; std::vector<float> ready_;  // `whole_` : partie entière de la position, `phase_` / `up_` : le reste
    double step_, cut_, pos_ = 0; int half_; std::vector<float> table_, hist_;
};

template <class T> T median(std::vector<T> v) {
    if (v.empty()) return T();
    size_t m = v.size() / 2; std::nth_element(v.begin(), v.begin() + m, v.end()); return v[m];
}
template <class T> double quantile(std::vector<T> v, double q) {
    if (v.empty()) return 0;
    size_t m = clamp((size_t)(q * (v.size() - 1) + 0.5), (size_t)0, v.size() - 1); std::nth_element(v.begin(), v.begin() + m, v.end()); return v[m];
}

}  // namespace automix
