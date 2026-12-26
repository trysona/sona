#include "deck.hpp"

namespace automix {
namespace { constexpr double kSkip = 0.003 /* le rendu existe déjà sur tout le bloc */, kJoin = 0.02, kSeam = 0.03, kSlide = 0.002, kBack = 0.08; }

Session::Session(const Plan& p, std::shared_ptr<const Stem> o, std::shared_ptr<const Stem> i, double rate, double ga, double gb)
    : aLead(p.aLead), lead(p.lead), bStart(p.bStart), hand(o && o->head ? p.hand : 0), bHand(o && o->head ? p.bHand : p.bStart), bOrigin(bHand - hand), out_(std::move(o)), head_(out_ ? out_->head : nullptr),
      mixer_(p, std::move(i), rate, ga, gb), headRatio_((float)fromDb(gb - ga)), gainA_(ga), gainB_(gb), inRate_(rate) { if (out_) limiter_.set(out_->rate); limiter_.ceiling = 0.99f; }

bool Session::protect(const Plan& p, const float* pcm, long frames, double origin, double rate, const std::atomic<int32_t>* cancelled) { if (out_) mixer_.guard = Guard::make(p, *out_, pcm, frames, origin, rate, gainA_, gainB_, cancelled); return mixer_.guard != nullptr; }

void Session::processOut(double t, float* l, float* r, int stride, int n, double rate, float gain) {
    lastOut_.store(t + n / rate, std::memory_order_relaxed);
    if (t + n / rate <= -lead) return;
    if (!out_ || std::fabs(out_->rate - rate) > 1) return;
    const double seam = seam_.load(std::memory_order_acquire); const bool dropped = dropped_.load(std::memory_order_relaxed), released = released_.load(std::memory_order_relaxed);
    for (int i = 0; i < n; i += 64) {
        const int m = std::min(64, n - i); float* a = l + i * stride; float* b = r + i * stride; const double q = t + i / rate;
        // Le titre d'origine s'efface devant notre rendu, identique à cet endroit ; le rendu s'efface à la couture.
        const float u0 = back_, u1 = released ? std::min(1.0f, u0 + (float)(m / rate / kBack)) : u0; back_ = u1;
        const float x0 = std::max(u0, (float)clamp(1 - (q + lead - kSkip) / kJoin, 0.0, 1.0)), x1 = std::max(u1, (float)clamp(1 - (q + m / rate + lead - kSkip) / kJoin, 0.0, 1.0)), dx = (x1 - x0) / m;
        for (int j = 0; j < m; j++) { const float g = x0 + dx * j; a[j * stride] *= g; b[j * stride] *= g; }
        const float s0 = (float)clamp(1 - (q - seam) / kSeam, 0.0, 1.0), s1 = (float)clamp(1 - (q + m / rate - seam) / kSeam, 0.0, 1.0);
        const float d = dropGain_, e = dropped ? std::max(0.0f, d - (float)(m / rate / kSeam)) : d; dropGain_ = e;
        const float g0 = gain * s0 * d * (1 - x0) * (mixer_.guard ? mixer_.guard->at(q) : 1), g1 = gain * s1 * e * (1 - x1) * (mixer_.guard ? mixer_.guard->at(q + m / rate) : 1); out_->add(q, a, b, stride, m, g0, g1);
        if (head_) {
            // La tête se cale peu à peu sur le lecteur du second titre : à la couture, les deux disent la même chose au même moment.
            const double z = seam == std::numeric_limits<double>::infinity() ? 0 : clamp(shift_.load(std::memory_order_relaxed) - slip_, -kSlide * m / rate, kSlide * m / rate);
            head_->add(q - slip_, a, b, stride, m, g0 * headRatio_, g1 * headRatio_, z == 0 ? 1 : 1 - z * rate / m); slip_ += z;
            for (int j = 0; j < m; j++) limiter_.run(a[j * stride], b[j * stride]);
        }
    }
}

void Session::processIn(double t, float* l, float* r, int stride, int n) {
    lastIn_.store(t + n / inRate_, std::memory_order_relaxed);
    if (dropped_.load(std::memory_order_relaxed)) dropGain_ = 0;
    const double seam = seam_.load(std::memory_order_acquire), shift = shift_.load(std::memory_order_relaxed), rest = rest_.load(std::memory_order_relaxed);
    if (head_ && solo_ && limiter_.env > 0) { mixer_.carried = limiter_.env / (float)fromDb(gainB_); limiter_.env = 0; }  // même fil audio : on hérite de la protection
    if (head_) for (int i = 0; i < n; i += 64) {
        const int m = std::min(64, n - i); const double q = t + i / inRate_, from = solo_ ? hand : seam - (slidSet_ ? slid_ : shift); const float step = (float)(m / inRate_ / kSeam), u0 = entered_;
        const float u1 = dropped_.load(std::memory_order_relaxed) && !solo_ ? std::min(1.0f, u0 + step) : std::max(solo_ ? 0 : u0, (float)clamp((q + m / inRate_ - from) / kSeam, 0.0, 1.0)), z = (u1 - u0) / m; entered_ = u1;
        for (int j = 0; j < m; j++) { const float g = u0 + z * j; l[(i + j) * stride] *= g; r[(i + j) * stride] *= g; }
    }
    if (seam == std::numeric_limits<double>::infinity() || dropGain_ == 0) { mixer_.process(t, l, r, stride, n, 0, 0, 0, 0); return; }
    // Un seul flux : le relais tombe entre deux échantillons ; on garde la fraction, sinon la suite sauterait d'un demi-échantillon.
    if (!slidSet_) { const double e = lastOut_.load(std::memory_order_relaxed) - t; slid_ = solo_ && std::fabs(e) < 2 / inRate_ ? e : shift; slidSet_ = true; if (head_ && solo_) mixer_.tail(head_.get(), hand, hand + kSeam); }
    for (int i = 0; i < n; i += 64) {
        const int m = std::min(64, n - i); const double q = t + i / inRate_, at = q + slid_;
        const float s0 = (float)clamp((at - seam) / kSeam, 0.0, 1.0), s1 = (float)clamp((at + m / inRate_ - seam) / kSeam, 0.0, 1.0);
        // Le décalage mesuré entre les deux lecteurs se résorbe à 0,2 % : inaudible, et jamais de saut.
        double slide = 0;
        if (at > seam + kSeam && slid_ != rest) slide = clamp(rest - slid_, -kSlide * m / inRate_, kSlide * m / inRate_);
        mixer_.process(q, l + i * stride, r + i * stride, stride, m, slid_, 1 + slide * inRate_ / m, s0, s1); slid_ += slide; if (std::fabs(slid_ - rest) < 1e-9) slid_ = rest;
    }
}

Deck::~Deck() { out_.live = nullptr; in_.live = nullptr; }

void Deck::set(Slot& slot, std::shared_ptr<Session> s) {
    collect();
    if (slot.held == s) return;
    auto old = std::move(slot.held); slot.held = std::move(s); slot.live.store(slot.held.get(), std::memory_order_seq_cst);
    if (old) retired_.push_back(std::move(old));
    collect();
}
void Deck::setOut(std::shared_ptr<Session> s) { set(out_, std::move(s)); }
void Deck::setIn(std::shared_ptr<Session> s) { set(in_, std::move(s)); }

/// Une session retirée n'est libérée que lorsque le fil audio n'est pas en train de travailler : il ne peut plus la voir ensuite.
void Deck::collect() { if (busy_.load(std::memory_order_seq_cst) == 0) retired_.clear(); }

void Deck::process(double position, float* l, float* r, int stride, int n, double rate) {
    if (n <= 0) return;
    busy_.store(1, std::memory_order_seq_cst); rate_.store(rate, std::memory_order_relaxed);
    if (std::isfinite(position)) {
        // La position annoncée tremble parfois d'un bloc à l'autre alors que le son, lui, est continu : on compte les échantillons,
        // et on ne suit la position que si elle s'écarte pour de bon (saut), ou doucement si elle dérive.
        if (std::fabs(position - clock_) < 0.03) { const double drift = position - clock_; bias_ += (drift - bias_) * std::min(1.0, n / rate / 0.5); chasing_ = std::fabs(bias_) > (chasing_ ? 0.0005 : 0.004); const double z = chasing_ ? clamp(bias_, -0.0003 * n / rate, 0.0003 * n / rate) : 0; position = clock_ + z; bias_ -= z; } else { chasing_ = false; bias_ = 0; }
        clock_ = position + n / rate;
        position -= lag_.load(std::memory_order_relaxed); position_.store(position + n / rate, std::memory_order_relaxed);
        if (listening_.load(std::memory_order_acquire) == 1) {
            int f = filled_.load(std::memory_order_relaxed);
            if (f == 0) probeAt_ = position + lag_.load(std::memory_order_relaxed);
            int m = std::min(n, kProbe - f); for (int i = 0; i < m; i++) probe_[f + i] = 0.5f * (l[i * stride] + r[i * stride]);
            filled_.store(f + m, std::memory_order_relaxed);
            if (f + m >= kProbe) listening_.store(2, std::memory_order_release);
        }
        // `in` d'abord : un titre très court peut finir d'arriver quand il commence à partir.
        const float target = gain_.load(std::memory_order_relaxed);
        if (applied_ < 0) applied_ = target;
        if (Session* s = in_.live.load(std::memory_order_seq_cst)) s->processIn(position - s->bOrigin, l, r, stride, n);
        if (applied_ != 1 || target != 1) { const float step = (float)(1 / (0.3 * rate)); for (int i = 0; i < n; i++) { applied_ += clamp(target - applied_, -step, step); l[i * stride] *= applied_; r[i * stride] *= applied_; } }
        if (Session* s = out_.live.load(std::memory_order_seq_cst)) s->processOut(position - s->aLead - s->lead, l, r, stride, n, rate, applied_ * scale_.load(std::memory_order_relaxed));
    }
    busy_.store(0, std::memory_order_seq_cst);
}

Deck::Measure Deck::measure(const float* pcm, long frames, double origin, double rate, double window) const {
    Measure m;
    if (!heard() || rate <= 0 || std::fabs(rate - this->rate()) > 1) return m;
    const long c = std::lround((probeAt_ - origin) * rate), w = std::lround(window * rate);
    // Corrélation par Fourier sur toute la fenêtre, puis affinage au sous-échantillon.
    int N = 1;
    while (N < (int)(kProbe + 2 * w + 1)) N <<= 1;
    FFT fft(N); std::vector<std::complex<float>> x(N), y(N);
    for (int i = 0; i < kProbe; i++) x[i] = probe_[i];
    const long span = kProbe + 2 * w;
    for (long i = 0; i < span; i++) if (const long k = c - w + i; k >= 0 && k < frames) y[i] = 0.5f * (pcm[k * 2] + pcm[k * 2 + 1]);
    std::vector<double> cum(span + 1, 0);
    for (long i = 0; i < span; i++) cum[i + 1] = cum[i] + (double)y[i].real() * y[i].real();
    double ex = 0;
    for (float v : probe_) ex += (double)v * v;
    if (ex < 1e-3) return m;
    fft.run(x.data()); fft.run(y.data()); for (int i = 0; i < N; i++) x[i] = std::conj(y[i] * std::conj(x[i])); fft.run(x.data());
    double best = 0; long at = -1; auto r = [&](long k) { return (double)x[k].real() / N; }; for (long k = 0; k <= 2 * w; k++) { double e = cum[k + kProbe] - cum[k]; if (e < 1e-3) continue; double v = r(k) / std::sqrt(e * ex); if (v > best) { best = v; at = k; } }
    if (at < 0) return m;
    double f = 0;
    if (at > 0 && at < 2 * w) { double a = r(at - 1), b = r(at), d = r(at + 1), q = a - 2 * b + d; if (q < 0) f = clamp(0.5 * (a - d) / q, -0.5, 0.5); }
    m.likeness = best; m.ok = best > 0.9; m.lag = -(at + f - w) / rate; m.scale = r(at) / (cum[at + kProbe] - cum[at]); return m;
}

}  // namespace automix
