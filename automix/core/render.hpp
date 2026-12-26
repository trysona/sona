// Rendu d'un mix. `Stem` : la fin du premier titre, calculée à l'avance sur un fil de travail. `Mixer` : ce qui tourne
// sur le fil audio, sans allocation ni verrou : filtres du second titre, addition du premier, limiteur.
#pragma once
#include "dsp.hpp"
#include "planner.hpp"
#include <atomic>
#include <memory>

namespace automix {

/// Automations échantillonnées toutes les 5 ms : le fil audio ne parcourt aucune liste.
class Automation {
public:
    static constexpr double kGrid = 0.005;
    Automation(const Plan&, double from, double to);
    float at(int param, double t) const { const auto& v = tables_[param]; if (v.empty()) return neutral_[param]; double x = (t - from_) / kGrid; if (x <= 0) return v.front(); size_t i = (size_t)x; if (i + 1 >= v.size()) return v.back(); float f = (float)(x - i); return v[i] + f * (v[i + 1] - v[i]); }
    bool used(int param) const { return !tables_[param].empty(); }
private:
    double from_; std::array<std::vector<float>, kParams> tables_; std::array<float, kParams> neutral_{};
};

/// La fin du premier titre, prête à être additionnée. Demi-échelle sur 16 bits : 8 Mo par minute.
class Stem {
public:
    /// `pcm` : stéréo entrelacée du premier titre à `rateIn`, dont le premier échantillon est à `origin` secondes.
    /// `cancelled` est consulté régulièrement ; renvoie nul si le rendu est abandonné ou impossible.
    static std::shared_ptr<Stem> render(const Plan&, const float* pcm, long frames, double origin, double rateIn, double rateOut, const std::atomic<int32_t>* cancelled = nullptr);
    double rate = 0, lead = 0; long frames = 0;
    std::vector<int16_t> data;
    /// Dernier instant (mix) où le premier titre s'entend encore, queues d'effets comprises.
    double end() const { return frames / rate - lead; }
    /// Additionne la fin du premier titre à partir de l'instant `t` du mix (interpolation : `t` est quelconque), à la vitesse `step`.
    void add(double t, float* left, float* right, int stride, int n, float gain0, float gain1, double step = 1) const;
};

/// Protection contre la saturation : ne touche à rien sous le plafond.
struct Limiter {
    float env = 0, release = 0.9997f, ceiling = 0.98f;
    void set(double rate) { release = (float)std::exp(-1 / (0.12 * rate)); }
    inline void run(float& l, float& r) { float p = std::max(std::fabs(l), std::fabs(r)); env = std::max(p, env * release); if (env > ceiling) { float g = ceiling / env; l *= g; r *= g; } }
};

class Mixer {
public:
    Mixer(const Plan&, std::shared_ptr<const Stem>, double rate, double gainA, double gainB);
    /// Traite `n` échantillons du second titre dont le premier est à l'instant `t` du mix. La fin du premier titre est lue
    /// `shift` secondes plus loin, à la vitesse `step`, avec un gain de `gain0` à `gain1`.
    void process(double t, float* left, float* right, int stride, int n, double shift = 0, double step = 1, float gain0 = 1, float gain1 = 1);
    double end() const { return end_; }
private:
    Automation auto_; std::shared_ptr<const Stem> stem_; double rate_, end_, length_; float ratio_; double expected_ = -1e9;
    Biquad low_[2], mid_[2], high_[2]; Limiter limiter_; float volume_ = 1, stemGain_ = 1;
};

}  // namespace automix
