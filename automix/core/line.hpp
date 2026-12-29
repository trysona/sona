// Android : tout le son passe par une seule sortie. `Line` reçoit le son décodé des titres, l'un après l'autre, et rend un
// flux continu à cadence fixe : raccord sans blanc, fin du premier titre mêlée au second, sonie corrigée. Elle tient aussi la
// correspondance entre ce qui sort et la position dans les titres. Tout s'appelle depuis un seul fil (celui du lecteur).
#pragma once
#include "deck.hpp"
#include <deque>

namespace automix {

class Line {
public:
    enum State { idle, armed, gliding, mixing, finished, dropped };

    explicit Line(double rate) : rate_(rate) {}
    /// Saut ou arrêt : ce qui n'est pas sorti est oublié. Un mix pas encore commencé reste prêt.
    void flush();
    /// Le titre `id` commence. `offset` : seconde du lecteur qui correspond au début du titre.
    void stream(int64_t id, double offset);
    /// Format du son qui suit. `encoding` : constantes d'Android. `trimStart`, `trimEnd` : échantillons ajoutés par l'encodeur, à retirer.
    bool format(double rate, int channels, int encoding, int trimStart, int trimEnd);
    /// `time` : seconde du lecteur du premier échantillon.
    void push(const uint8_t* data, long frames, double time);
    /// Fin de la file : sort ce qui restait retenu.
    void finish();

    /// Son prêt, stéréo 16 bits. `outTime` : seconde de sortie de son premier échantillon.
    std::vector<int16_t>& out() { return out_; }
    double outTime() const { return outTime_; }
    void taken() { outTime_ += out_.size() / 2 / rate_; out_.clear(); }
    /// Seconde du lecteur entendue à la seconde de sortie `t`.
    double position(double t) const;

    void arm(std::shared_ptr<Session>, const Plan&, int64_t a, int64_t b, double lagA);
    /// Abandon : en fondu si le glissement est commencé.
    void disarm();
    void setGain(int64_t id, double db);
    State state() const { return state_; }
    /// Position du premier titre où sa lecture s'arrête, négative si aucune (rien ne sert de le décoder plus loin).
    double cut() const { return (state_ == armed || state_ == gliding) && !releasing_ ? cut_ : -1; }
    /// Position du second titre où il prend la suite, négative si aucune : ce qui précède n'a pas besoin d'être décodé.
    double into() const { return cut() < 0 ? -1 : session_->bHand; }
    double rate() const { return rate_; }
    /// Écoute du titre en cours, pour mesurer son décalage avec le fichier.
    Deck& ear() { return ear_; }
private:
    struct Segment { double out, item, offset; bool glide; };
    void emit(const float* x, long n);
    void drain(bool all);
    double rate_, outTime_ = 0; std::vector<int16_t> out_; std::deque<Segment> segments_;
    // Titre en cours.
    int64_t id_ = -1; double offset_ = 0, base_ = 0; long made_ = 0; bool started_ = false; double fed_ = 0; long gave_ = 0;
    double inRate_ = 0; int channels_ = 2, encoding_ = 2, trimStart_ = 0, trimEnd_ = 0; double expected_ = -1;
    std::vector<float> held_, block_, work_; std::unique_ptr<Resampler> left_, right_;
    // Mix.
    State state_ = idle; std::shared_ptr<Session> session_; Plan plan_; int64_t a_ = -1, b_ = -1; double lagA_ = 0, cut_ = 0, entry_ = 0; bool atCut_ = false, releasing_ = false;
    std::vector<std::pair<int64_t, float>> gains_; float gain_ = 1; uint32_t noise_ = 1; Deck ear_;
};

}  // namespace automix
