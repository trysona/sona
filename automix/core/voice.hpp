// Détection de la voix : YAMNet (Google, Apache 2.0), réduit aux classes vocales, exécuté sans bibliothèque.
#pragma once
#include <functional>
#include <cstddef>
#include <memory>
#include <vector>

namespace automix {

class VoiceNet {
public:
    /// `data` : contenu de `yamnet-voice.bin`. Nul si le fichier est illisible.
    static std::unique_ptr<VoiceNet> load(const void* data, size_t size);
    /// Présence d'une voix (0…1), une valeur toutes les 0,5 s, à partir d'un signal mono à 16 kHz.
    /// `rest` : appelé à chaque pas, pour laisser souffler le processeur.
    std::vector<float> curve(const std::vector<float>& mono, int steps, const std::function<void()>& rest = {}) const;
    /// Notes brutes des classes gardées pour un extrait de 0,975 s (tests).
    std::vector<float> scores(const float* wave) const;
    /// Une seule note à partir de celles-là (0 : seuil moyen).
    float weigh(const std::vector<float>& scores) const;
private:
    struct Layer { int kind, in, out, k, stride; std::vector<float> weights, bias; };
    std::vector<Layer> layers_; std::vector<float> mel_; int classes_ = 0;
};

}  // namespace automix
