// Le cerveau du mix : à partir de deux analyses, où, quand et comment enchaîner. Déterministe : mêmes entrées, même plan.
#pragma once
#include "analysis.hpp"
#include <array>

namespace automix {

enum class Style { soft, normal, energetic, automatic };  // `automatic` : d'après les deux titres, voir `suited`
const char* name(Style);
enum class Technique { none, fade, bassSwap, eq, filter, echoOut, reverbOut, loopOut, cut, dropSwap, ride };
constexpr int kTechniques = 11;
const char* name(Technique);
const char* label(Technique);  // en français, pour le journal de mix
Technique techniqueNamed(const std::string&);

/// Une ligne de paroles synchronisées. Une ligne vide marque la fin du chant.
struct Lyric { double time = 0; int length = 0; };

struct Request {
    Style style = Style::normal;
    bool sameAlbum = false, mixAlbums = false;   // `sameAlbum` : les deux titres se suivent sur l'album
    double from = 0;                             // position déjà atteinte dans le premier titre
    double gainA = 0, gainB = 0;                 // correction de sonie déjà appliquée par le lecteur (dB)
    Technique last = Technique::none;            // technique du mix précédent
    double lastLength = 0;                       // sa durée, en secondes : un mix court et un long alternent
    std::vector<Lyric> lyricsA, lyricsB;
    bool instrumentalA = false, instrumentalB = false;  // le service de paroles le dit instrumental
};

struct Point { double t; float v; };
/// Courbe d'automation : points reliés en douceur, valeur constante avant et après.
struct Lane { std::vector<Point> points; float at(double t) const; bool flat(float v) const { for (auto& p : points) if (p.v != v) return false; return true; } };
/// `a` : seconde du premier titre à jouer à l'instant `t` du mix. `jump` : reprise de boucle.
struct MapPoint { double t, a; bool jump = false; };

enum Param { aVolume, aLow, aMid, aHigh, aHighPass, aEcho, aReverb, bVolume, bLow, bMid, bHigh, makeUp, kParams };
extern const char* const kParamNames[kParams];
constexpr float kMute = -80;  // dB
constexpr double kHold = 8;    // la tête du second titre continue autant après `hand`, le temps d'accorder les deux lecteurs

struct Plan {
    Technique technique = Technique::none;
    Style style = Style::normal;   // style suivi, jamais `automatic`
    bool beatMatched = false;
    // Temps du mix : 0 = première seconde audible du second titre (`bStart` dans ce titre).
    double aLead = 0;     // position du premier titre où notre rendu remplace la lecture normale
    double aEntry = 0;    // position du premier titre quand le second entre
    double bStart = 0;    // position du second titre à son entrée
    double lead = 0;      // durée du rendu avant l'entrée du second (glissement de tempo)
    double length = 0;    // durée du mix après l'entrée du second
    double swap = 0;      // instant où le second prend le relais
    double tempo = 1;     // vitesse du premier titre pendant le mix
    double echoTime = 0;  // secondes
    std::vector<MapPoint> map;
    // Tête du second titre : rendue d'avance avec la fin du premier : les deux sont calés à l'échantillon, et elle peut changer
    // de vitesse ou se répéter. Absente si le premier fichier s'arrête trop tôt. Le lecteur du second ne démarre qu'à l'instant `hand`, à la seconde `bHand` : il est alors à sa vitesse d'origine.
    double hand = 0, bHand = 0;
    std::vector<MapPoint> head;   // `a` : seconde du second titre à jouer à l'instant `t`, de 0 à `hand` ; vide sans tête
    double headTempo = 1;         // vitesse du second titre à son entrée
    int introBars = 0, introTimes = 0;  // mesures d'intro répétées, nombre de passages en plus
    double ebbFrom = 0, ebbTo = 0; float ebb[3] = {0, 0, 0};  // reflux du passage emprunté vers le vrai début : graves, médiums, aigus (dB)
    int loopBars = 0;             // mesures du premier titre répétées à la sortie
    double left = 0;              // secondes de musique laissées quand le premier titre part avant sa fin
    double aAt(double t) const;   // position entendue du premier titre
    double bAt(double t) const;   // position entendue du second titre
    std::array<Lane, kParams> lanes;
    double score = 0; double bars = 0;
    std::array<float, 6> scores{};  // rythme, tonalité, énergie, phrases, durée, voix
    std::vector<std::string> reasons;
    std::vector<std::pair<std::string, double>> others;  // meilleures notes des autres techniques
    bool mixes() const { return technique != Technique::none; }
    std::string json() const;
    /// Passages du second titre à décoder : la suite normale (`from`, `to`), et le passage emprunté quand il est loin d'elle (sinon 0, 0).
    struct Needed { double from = 0, to = 0, farFrom = 0, farTo = 0; };
    Needed needed() const;
};

/// Demande lue depuis du JSON (ponts Swift et Kotlin, vecteurs de test).
bool parse(const std::string&, Request&);
/// Élan d'un titre, sur tout le titre et surtout du côté du mix. `punch` : attaques, graves et niveau, de 0 à 1. `life` : pareil, tempo
/// compris (un rock dense a peu d'attaques nettes sans être calme pour autant).
struct Drive { double punch, life; };
Drive drive(const Analysis&, bool outgoing);
/// Doux si l'un des deux titres est calme, énergique si les deux frappent, normal sinon.
Style suited(const Analysis& a, const Analysis& b);
Plan plan(const Analysis& a, const Analysis& b, const Request& r);

}  // namespace automix
