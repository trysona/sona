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

/// FFT complexe de taille 2^k, sur place.
class FFT {
public:
    explicit FFT(int n) : n_(n), w_(n / 2), rev_(n) {
        for (int i = 0; i < n / 2; i++) w_[i] = std::polar(1.0f, (float)(-2 * kPi * i / n));
        int bits = 0; while ((1 << bits) < n) bits++;
        for (int i = 0; i < n; i++) { int r = 0; for (int b = 0; b < bits; b++) if (i >> b & 1) r |= 1 << (bits - 1 - b); rev_[i] = r; }
    }
    void run(std::complex<float>* x) const {
        for (int i = 0; i < n_; i++) if (rev_[i] > i) std::swap(x[i], x[rev_[i]]);
        for (int len = 2; len <= n_; len <<= 1) {
            int half = len / 2, step = n_ / len;
            for (int i = 0; i < n_; i += len) for (int j = 0; j < half; j++) {
                auto w = w_[j * step], v = x[i + j + half];
                std::complex<float> t(v.real() * w.real() - v.imag() * w.imag(), v.real() * w.imag() + v.imag() * w.real());
                x[i + j + half] = x[i + j] - t; x[i + j] += t;
            }
        }
    }
    int size() const { return n_; }
private:
    int n_; std::vector<std::complex<float>> w_; std::vector<int> rev_;
};

/// Spectre de puissance d'un signal réel de taille 2n par une FFT complexe de taille n.
class RealSpectrum {
public:
    explicit RealSpectrum(int size) : fft_(size / 2), buf_(size / 2), tw_(size / 4 + 1), n_(size) {
        for (int i = 0; i <= size / 4; i++) tw_[i] = std::polar(1.0f, (float)(-2 * kPi * i / size));
    }
    /// `out` : size/2 + 1 puissances.
    void power(const float* x, float* out) {
        int h = n_ / 2;
        for (int i = 0; i < h; i++) buf_[i] = {x[2 * i], x[2 * i + 1]};
        fft_.run(buf_.data());
        float r0 = buf_[0].real(), i0 = buf_[0].imag();
        out[0] = (r0 + i0) * (r0 + i0); out[h] = (r0 - i0) * (r0 - i0);
        for (int k = 1; k <= h / 2; k++) {
            auto a = buf_[k], b = std::conj(buf_[h - k]);
            auto e = (a + b) * 0.5f, o = (a - b) * std::complex<float>(0, -0.5f);
            auto t = o * tw_[k];
            out[k] = std::norm(e + t); out[h - k] = std::norm(e - t);
        }
    }
private:
    FFT fft_; std::vector<std::complex<float>> buf_, tw_; int n_;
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
    }
    template <class F> void push(const float* x, int n, F&& out) {
        hist_.insert(hist_.end(), x, x + n);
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
