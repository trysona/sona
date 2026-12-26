// Analyse musicale d'un titre : temps, mesures, phrases, énergie, voix, tonalité, début et fin.
#pragma once
#include <functional>
#include <memory>
#include <string>
#include <vector>

namespace automix {

/// À augmenter quand le résultat change : les analyses déjà enregistrées sont refaites.
constexpr int kAnalysisVersion = 2;
/// Pas des courbes (secondes).
constexpr double kStep = 0.5;

struct Key { int number = 0; bool minor = false; float confidence = 0; };  // number 0 : inconnue

enum class Ending { unknown, fade, cut, tail, silence };
enum class Opening { unknown, beat, ambient, voice };

struct Section { double time = 0; float strength = 0; };

struct Analysis {
    int version = kAnalysisVersion;
    double duration = 0, start = 0, end = 0;  // `start`, `end` : premier et dernier son
    double loudness = -14;                    // LUFS
    double bpm = 0; float tempoConfidence = 0; bool steady = false;
    int meter = 4; std::vector<double> beats; int downbeat = 0; float downbeatConfidence = 0;  // `downbeat` : indice du premier « 1 »
    int phrase = 0; float phraseConfidence = 0;  // `phrase` : première mesure (modulo 8) d'une phrase
    std::vector<float> loud, bass, mid, high, voice;  // une valeur par kStep ; dB sauf voix (0…1)
    std::vector<float> attack;                // force des attaques (batterie, basse frappée), une valeur par kStep
    bool voiceKnown = false;
    std::vector<Section> sections;
    Ending ending = Ending::unknown; double endingStart = 0; float endingConfidence = 0;
    Opening opening = Opening::unknown;
    Key key, introKey, outroKey;

    bool gridUsable(float min) const { return beats.size() > 16 && tempoConfidence >= min; }
    double barStart(int bar) const { size_t i = (size_t)(downbeat + bar * meter); return bar >= 0 && i < beats.size() ? beats[i] : -1; }
    int bars() const { return beats.empty() ? 0 : (int)((beats.size() - downbeat - 1) / meter); }
    std::string json() const;
    static bool parse(const std::string&, Analysis&);
};

const char* name(Ending);
const char* name(Opening);

/// Réseau qui reconnaît la voix (YAMNet) ; facultatif : sans lui, `voiceKnown` reste faux.
class VoiceNet;

class Analyzer {
public:
    Analyzer(double sampleRate, int channels, const VoiceNet* voice);
    ~Analyzer();
    void push(const float* interleaved, int frames);
    Analysis finish();
    /// Appelé régulièrement pendant `finish`, sur le même fil : à lui de dormir s'il le faut.
    void rest(std::function<void()>);
private:
    struct Impl; std::unique_ptr<Impl> p_;
};

}  // namespace automix
