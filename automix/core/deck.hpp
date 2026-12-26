// Ce qui relie un mix aux lecteurs d'une app. `Session` : un mix prêt à jouer. `Deck` : le branchement d'un lecteur (iOS en a
// deux, un par titre). Tout ce qui s'appelle `process` tourne sur le fil audio : ni allocation, ni verrou, ni libération.
#pragma once
#include "render.hpp"
#include <limits>

namespace automix {

/// Un mix prêt. Le premier lecteur porte le rendu jusqu'à la couture (`seam`), le second ensuite. Les deux jouent le même
/// signal à cet instant : la couture ne s'entend pas.
class Session {
public:
    /// `outStem` à la cadence du premier lecteur, `inStem` à celle du second (les mêmes si les cadences sont égales).
    Session(const Plan&, std::shared_ptr<const Stem> outStem, std::shared_ptr<const Stem> inStem, double inRate, double gainA, double gainB);
    /// Calcule la baisse de volume anticipée du mix (`Guard`), avant de brancher la session. `pcm` : le second titre, jusqu'à `Guard::needed`.
    bool protect(const Plan&, const float* pcm, long frames, double origin, double rate, const std::atomic<int32_t>* cancelled = nullptr);
    /// Fil audio du premier titre : `t` instant du mix du premier échantillon ; `gain` appliqué au rendu.
    void processOut(double t, float* l, float* r, int stride, int n, double rate, float gain);
    /// Fil audio du second titre : `t` instant du mix d'après la position du second titre.
    void processIn(double t, float* l, float* r, int stride, int n);
    /// Passe le relais au second lecteur à l'instant `at` du mix. `shift` : avance du premier lecteur sur le second (secondes),
    /// ramenée ensuite en douceur à `rest` (décalage propre au fichier du second, nul en général).
    void handOver(double at, double shift, double rest = 0) { shift_.store(shift, std::memory_order_relaxed); rest_.store(rest, std::memory_order_relaxed); seam_.store(at, std::memory_order_release); }
    /// Le premier titre se tait tout de suite (le second continue).
    void drop() { dropped_.store(true, std::memory_order_relaxed); }
    /// Mix abandonné avant l'entrée du second titre : le premier reprend sa lecture normale, en fondu.
    void release() { released_.store(true, std::memory_order_relaxed); }
    double seam() const { return seam_.load(std::memory_order_acquire); }
    double lastOut() const { return lastOut_.load(std::memory_order_relaxed); }
    double lastIn() const { return lastIn_.load(std::memory_order_relaxed); }
    double end() const { return mixer_.end(); }
    /// Le second titre arrive par la tête déjà rendue : son lecteur reste muet jusqu'à la couture (voir `Plan::head`).
    bool headed() const { return head_ != nullptr; }
    /// Un seul flux (Android) : le relais entre la tête et le vrai titre se fait à `hand`, sans second lecteur.
    void solo() { solo_ = true; }
    /// Retour au premier titre terminé, après `release`.
    bool returned() const { return back_ >= 1; }
    const double aLead, lead, bStart, hand, bHand;
    /// Seconde du second titre qui correspond à l'instant 0 du mix pour un lecteur à vitesse normale.
    const double bOrigin;
private:
    std::shared_ptr<const Stem> out_, head_; Mixer mixer_; float headRatio_, entered_ = 0; double gainA_, gainB_; double slip_ = 0; Limiter limiter_; bool solo_ = false; double inRate_, outRate_ = 0; float dropGain_ = 1, back_ = 0; double slid_ = 0; bool slidSet_ = false;
    std::atomic<double> seam_{std::numeric_limits<double>::infinity()}, shift_{0}, rest_{0}, lastOut_{-1e9}, lastIn_{-1e9}; std::atomic<bool> dropped_{false}, released_{false};
};

/// Branchement d'un lecteur. Les réglages viennent d'un seul fil (celui de l'app), `process` d'un autre.
class Deck {
public:
    ~Deck();
    /// Mix où ce titre part, ou nul.
    void setOut(std::shared_ptr<Session>);
    /// Mix où ce titre arrive, ou nul.
    void setIn(std::shared_ptr<Session>);
    /// Correction de sonie appliquée ici plutôt que par le volume du lecteur (suivie en 0,3 s, d'un coup avant le premier son).
    void setGain(double db) { gain_.store((float)fromDb(db), std::memory_order_relaxed); }
    /// Décalage entre les positions vues ici et celles du fichier analysé (mesuré par `measure`).
    void setLag(double s) { lag_.store(s, std::memory_order_relaxed); }
    /// Niveau du son vu ici par rapport au fichier : notre rendu prend le même (le volume du lecteur peut déjà y être).
    void setScale(double s) { scale_.store((float)s, std::memory_order_relaxed); }
    double lag() const { return lag_.load(std::memory_order_relaxed); }

    /// Format annoncé par le lecteur, avant le premier bloc.
    void prepare(double rate) { rate_.store(rate, std::memory_order_relaxed); }
    /// Fil audio. `position` : seconde du titre du premier échantillon ; NaN si inconnue (rien n'est alors modifié).
    void process(double position, float* l, float* r, int stride, int n, double rate);

    /// Position juste après le dernier bloc, NaN avant le premier.
    double position() const { return position_.load(std::memory_order_relaxed); }
    double rate() const { return rate_.load(std::memory_order_relaxed); }

    /// Écoute un court extrait pour mesurer le décalage avec le fichier. À rappeler pour recommencer.
    void listen() { filled_.store(0, std::memory_order_relaxed); listening_.store(1, std::memory_order_release); }
    bool heard() const { return listening_.load(std::memory_order_acquire) == 2; }
    /// Seconde du début de l'extrait.
    double heardAt() const { return probeAt_; }
    struct Measure { bool ok = false; double lag = 0, scale = 1, likeness = 0; };
    /// Compare l'extrait au fichier (`pcm` stéréo entrelacée commençant à `origin`).
    Measure measure(const float* pcm, long frames, double origin, double rate, double window) const;
private:
    struct Slot { std::atomic<Session*> live{nullptr}; std::shared_ptr<Session> held; };
    void set(Slot&, std::shared_ptr<Session>);
    void collect();
    static constexpr int kProbe = 12288;
    Slot out_, in_; std::vector<std::shared_ptr<Session>> retired_; std::atomic<uint32_t> busy_{0};
    std::atomic<float> gain_{1}, scale_{1}; std::atomic<double> lag_{0}, position_{std::numeric_limits<double>::quiet_NaN()}, rate_{0}; float applied_ = -1; double clock_ = std::numeric_limits<double>::quiet_NaN(); double bias_ = 0; bool chasing_ = false;
    std::atomic<int> listening_{0}, filled_{0}; std::array<float, kProbe> probe_{}; double probeAt_ = 0;
};

}  // namespace automix
