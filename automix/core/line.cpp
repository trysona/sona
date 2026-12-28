#include "line.hpp"

namespace automix {
namespace {
float read(const uint8_t* p, int encoding) {
    switch (encoding) {
        case 2: { int16_t v; std::memcpy(&v, p, 2); return v / 32768.0f; }
        case 3: return ((int)*p - 128) / 128.0f;
        case 4: { float v; std::memcpy(&v, p, 4); return std::isfinite(v) ? v : 0; }
        case 21: return (float)((int32_t)((uint32_t)p[0] << 8 | (uint32_t)p[1] << 16 | (uint32_t)p[2] << 24) / 2147483648.0);
        case 22: { int32_t v; std::memcpy(&v, p, 4); return (float)(v / 2147483648.0); }
    }
    return 0;
}
int width(int encoding) { switch (encoding) { case 2: return 2; case 3: return 1; case 4: case 22: return 4; case 21: return 3; } return 0; }
/// Place d'un titre entendu pendant le glissement : la carte du plan, comme côté iOS (`MixPlanInfo.heard`).
double heard(const Plan& p, double at) {
    if (at <= p.aLead || p.map.empty()) return at;
    const double t = at - p.aLead - p.lead; if (t >= 0) return p.aEntry + t;  // après l'entrée du second titre : le temps avance, même en boucle
    for (size_t i = 1; i < p.map.size(); i++) if (t < p.map[i].t) { auto& a = p.map[i - 1]; auto& b = p.map[i]; return b.t > a.t ? a.a + (b.a - a.a) * std::max(0.0, t - a.t) / (b.t - a.t) : b.a; }
    return p.map.back().a;
}
}  // namespace

void Line::flush() {
    held_.clear(); out_.clear(); segments_.clear(); left_.reset(); right_.reset(); made_ = 0; started_ = false; expected_ = -1; outTime_ = 0;
    if (state_ == mixing || atCut_) { state_ = dropped; session_.reset(); }
    atCut_ = false;
    if (releasing_) { releasing_ = false; session_.reset(); state_ = dropped; }
}

void Line::stream(int64_t id, double offset) {
    // Ce qui était retenu est le remplissage de l'encodeur : il ne doit pas s'entendre.
    drain(true); held_.clear();
    if ((state_ == armed || state_ == gliding) && !(atCut_ ? id == b_ : id == a_)) { state_ = dropped; session_.reset(); releasing_ = atCut_ = false; }
    if (state_ == mixing && id != b_) { state_ = finished; session_.reset(); }
    id_ = id; offset_ = offset; made_ = 0; started_ = false; expected_ = -1; left_.reset(); right_.reset();
    gain_ = 1; for (auto& g : gains_) if (g.first == id) gain_ = g.second;
}

bool Line::format(double rate, int channels, int encoding, int trimStart, int trimEnd) {
    if (rate < 8000 || rate > 400000 || channels < 1 || channels > 8 || !width(encoding)) return false;
    if (rate != inRate_) { drain(true); left_.reset(); right_.reset(); if (started_) { base_ += made_ / rate_; made_ = 0; } }
    inRate_ = rate; channels_ = channels; encoding_ = encoding; trimStart_ = std::max(0, trimStart); trimEnd_ = std::max(0, trimEnd); return true;
}

void Line::push(const uint8_t* data, long n, double time) {
    if (inRate_ <= 0 || n <= 0) return;
    const int w = width(encoding_) * channels_; long raw = std::lround((time - offset_) * inRate_);
    // Un trou dans le flux (position imprévue) : on repart de la position annoncée.
    if (started_ && expected_ >= 0 && std::fabs(time - expected_) > 0.06) { drain(true); base_ = (raw - trimStart_) / inRate_; made_ = 0; left_.reset(); right_.reset(); }
    expected_ = time + n / inRate_;
    if (!started_) {
        if (raw < trimStart_) { const long skip = std::min(n, trimStart_ - std::max(0L, raw)); data += skip * w; n -= skip; raw = std::max(0L, raw) + skip; if (n <= 0) return; }
        base_ = (raw - trimStart_) / inRate_; made_ = 0; started_ = true;
    }
    const size_t at = held_.size(); held_.resize(at + (size_t)n * 2); float* q = &held_[at]; const int bytes = width(encoding_);
    for (long i = 0; i < n; i++, data += w) {
        float l = read(data, encoding_), r = channels_ > 1 ? read(data + bytes, encoding_) : l;
        // Plus de deux voies : le centre et l'arrière se replient sur les côtés.
        if (channels_ > 2) { for (int c = 2; c < channels_; c++) { if (c == 3 && channels_ >= 6) continue; const float v = 0.707f * read(data + c * bytes, encoding_); if (c == 2 && channels_ != 4) { l += v; r += v; } else if (c & 1 ? channels_ == 4 : channels_ != 4) { l += v; } else r += v; } l *= 0.5f; r *= 0.5f; }
        q[2 * i] = l; q[2 * i + 1] = r;
    }
    drain(false);
}

/// Passe à la cadence de sortie ce qui n'est pas retenu. `all` : fin de titre, le filtre rend ses derniers échantillons.
void Line::drain(bool all) {
    const long keep = trimEnd_, ready = (long)held_.size() / 2 - keep;
    if (ready > 0) {
        if (std::fabs(inRate_ - rate_) < 0.5) emit(held_.data(), ready);
        else {
            if (!left_) { fed_ = 0; gave_ = 0; left_ = std::make_unique<Resampler>(inRate_, rate_); right_ = std::make_unique<Resampler>(inRate_, rate_); }
            block_.resize(ready); work_.clear(); std::vector<float> r;
            for (long i = 0; i < ready; i++) block_[i] = held_[2 * i];
            left_->push(block_.data(), (int)ready, [&](float v) { work_.push_back(v); });
            for (long i = 0; i < ready; i++) block_[i] = held_[2 * i + 1];
            right_->push(block_.data(), (int)ready, [&](float v) { r.push_back(v); });
            std::vector<float> x(work_.size() * 2); for (size_t i = 0; i < work_.size() && i < r.size(); i++) { x[2 * i] = work_[i]; x[2 * i + 1] = r[i]; } fed_ += ready; gave_ += (long)work_.size(); emit(x.data(), (long)x.size() / 2);
        }
        held_.erase(held_.begin(), held_.begin() + ready * 2);
    }
    if (all && left_) {
        // Seulement ce que le filtre devait encore.
        std::vector<float> l, r; left_->finish([&](float v) { l.push_back(v); }); right_->finish([&](float v) { r.push_back(v); });
        const long due = clamp((long)std::floor(fed_ * rate_ / inRate_) - gave_, 0L, (long)std::min(l.size(), r.size())); std::vector<float> x(due * 2); for (long i = 0; i < due; i++) { x[2 * i] = l[i]; x[2 * i + 1] = r[i]; } if (due > 0) emit(x.data(), due); left_.reset(); right_.reset();
    }
}

void Line::emit(const float* x, long n) {
    double at = base_ + made_ / rate_; made_ += n; const bool isA = id_ == a_ && (state_ == armed || state_ == gliding), isB = id_ == b_ && ((state_ == gliding && atCut_) || state_ == mixing);
    work_.assign(x, x + n * 2); float* p = work_.data(); bool touched = false, glide = false, leveled = false;
    if (isA) {
        if (atCut_) return;  // la suite du premier titre est déjà dans le mix
        const double place = at - lagA_;
        if (place >= cut_) { state_ = dropped; session_.reset(); }  // on a sauté au-delà du point de mix : le titre finit normalement
        else {
            leveled = true; ear_.process(at, p, p + 1, 2, (int)n, rate_);
            const double t = place - entry_; const long left = (long)std::ceil((cut_ - place) * rate_ - 1e-6), keep = releasing_ ? n : std::min(n, left);
            if (t + n / rate_ > -session_->lead) { state_ = gliding; glide = !releasing_; touched = true; }
            float target = 1; for (auto& g : gains_) if (g.first == id_) target = g.second; const float step = (float)(1 / (10 * rate_)), from = gain_; for (long i = 0; i < n; i++) { gain_ += clamp(target - gain_, -step, step); p[2 * i] *= gain_; p[2 * i + 1] *= gain_; }
            session_->processOut(t, p, p + 1, 2, (int)std::max(0L, keep), rate_, 0.5f * (from + gain_)); touched |= gain_ != 1;
            if (!releasing_ && left <= n) { n = std::max(0L, keep); atCut_ = true; }  // y compris quand le bloc finit pile sur le relais
            if (releasing_ && t > 0.2 && session_->returned()) { releasing_ = false; session_.reset(); state_ = dropped; }
        }
    } else ear_.process(at, p, p + 1, 2, (int)n, rate_);
    if (isB) {
        const double start = session_->bHand; long skip = clamp((long)std::ceil((start - at) * rate_ - 1e-6), 0L, n); p += skip * 2; n -= skip; at += skip / rate_; if (n <= 0) return;
        const double t = at - start + session_->hand; if (state_ == gliding) { state_ = mixing; atCut_ = false; session_->handOver(-1, 0); }
        session_->processIn(t, p, p + 1, 2, (int)n); touched = true;
        if (t > session_->end()) { state_ = finished; session_.reset(); }
    }
    if (!leveled) {
        float target = 1; for (auto& g : gains_) if (g.first == id_) target = g.second;
        if (target != 1 || gain_ != 1) { const float step = (float)(1 / (10 * rate_)); for (long i = 0; i < n; i++) { gain_ += clamp(target - gain_, -step, step); p[2 * i] *= gain_; p[2 * i + 1] *= gain_; } touched = true; }
    }
    if (n <= 0) return;
    const double o = outTime_ + out_.size() / 2 / rate_;
    if (segments_.empty() || segments_.back().offset != offset_ || segments_.back().glide != glide || std::fabs(segments_.back().item + (o - segments_.back().out) - at) > 0.0005) segments_.push_back({o, at, offset_, glide});
    while (segments_.size() > 64) segments_.pop_front();
    // Son inchangé : copie exacte. Sinon, un bruit d'un demi-bit évite la distorsion d'arrondi.
    touched |= std::fabs(inRate_ - rate_) >= 0.5 || encoding_ != 2; const size_t k = out_.size(); out_.resize(k + (size_t)n * 2); int16_t* q = &out_[k];
    for (long i = 0; i < n * 2; i++) { float v = clamp(p[i], -1.0f, 1.0f) * 32768; if (touched && v != 0) { noise_ = noise_ * 1664525u + 1013904223u; const float a = (noise_ >> 16) / 65536.0f; noise_ = noise_ * 1664525u + 1013904223u; v += a - (noise_ >> 16) / 65536.0f; } q[i] = (int16_t)std::lrintf(clamp(v, -32768.0f, 32767.0f)); }
}

void Line::finish() { drain(true); held_.clear(); }

double Line::position(double t) const {
    if (segments_.empty()) return t;
    const Segment* s = &segments_.front(); for (auto& v : segments_) if (v.out <= t + 1e-9) s = &v; else break;
    const double item = s->item + std::max(0.0, t - s->out); return s->offset + (s->glide ? heard(plan_, item - lagA_) + lagA_ : item);
}

void Line::arm(std::shared_ptr<Session> s, const Plan& p, int64_t a, int64_t b, double lag) {
    if (state_ == mixing || atCut_ || !s) return;
    s->solo(); s->handOver(std::numeric_limits<double>::infinity(), 0);  // un seul flux : le relais est exactement au point d'entrée, ou à la fin de la tête
    session_ = std::move(s); plan_ = p; a_ = a; b_ = b; lagA_ = lag; entry_ = p.aLead + p.lead; cut_ = entry_ + session_->hand; releasing_ = false; state_ = armed;
}

void Line::disarm() {
    if (state_ == armed) { session_.reset(); state_ = idle; }
    else if (state_ == gliding && !atCut_ && session_) { session_->release(); releasing_ = true; }
}

void Line::setGain(int64_t id, double db) {
    const float g = (float)fromDb(std::min(0.0, db)); for (auto& v : gains_) if (v.first == id) { v.second = g; return; }
    if (gains_.size() > 32) gains_.erase(gains_.begin());
    gains_.push_back({id, g});
}

}  // namespace automix
