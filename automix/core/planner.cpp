#include "planner.hpp"
#include "dsp.hpp"
#include "json.hpp"

namespace automix {
namespace {

const char* const kNames[] = {"none", "fade", "bassSwap", "eq", "filter", "echoOut", "reverbOut", "loopOut", "cut", "dropSwap", "ride"};
const char* const kLabels[] = {"Enchaînement direct", "Fondu", "Échange de basses", "EQ progressif", "Filtre", "Sortie en écho", "Sortie en réverbération", "Boucle de sortie", "Coupe sur le temps", "Échange de drop", "Boucle qui rejoint le tempo"};

std::string text(const char* f, double a, double b = 0, double c = 0, double d = 0) { char s[200]; std::snprintf(s, sizeof s, f, a, b, c, d); for (char* p = s; *p; p++) if (*p == ',' && p > s && p[-1] >= '0' && p[-1] <= '9' && p[1] >= '0' && p[1] <= '9') *p = '.'; return s; }

// MARK: - Voix

/// Probabilité de chant par pas. Les paroles synchronisées font foi ; sinon le réseau, qui rate une voix sur dix : on garde un doute.
struct Voice {
    std::vector<float> p; bool certain = false; std::vector<std::pair<double, double>> z;  // lignes chantées
    Voice(const Analysis& a, const std::vector<Lyric>& lyrics, bool instrumental) : p(a.loud.size(), 0) {
        for (size_t i = 0; i < lyrics.size(); i++) {
            if (lyrics[i].length <= 0 || lyrics[i].time < 0 || lyrics[i].time > a.duration) continue;
            double d = clamp(1.0 + 0.075 * lyrics[i].length, 1.5, 8.0); double e = lyrics[i].time + d; if (i + 1 < lyrics.size() && lyrics[i + 1].time > lyrics[i].time) e = std::min(e, lyrics[i + 1].time);
            z.push_back({lyrics[i].time, e});
        }
        certain = z.size() >= 4;
        double ref = quantile(a.mid, 0.6);
        // Un réseau muet sur tout le titre ne prouve rien (instrumental, ou voix ratée) ; s'il a entendu une voix ailleurs, son silence compte.
        int heard = 0; for (float v : a.voice) heard += v > 0.5f; const float doubt = instrumental ? 0.05f : heard > 10 ? 0.15f : 0.35f;
        for (size_t i = 0; i < p.size(); i++) {
            float n = i < a.voice.size() ? a.voice[i] : 0, m = i < a.mid.size() ? a.mid[i] : -70;
            if (certain) p[i] = n > 0.6f ? 0.6f : n > 0.4f ? 0.3f : 0;
            else p[i] = n > 0.6f ? 0.95f : n > 0.4f ? 0.75f : n > 0.25f ? 0.4f : m > ref - 6 ? doubt : 0.1f;
        }
        if (certain) for (auto& s : z) for (int i = std::max(0, (int)((s.first - 0.1) / kStep)); i <= (int)((s.second - 0.05) / kStep) && i < (int)p.size(); i++) p[i] = 1;
    }
    double at(double t) const { int i = (int)(t / kStep); return t >= 0 && i < (int)p.size() ? p[i] : 0; }
    /// Vrai si aucune ligne n'est en cours en `t` : on peut y couper ou y reprendre sans hacher une phrase.
    bool between(double t) const { if (!certain) return at(t) < 0.5 && at(t - kStep) < 0.5; for (auto& s : z) if (s.first < t - 0.35 && s.second > t + 0.3) return false; return true; }
    /// Fin du dernier passage chanté (0 si aucun).
    double last(double before) const { for (int i = std::min((int)p.size(), (int)(before / kStep)); i-- > 0;) if (p[i] >= 0.5f && (certain || (i > 0 && p[i - 1] >= 0.5f))) return (i + 1) * kStep; return 0; }
    /// Fin du vrai chant : après elle, il ne reste que des mots isolés (« ad-libs », nom du producteur), qu'un DJ n'attend pas. Sinon `last`.
    double leadEnd(const Analysis& a, const std::vector<Lyric>& lyrics, double before) const {
        const double end = last(before); if (end <= 0) return end;
        auto net = [&](double t0, double t1) { double v = 0; int n = 0; for (int i = std::max(0, (int)(t0 / kStep)); i < (int)(t1 / kStep) && i < (int)a.voice.size(); i++, n++) v += a.voice[i]; return n ? v / n : 0; };
        if (!certain) {
            // Sans paroles : le réseau l'entend presque sans arrêt, puis presque plus.
            if (!a.voiceKnown) return end;
            double t = end; while (t > a.duration * 0.6 && !(net(t - 6, t) >= 0.7 && at(t - kStep) >= 0.75)) t -= kStep;
            return end - t >= 4 && end - t <= 35 && t > a.duration * 0.6 && net(t + 1, end) < 0.25 ? t : end;
        }
        std::vector<Lyric> l; for (auto& x : lyrics) if (x.length > 0 && x.time >= 0 && x.time < before) l.push_back(x);
        const int n = (int)l.size(); if (n < 12 || n != (int)std::count_if(z.begin(), z.end(), [&](auto& q) { return q.first < before; })) return end;
        double chars = 0, secs = 0; for (int i = 0; i < n * 3 / 4; i++) { chars += l[i].length; secs += z[i].second - z[i].first; } const double pace = chars / std::max(1.0, secs);
        double lead = end;
        for (int i = n - 1; i > 0 && n - i <= 8; i--) {
            if (l[i].length > 26 || l[i].time < a.duration * 0.6 || end - l[i].time > 35) break;
            double near = 0; for (int j = i; j < n && l[j].time < l[i].time + 8; j++) near += l[j].length; if (near / 8 > 0.5 * pace) break;
            const double e = z[i - 1].second; if (end - e >= 4 && net(e, end) < (a.voiceKnown ? 0.45 : -1)) lead = e;
        }
        return lead;
    }
    double first(double after) const { for (int i = std::max(0, (int)(after / kStep)); i < (int)p.size(); i++) if (p[i] >= 0.5f && (certain || (i + 1 < (int)p.size() && p[i + 1] >= 0.5f))) return i * kStep; return 1e9; }
};

/// Part du chant restant après `t` qui a déjà été entendue : des suites de lignes de même longueur et de même rythme (un refrain).
struct Heard {
    std::vector<double> times, part;
    Heard(const std::vector<Lyric>& all) {
        std::vector<Lyric> l; for (auto& x : all) if (x.length > 0) l.push_back(x);
        const int n = std::min(400, (int)l.size()); times.resize(n); part.assign(n + 1, 0); for (int i = 0; i < n; i++) times[i] = l[i].time;
        auto same = [&](int i, int j) { return std::abs(l[i].length - l[j].length) <= 1; };
        for (int k = 1; k < n; k++) {
            std::vector<char> seen(n, 0);
            for (int i = 0; i < k; i++) for (int j = k; j < n; j++) { int m = 0; while (i + m < k && j + m < n && same(i + m, j + m) && (!m || std::fabs((times[j + m] - times[j]) - (times[i + m] - times[i])) < 0.6)) m++; if (m >= 3 || (m >= 2 && j + m == n)) for (int q = 0; q < m; q++) seen[j + q] = 1; }
            int c = 0; for (int j = k; j < n; j++) c += seen[j]; part[k] = (double)c / (n - k);
        }
    }
    double after(double t) const { size_t k = std::lower_bound(times.begin(), times.end(), t - 0.35) - times.begin(); return k < times.size() ? part[k] : 1; }
};

double curve(const std::vector<float>& c, double t) { int i = (int)(t / kStep); return i >= 0 && i < (int)c.size() ? c[i] : -70; }
double level(const std::vector<float>& c, double from, double to) { double s = 0; int n = 0; for (double t = from; t < to; t += kStep) { double v = curve(c, t); if (v > -69) { s += std::pow(10, v / 10); n++; } } return n ? 10 * std::log10(s / n) : -70; }

// MARK: - Grille

/// La grille d'un titre, éventuellement lue au double ou à la moitié du tempo.
struct Grid {
    std::vector<double> beats; int down = 0, meter = 4, phrase = 0; float phraseConfidence = 0;
    static Grid of(const Analysis& a, double factor) {
        Grid g; g.meter = a.meter; g.phraseConfidence = a.phraseConfidence;
        if (factor == 2) { for (size_t i = 0; i < a.beats.size(); i++) { g.beats.push_back(a.beats[i]); if (i + 1 < a.beats.size()) g.beats.push_back((a.beats[i] + a.beats[i + 1]) / 2); } g.down = a.downbeat * 2 % 4; g.phrase = (a.phrase * 2 + (a.downbeat * 2 - g.down) / 4) % 8; }
        else if (factor == 0.5) { int s = a.downbeat % 2; for (size_t i = s; i < a.beats.size(); i += 2) g.beats.push_back(a.beats[i]); int odd = a.phrase % 2; g.down = (a.downbeat - s) / 2 + odd * 2; if (g.down >= 4) g.down -= 4, g.phrase = ((a.phrase - odd) / 2 + 1) % 8; else g.phrase = (a.phrase - odd) / 2 % 8; }
        else { g.beats = a.beats; g.down = a.downbeat; g.phrase = a.phrase; }
        return g;
    }
    int bars() const { return beats.size() > (size_t)down + 1 ? (int)((beats.size() - down - 1) / meter) + 1 : 0; }
    int index(int bar) const { return down + bar * meter; }
    double period(int i) const { int n = (int)beats.size(), l = clamp(i - 8, 0, std::max(0, n - 17)), h = std::min(n - 1, l + 16); return h > l ? (beats[h] - beats[l]) / (h - l) : 0.5; }
    /// Temps du battement `i`, prolongé au-delà des bords.
    double time(int i) const { int n = (int)beats.size(); return i < 0 ? beats[0] + i * period(0) : i >= n ? beats[n - 1] + (i - n + 1) * period(n - 1) : beats[i]; }
};

/// À quel point une mesure est un début de phrase (0…1).
double boundary(const Analysis& a, const Grid& g, int bar, double t) {
    double s = 0, bl = g.period(g.index(bar)); for (auto& x : a.sections) if (std::fabs(x.time - t) < 0.6 * bl) s = std::max(s, (double)x.strength);
    int q = ((bar - g.phrase) % 8 + 8) % 8; double parity = q == 0 ? 1 : q == 4 ? 0.7 : q % 2 == 0 ? 0.3 : 0; double c = 0.5 + 0.5 * g.phraseConfidence;
    if (t < a.start + (bar == 0 ? g.meter + 0.2 : 1.2) * bl) s = std::max(s, 0.8);
    return clamp(0.6 * parity * c + 0.55 * s, 0.0, 1.0);
}

/// Distance sur la roue de Camelot : 0 identique, 1 voisine… 7 au pire.
int distance(const Key& a, const Key& b) { int d = std::abs(a.number - b.number); d = std::min(d, 12 - d); return d + (a.minor != b.minor ? 1 : 0); }
double harmony(const Key& a, const Key& b, double cents) {
    if (!a.number || !b.number) return 0.6;
    int d = distance(a, b); double s = d == 0 ? 1 : d == 1 ? 0.92 : d == 2 ? 0.6 : d == 3 ? 0.4 : 0.2; (void)cents;
    double c = std::min(1.0, 2.2 * std::min(a.confidence, b.confidence)); return 0.6 + (s - 0.6) * c;
}

// MARK: - Automations

void fadeOut(Lane& l, double t0, double t1, float from = 0) { l.points.push_back({t0, from}); for (int i = 1; i < 10; i++) { double x = i / 10.0; l.points.push_back({t0 + (t1 - t0) * x, std::max(kMute, (float)(from + 20 * std::log10(std::cos(x * kPi / 2))))}); } l.points.push_back({t1, kMute}); }
void fadeIn(Lane& l, double t0, double t1, float to = 0) { l.points.push_back({t0, kMute}); for (int i = 1; i < 10; i++) { double x = i / 10.0; l.points.push_back({t0 + (t1 - t0) * x, std::max(kMute, (float)(to + 20 * std::log10(std::sin(x * kPi / 2))))}); } l.points.push_back({t1, to}); }
void line(Lane& l, double t, float v) { l.points.push_back({t, v}); }

/// `tempo` : écart que le premier titre rattrape seul ; `wide` : écart partagé, quand le second change aussi de vitesse.
/// `leave` : secondes de musique qu'on peut laisser quand le premier titre part avant sa fin ; `share` : part du titre à avoir jouée.
struct Limits { double tempo, wide, minBars, maxBars, minConfidence; bool filter, echo, loop, cut, drop; double leave, share; };
Limits limits(Style s) {
    if (s == Style::soft) return {0.035, 0.05, 8, 24, 0.6, false, false, false, false, false, 0, 1};
    if (s == Style::energetic) return {0.06, 0.16, 2, 32, 0.5, true, true, true, true, true, 50, 0.75};
    return {0.05, 0.16, 4, 32, 0.55, true, true, true, false, false, 40, 0.78};
}

/// Une grille fixe est vérifiée sur tout le titre : dès 0,7, elle est juste (aucune erreur sur les titres fabriqués dont on connaît le tempo).
double trust(const Analysis& a) { return a.steady && a.tempoConfidence >= 0.7f ? std::max(0.9, (double)a.tempoConfidence) : a.tempoConfidence; }

struct Candidate {
    Technique technique = Technique::none; double score = -9; bool matched = false;
    int ia = 0, ib = 0, in = 0, out = 0;       // battements d'alignement, durées avant et après (battements)
    double entry = 0, length = 0, swap = 0;    // sans calage : position d'entrée dans A, durée, relais
    double factor = 1; int loop = 0;           // battements bouclés
    int pre = 0;                               // boucle jouée avant le relais, sous l'entrée du second (battements)
    bool bed = false, lean = false;            // intro très douce : la boucle, baissée, la porte jusqu'à l'entrée de la batterie ; `lean` : sa batterie seule
    int src = -1, turn = 0;                    // boucle qui change de tempo : premier battement répété, durée du changement (battements)
    bool left = false;                         // part avant la fin du titre
    double open = 0, mute = 0;                 // boucle qui change de tempo : première seconde entendue du second titre, et temps qu'il joue muet avant elle
    bool relay = false, keep = false;          // entrée sous les dernières phrases ; batterie du premier gardée jusqu'à la reprise du second
    double reach = 0;                          // secondes du second titre portées par la tête (0 : pas de tête)
    std::array<float, 6> s{};
};

/// Le second titre précédé d'un de ses passages sans voix, joué `times` fois : `at` son entrée, `src` et `length` le passage, `cut` ce que la levée
/// du titre prend à la fin du dernier tour. Le vrai début tombe ainsi sur un premier temps.
struct Extended {
    int bars = 0, times = 0, first = 0; double at = 0, src = 0, length = 0, cut = 0;
    double added() const { return times ? times * length - cut : 0; }
    double real(double t) const { return !times || t < at ? t : t < at + added() ? src + std::fmod(t - at, length) : t - added(); }
    /// Première seconde où l'on est de nouveau dans le déroulé normal du titre.
    double end() const { return times ? at + added() : 0; }
};

/// Analyse du titre ainsi prolongé : le planificateur ne voit qu'un titre ordinaire à l'intro plus longue.
Analysis extend(const Analysis& b, const Extended& e) {
    Analysis x = b; const double add = e.added(); x.duration += add; x.end += add; x.endingStart += add; x.start = e.at > 0 ? e.at + 0.1 + 1e-9 : 0;  // `solve` en retire autant : la tête part pile sur la boucle, sans lire l'instant d'avant
    // La boucle garde ses temps jusqu'au premier de la vraie intro : un titre qui part juste avant un temps non repéré en perdrait un.
    double one = 1e9; for (double t : b.beats) if (t > e.at - 0.1) { one = t + add - 0.5 * e.length / (e.bars * b.meter); break; }
    const int n = e.bars * b.meter; std::vector<double> v; for (int k = 0; k < e.times; k++) for (int i = 0; i < n; i++) { const double t = e.at + k * e.length + b.beats[e.first + i] - e.src; if (t < one) v.push_back(t); }
    for (double t : b.beats) if (t > e.at - 0.1) v.push_back(t + add);
    x.beats = v; x.downbeat = 0; x.phrase = (b.phrase + e.bars * e.times) % 8; x.sections.clear(); for (int k = 1; k < e.times; k++) x.sections.push_back({e.at + k * e.length, 0.7f}); x.sections.push_back({e.end() + e.cut, 0.8f});
    for (auto& s : b.sections) if (s.time + add > e.end() + e.cut + 1) x.sections.push_back({s.time + add, s.strength});
    for (auto c : {&Analysis::loud, &Analysis::bass, &Analysis::mid, &Analysis::high, &Analysis::voice, &Analysis::attack}) { auto& from = b.*c; auto& to = x.*c; if (from.empty()) continue; to.resize(from.size() + (size_t)std::lround(add / kStep)); for (size_t i = 0; i < to.size(); i++) to[i] = from[std::min(from.size() - 1, (size_t)(e.real(i * kStep) / kStep))]; }
    return x;
}

/// Une boucle répète aussi ses trous : là où les basses ou la musique s'arrêtent plus d'une seconde, on croit que le son se coupe.
/// `gap` : plus long silence permis dans les basses, en secondes.
bool whole(const Analysis& A, double a0, double a1, double gap = 1.1) {
    std::vector<float> lo, all; for (double t = a0; t < a1 - 0.1; t += kStep) { lo.push_back((float)curve(A.bass, t)); all.push_back((float)curve(A.loud, t)); }
    if (lo.size() < 4) return false; const double low = quantile(lo, 0.6), full = quantile(all, 0.6); int a = 0, b = 0;
    // Deux tours d'affilée : un trou à cheval sur la reprise compte aussi.
    for (size_t i = 0; i < 2 * lo.size(); i++) { a = lo[i % lo.size()] < low - 7 ? a + 1 : 0; b = all[i % all.size()] < full - 6 ? b + 1 : 0; if (a * kStep > gap || b * kStep > 0.9) return false; }
    return true;
}

Plan solve(const Analysis& A, const Analysis& B, const Request& r, const Extended& ext);
Plan planned(const Analysis& A, const Analysis& B, const Request& r);

/// Avance donnée aux effets (0 mesures répétées, 1 départ avant la fin) quand ils valent presque le mix simple : deux paires sur trois environ,
/// toujours les mêmes, pour qu'ils surprennent sans devenir une habitude. Les conditions de propreté, elles, ne changent jamais.
double taste(const Analysis& A, const Analysis& B, Style s, int effect) { const double x = A.duration * (effect ? 5.77 : 7.31) + B.duration * (effect ? 2.39 : 3.17) + A.bpm * 1.93; return x - std::floor(x) < (s == Style::energetic ? 0.8 : 0.65) ? 0.10 : 0; }

/// Durée visée du mix, en secondes : un court, un long, en alternance. Au premier, les deux titres en décident.
double wanted(const Analysis& A, const Analysis& B, const Request& r) {
    if (r.style == Style::soft) return 18;
    const double x = A.duration * 3.71 + B.duration * 5.13 + B.bpm * 0.77; const bool brief = r.lastLength > 0 ? r.lastLength > 12.5 : x - std::floor(x) < 0.5; return brief ? 9 : 17;
}
double longest(double wish) { return wish < 12 ? 13 : wish + 5; }

}  // namespace

const char* const kParamNames[kParams] = {"aVolume", "aLow", "aMid", "aHigh", "aHighPass", "aEcho", "aReverb", "bVolume", "bLow", "bMid", "bHigh", "makeUp"};
const char* name(Technique t) { return kNames[(int)t]; }
const char* name(Style s) { return s == Style::soft ? "soft" : s == Style::energetic ? "energetic" : s == Style::automatic ? "auto" : "normal"; }
const char* label(Technique t) { return kLabels[(int)t]; }
Technique techniqueNamed(const std::string& s) { for (int i = 0; i < kTechniques; i++) if (s == kNames[i]) return (Technique)i; return Technique::none; }

float Lane::at(double t) const {
    if (points.empty()) return 0;
    if (t <= points.front().t) return points.front().v;
    if (t >= points.back().t) return points.back().v;
    size_t i = 1; while (points[i].t < t) i++;
    auto& p = points[i - 1]; auto& q = points[i]; double d = q.t - p.t; return d <= 0 ? q.v : (float)(p.v + (q.v - p.v) * smoothstep((t - p.t) / d));
}

double Plan::aAt(double t) const {
    if (map.empty()) return aEntry + t;
    if (t <= map.front().t) return map.front().a + t - map.front().t;
    size_t i = 1; while (i < map.size() && map[i].t <= t) i++;
    if (i >= map.size()) return map.back().a + t - map.back().t;
    auto& p = map[i - 1]; auto& q = map[i]; return q.t > p.t ? p.a + (q.a - p.a) * (t - p.t) / (q.t - p.t) : q.a;
}

Plan::Needed Plan::needed() const {
    Needed n; double from = bStart, to = std::max(bAt(length) + 3.2, head.empty() ? 0 : bHand + kHold + 0.6); size_t real = 0; for (size_t i = 0; i < head.size(); i++) if (head[i].jump) real = i;
    if (introTimes == 0 || real == 0) { for (auto& m : head) { from = std::min(from, m.a); to = std::max(to, m.a + 0.6); } }
    else {
        // Après le dernier saut, le titre se lit normalement ; avant, c'est le passage emprunté.
        double lo = 1e18, hi = 0; for (size_t i = 0; i < real; i++) { lo = std::min(lo, head[i].a); hi = std::max(hi, head[i].a); }
        from = head[real].a; to = std::max(bHand + kHold + 0.6, (length > head[real].t ? bAt(length) : bHand) + 3.2); for (size_t i = real; i < head.size(); i++) { from = std::min(from, head[i].a); to = std::max(to, head[i].a + 0.6); }
        if (lo - 0.6 > to + 5) { n.farFrom = lo - 0.6; n.farTo = hi + 0.6; } else { from = std::min(from, lo); to = std::max(to, hi + 0.6); }
    }
    n.from = std::max(0.0, from - 0.6); n.to = to; return n;
}

double Plan::bAt(double t) const {
    if (head.empty()) return bStart + t;
    if (t >= hand) return bHand + t - hand;
    if (t <= 0) return bStart + t;
    size_t i = 1; while (i + 1 < head.size() && head[i].t <= t) i++;
    auto& p = head[i - 1]; auto& q = head[i]; return q.t > p.t ? p.a + (q.a - p.a) * (t - p.t) / (q.t - p.t) : q.a;
}

Drive drive(const Analysis& a, bool outgoing) {
    const int n = (int)std::min({a.attack.size(), a.loud.size(), a.bass.size()}), i0 = clamp((int)(a.start / kStep), 0, n), i1 = clamp((int)(a.end / kStep), i0, n);
    if (i1 - i0 < 40) return {0.5, 0.5};
    const double ref = quantile(std::vector<float>(a.loud.begin() + i0, a.loud.begin() + i1), 0.6);
    auto mean = [&](int from, int to) { double s = 0; int k = 0; for (int i = from; i < to; i++) if (a.loud[i] > ref - 12) { s += a.attack[i]; k++; } return k ? s / k : -1; };
    std::vector<float> low; for (int i = i0; i < i1; i++) if (a.loud[i] > ref - 12) low.push_back(a.bass[i] - a.loud[i]);
    const int near = std::min(i1 - i0, (int)(60 / kStep)); const double all = mean(i0, i1), side = outgoing ? mean(i1 - near, i1) : mean(i0, i0 + near);
    const double hit = clamp(((side < 0 ? all : 0.5 * (all + side)) - 0.7) / 1.3, 0.0, 1.0), level = 0.25 * clamp((a.loudness + 14) / 6, 0.0, 1.0);
    // Une guitare grattée attaque aussi fort qu'une batterie, mais sans graves.
    const double deep = 0.25 + 0.75 * clamp((quantile(low, 0.5) + 16) / 8, 0.0, 1.0), pace = a.tempoConfidence >= 0.6f ? 0.25 * clamp((a.bpm - 75) / 45, 0.0, 1.0) : 0;
    return {std::min(1.0, hit + level) * deep, (hit + level + pace) * deep};
}

Style suited(const Analysis& A, const Analysis& B) {
    const Drive a = drive(A, true), b = drive(B, false);
    return std::min(a.life, b.life) < 0.3 ? Style::soft : std::min(a.punch, b.punch) >= 0.6 && a.punch + b.punch >= 1.4 ? Style::energetic : Style::normal;
}

Plan plan(const Analysis& A, const Analysis& B, const Request& asked) {
    if (asked.style == Style::automatic) {
        Request q = asked; q.style = suited(A, B); Plan p = plan(A, B, q);
        if (p.mixes()) p.reasons.push_back(q.style == Style::soft ? "Style doux : l'un des deux titres est calme." : q.style == Style::energetic ? "Style énergique : les deux titres frappent fort." : "Style normal.");
        return p;
    }
    Plan p = planned(A, B, asked); p.style = asked.style; return p;
}

namespace {
Plan planned(const Analysis& A, const Analysis& B, const Request& r) {
    Plan best = solve(A, B, r, {});
    // Pour jouer vraiment ensemble, il faut de l'instrumental : quand le second titre n'en a pas assez au début, un de ses passages sans voix tourne
    // sous la fin du premier, puis le titre démarre, entier.
    const Limits lim = limits(r.style); const int first = B.downbeat, M = B.meter;
    if (!lim.loop || B.end - B.start < 60 || (r.sameAlbum && !r.mixAlbums) || M < 3 || !B.steady || trust(B) < 0.85 || B.downbeatConfidence < 0.7f || trust(A) < 0.8 || (int)B.beats.size() < first + 12 * M) return best;
    const double b0 = B.beats[first], bar = (B.beats[first + 4 * M] - b0) / 4, at = B.start > 0.25 ? std::max(0.0, B.start - 0.1) : 0; if (b0 - at > 1.1 * bar + 0.1) return best;
    const Voice v(B, r.lyricsB, r.instrumentalB); const double ref = quantile(B.loud, 0.6), low = quantile(B.bass, 0.6), opens = std::min(level(B.loud, b0, b0 + bar), level(B.loud, b0 + bar, b0 + 2 * bar));  // un début presque muet après un passage plein sonne comme une coupure
    struct Loop { int first, bars; double note; }; std::vector<Loop> loops;
    for (int bars : {4, 2, 1}) {
        if (bars * bar < 3) continue;
        for (int q = 0; ; q++) {
            const int i = first + q * M; if (i + bars * M >= (int)B.beats.size()) break; const double x0 = B.beats[i], x1 = B.beats[i + bars * M]; if (x1 > B.end - 0.5) break;
            const double loud = level(B.loud, x0, x1), bass = level(B.bass, x0, x1); bool clean = loud > ref - 14 && whole(B, x0, x1, bass < low - 12 ? 99 : 2.1) && std::fabs(level(B.loud, x0, (x0 + x1) / 2) - level(B.loud, (x0 + x1) / 2, x1)) < 4;  // les basses du premier titre portent une intro qui n'en a pas
            for (double t = x0; t < x1 - 0.1 && clean; t += kStep) clean = v.at(t) < 0.5;
            if (!clean) continue;
            // De préférence le début lui-même, sinon un passage qui a ses basses, sans que le vrai début paraisse vide après lui.
            loops.push_back({i, bars, (q ? -0.03 - 0.0005 * std::min(60.0, x0 - b0) : 0) - (bars == 2 ? 0.03 : bars == 1 ? 0.05 : 0) - (q % 4 ? 0.01 : 0) - 0.006 * clamp(low - 3 - bass, 0.0, 10.0) - 0.015 * clamp(loud - opens - 5, 0.0, 8.0) - 0.06 * clamp(loud - opens - 13, 0.0, 6.0)});
        }
    }
    std::stable_sort(loops.begin(), loops.end(), [](auto& a, auto& b) { return a.note > b.note; }); if (loops.size() > 2) loops.resize(2);
    const double most = longest(wanted(A, B, r));
    for (auto& l : loops) for (int total : {2, 4, 8, 16}) {
        if (total % l.bars || total * bar < 5 || total * bar > most - 1) continue;
        Extended e; e.bars = l.bars; e.times = total / l.bars; e.first = l.first; e.at = at; e.src = B.beats[l.first]; e.length = B.beats[l.first + l.bars * M] - e.src; e.cut = b0 - at; Request q = r;
        const Analysis x = extend(B, e); if (std::fabs(x.beats[std::min((size_t)(total * M), x.beats.size() - 1)] - (b0 + e.added())) > 0.02) continue;
        for (auto& w : q.lyricsB) w.time += e.added();
        Plan p = solve(A, x, q, e); if (p.beatMatched && !p.head.empty() && p.score + l.note > best.score + 0.02) { best = p; best.score += l.note; }
    }
    return best;
}

Plan solve(const Analysis& A, const Analysis& B, const Request& r, const Extended& ext) {
    Plan out; const Limits lim = limits(r.style);
    auto stop = [&](const std::string& why) { out = Plan(); out.aLead = out.aEntry = A.duration; out.reasons.push_back(why); return out; };
    if (r.sameAlbum && !r.mixAlbums) return stop("Album écouté dans l'ordre : pas de mix.");
    double lenA = A.end - A.start, lenB = B.end - B.start;
    if (A.loud.empty() || B.loud.empty() || A.duration <= 0) return stop("Analyse absente : pas de mix.");
    if (lenA < 40 || lenB < 40) return stop("Titre trop court : pas de mix.");
    const Voice va(A, r.lyricsA, r.instrumentalA), vb(B, r.lyricsB, r.instrumentalB);
    const double refA = quantile(std::vector<float>(A.loud.begin() + (int)(A.start / kStep), A.loud.end()), 0.6), refB = quantile(B.loud, 0.6), fullB = quantile(B.bass, 0.6) - 9;
    // Intro discrète du second titre : relevée sous le premier, elle s'entend, puis revient à son niveau au relais.
    auto lift = [&](double from, double to) { return to - from < 4 ? 0.0 : clamp(refB - 5 - level(B.loud, from, to), 0.0, 5.0); };

    // Morceau caché : après un long silence, la musique qui revient est jouée en entier ; on ne mixe qu'à la vraie fin.
    double resumed = 0; { int run = 0; for (double t = A.start + lenA * 0.3; t < A.end; t += kStep) { bool q = curve(A.loud, t) < -52; if (!q && run >= 12) resumed = t + 4; run = q ? run + 1 : 0; } }

    // Ce qui compte encore dans A : jusqu'à la fin, ou jusqu'au début d'un fondu déjà présent dans l'enregistrement.
    const bool fades = A.ending == Ending::fade && A.endingConfidence >= 0.3f;
    double quiet = A.end, meet = A.end; if (fades) for (double t = A.end; t > A.endingStart; t -= kStep) { if (curve(A.loud, t) < refA - 11) quiet = t; if (curve(A.loud, t) < refA - 5) meet = t; }
    const double contentEnd = fades ? quiet : A.ending == Ending::tail ? std::min(A.end, A.endingStart + 0.5) : A.end;
    const double voiceEnd = va.last(contentEnd), leadEnd = va.leadEnd(A, r.lyricsA, contentEnd), voiceIn = vb.first(B.start);
    double bStart = B.start > 0.25 ? std::max(0.0, B.start - 0.1) : 0;  // silence de tête sauté, jamais de musique
    const double from = std::max({r.from, A.start + lenA * 0.5, resumed});
    if (r.from > A.end - 2.5) return stop("Trop tard pour préparer un mix.");
    const double perLoss = r.style == Style::soft ? 1.0 / 30 : r.style == Style::energetic ? 1.0 / 70 : 1.0 / 45;
    /// Musique de A jamais entendue si A se tait en `t` (secondes, pondérées par le niveau) ; et chant coupé.
    std::vector<double> lost(A.loud.size() + 1, 0), sung(A.loud.size() + 1, 0), lead(A.loud.size() + 1, 0);
    for (int i = (int)A.loud.size(); i-- > 0;) { double t = i * kStep; bool in = t < contentEnd; lost[i] = lost[i + 1] + (in ? kStep * clamp((A.loud[i] - (refA - 14)) / 10, 0.0, 1.0) : 0); sung[i] = sung[i + 1] + (in && va.p[i] >= 0.5f ? kStep : 0); lead[i] = lead[i + 1] + (in && t < leadEnd && va.p[i] >= 0.5f ? kStep : 0); }
    auto after = [&](const std::vector<double>& c, double t) { int i = clamp((int)(t / kStep + 0.999), 0, (int)c.size() - 1); return c[i]; };
    auto energyScore = [&](double ta, double tb, double span) { double d = level(B.loud, tb, tb + span) + r.gainB - level(A.loud, ta - span, ta) - r.gainA; return clamp(d < 0 ? 1 - std::max(0.0, -d - 3) / 9 : 1 - std::max(0.0, d - 5) / 11, 0.0, 1.0); };

    // Partir avant la fin, à la charnière d'une partie : jamais au milieu d'une phrase ni sur un passage calme,
    // et de préférence quand la suite a déjà été entendue.
    const Heard heard(va.certain && lim.leave > 0 ? r.lyricsA : std::vector<Lyric>()); const double mood = taste(A, B, r.style, 0), early = lim.leave > 0 ? taste(A, B, r.style, 1) : 0;
    auto leaving = [&](double t, double ba, bool sure) {
        const double rest = contentEnd - t; if (!va.certain || !sure || ba < 0.7 || rest > lim.leave || t - A.start < std::max(75.0, lim.share * lenA) || !va.between(t) || level(A.loud, t - 6, t) < refA - 4 || heard.after(t) < 0.6) return 9.0;
        return 0.0015 * rest + 0.10 * (1 - heard.after(t)) - early;
    };

    // La mesure qui suit le dernier mot chanté est une vraie charnière, même hors des groupes de huit.
    auto after1 = [&](const Grid& g, int q, double t, double end) { return end > 0 && t > end - 0.5 && g.time(g.index(q - 1)) < end - 0.5; };
    auto hinge = [&](const Grid& g, int q, double t) { const double b = boundary(A, g, q, t); return va.certain && after1(g, q, t, voiceEnd) ? std::max(b, 0.7) : b; };

    // Les basses d'une boucle doivent valoir celles qu'on vient d'entendre.
    auto whole = [&](double a0, double a1) {
        std::vector<float> lo; for (double t = a0; t < a1 - 0.1; t += kStep) lo.push_back((float)curve(A.bass, t));
        return ::automix::whole(A, a0, a1) && quantile(lo, 0.6) > quantile(std::vector<float>(A.bass.begin() + clamp((int)((a0 - 16) / kStep), 0, (int)A.bass.size() - 1), A.bass.begin() + clamp((int)(a0 / kStep) + 1, 1, (int)A.bass.size())), 0.6) - 7;
    };
    // Quand le second titre chante, le premier s'en va : secondes de trop s'il se tait `t` secondes après l'entrée du second.
    const double words = voiceIn < 1e8 && (vb.certain || B.voiceKnown) ? std::max(0.0, voiceIn - bStart) : 1e9;
    auto stays = [&](double t, double swap) { return std::max(0.0, t - std::max(swap, words) - (words < 4 ? 4.5 : 3.0)); };

    std::vector<Candidate> best(kTechniques); for (int i = 0; i < kTechniques; i++) best[i].technique = (Technique)i;
    auto offer = [&](Candidate c, Technique t, double score) { c.technique = t; c.score = score; if (score > best[(int)t].score + 1e-9) best[(int)t] = c; };

    // MARK: Mix calés sur les temps
    // Un son martelé (claps, stab) passe souvent pour une voix : sans paroles, on n'y croit qu'à moitié.
    auto sample = [&](double t) { return !vb.certain && curve(B.attack, t) > 2.2 && curve(B.voice, t) < 0.9 ? 0.5 : 1.0; };
    // Le vrai chant du second titre, quand on n'a pas ses paroles : une voix qui tient quatre secondes, pas un cri ni un effet.
    double steadyVoice = vb.certain ? voiceIn : 1e9; if (!vb.certain && B.voiceKnown) for (double t = bStart; t < bStart + 40 && steadyVoice > 1e8; t += kStep) { double v = 0; for (double x = t; x < t + 4; x += kStep) v += curve(B.voice, x); if (v * kStep / 4 >= 0.85) steadyVoice = t; }
    /// Le second titre repart à cet endroit (caisses ou aigus qui reviennent après un passage calme), et le premier y a encore une batterie sans voix :
    /// il la garde jusque-là, au lieu de s'effacer dans le creux.
    auto held = [&](double from, double back, double a0, double a1, double bar) {
        if (back - from < 3.5 || back > steadyVoice + 3.5 || level(B.loud, back, back + 2 * bar) < refB - 4 || level(B.loud, from, back) < refB - 9) return false;  // passage presque muet, ou pas de vraie reprise : on entendrait un trou
        const double before = back - 2 * bar; if (level(B.high, back, back + 2 * bar) - level(B.high, before, back - 0.3) < 3.5 && level(B.loud, back, back + 2 * bar) - level(B.loud, before, back - 0.3) < 2.5) return false;
        double hits = 0, talk = 0; int n = 0; for (double t = std::max(a0, a1 - 2 * bar); t < a1 - 0.1; t += kStep, n++) { hits += curve(A.loud, t) > refA - 8 ? std::max(0.0, curve(A.attack, t)) : 0; talk += curve(A.voice, t); }
        return n > 3 && hits / n >= 1.3 && talk / n < 0.45 && a0 > leadEnd - 3.5;
    };
    bool grids = A.gridUsable((float)lim.minConfidence) && B.gridUsable((float)lim.minConfidence) && A.meter == B.meter;
    double tempoGap = 1; Grid gb = grids ? Grid::of(B, 1) : Grid(); double harm = harmony(A.outroKey.confidence > 0.15f ? A.outroKey : A.key, B.introKey.confidence > 0.15f ? B.introKey : B.key, 0);
    double factorUsed = 1;
    if (grids) {
        double pb = gb.period(gb.index(4)), pa = Grid::of(A, 1).period((int)A.beats.size() - 12), bestGap = 9;
        for (double f : {1.0, 2.0, 0.5}) { if (f != 1 && A.meter != 4) continue; double gap = std::fabs(pa / f / pb - 1); if (gap < bestGap - 0.005) { bestGap = gap; factorUsed = f; } }
        tempoGap = bestGap;
        // Tempo lu à la moitié (drill, trap) : une « mesure » en vaut deux. On compte au double, sinon la voix qui entre au milieu
        // de l'une d'elles serait inaccessible. La caisse claire tombe pareil dans les deux moitiés.
        if (pb > 0.70 && B.meter == 4 && factorUsed != 2) { gb = Grid::of(B, 2); factorUsed *= 2; }
    }
    const float bars4 = std::min(A.downbeatConfidence, B.downbeatConfidence);
    // Tempo joué et premiers temps douteux : on pourrait tomber à contretemps, on ne cale pas.
    if (grids && tempoGap <= lim.wide && bars4 >= (A.steady && B.steady ? 0.25f : 0.4f)) {
        Grid ga = Grid::of(A, factorUsed); double conf = std::min(trust(A), trust(B));
        // Mesure où le second titre se met à chanter : le premier temps juste après la première syllabe si elle est prise en levée.
        // C'est là qu'on attend le relais : le premier s'efface, la voix du second tombe pile.
        int sings = -1; if (voiceIn < 1e8 && (vb.certain || B.voiceKnown)) { for (int k = 0; k < gb.bars(); k++) { const double x = gb.time(gb.index(k)) - voiceIn, p = gb.period(gb.index(k)); if (x > 1.6 * p) break; if (x > -gb.meter * p + 1.6 * p) sings = k; } }
        const int M = ga.meter; const double beat = gb.period(gb.index(4)), barB = beat * M; const double wish = wanted(A, B, r), ideal = wish / barB, maxBars = std::min(lim.maxBars, longest(wish) / barB);
        for (int qa = 0; qa < ga.bars(); qa++) {
            const int ia = ga.index(qa); const double ta = ga.time(ia); if (ta < from + 1 || ta > A.end + 0.05) continue;
            // Le vrai chant s'arrête ici, à la charnière d'une partie : l'endroit où un DJ passe la main.
            const bool ends = lim.leave > 0 && leadEnd > 0 && ta > leadEnd - 3.5 && ta < leadEnd + barB && (boundary(A, ga, qa, ta) >= 0.7 || after1(ga, qa, ta, leadEnd));
            const double ba = hinge(ga, qa, ta); if (ba < 0.2 && !ends && std::fabs(ta - contentEnd) > barB) continue;
            if (after(sung, ta - 0.6) > std::max(16 * barB, lim.leave)) continue;
            const double rate = gb.period(gb.index(2)) > 0 ? ga.period(ia) / beat : 1; const double gap = std::fabs(rate - 1); if (gap > lim.wide) continue;
            for (int qb = 0; qb < gb.bars(); qb++) {
                const int ib = gb.index(qb); const double tb = gb.time(ib); if (tb < bStart - 0.05) continue; if (tb > B.start + 80) break;
                const double inBeats = (tb - bStart) / beat; const double inBars = inBeats / M; if (inBars > maxBars) break;
                const bool entry1 = qb == sings && inBars >= 1.9;
                // Passage de relais : le second part de son vrai début, sans ses basses, sous les dernières phrases du premier, et les prend quand le chant s'arrête.
                const bool relay = ends && !entry1 && !ext.times && (qb == 2 || qb == 4) && inBeats / M > 1.8 && tb - bStart < 8.6 && tb < steadyVoice - 1 && level(B.bass, tb, tb + 2 * barB) > fullB && level(B.loud, bStart, tb) > refB - 6;
                const double bb = std::max({boundary(B, gb, qb, tb), entry1 ? 0.9 : 0.0, relay ? 0.8 : 0.0}); if (bb < 0.2) continue;
                const double entry = ta - (tb - bStart) * rate; if (entry < from) continue;
                // Les deux titres partagent l'écart : le second entre à la vitesse du premier, puis ils glissent ensemble vers la sienne.
                // Le lecteur du premier porte cette tête : il lui faut encore du fichier.
                double reach = 0; { const double need = std::max({ext.end() > 0 ? ext.end() - bStart + 2 : 0, gap / 0.014, 6.0}), slow = 0.5 * (1 + std::max(1.0, rate)), avail = (A.duration - 2.2 - entry) / slow; if ((gap >= 0.012 || ext.times) && need <= avail) reach = clamp(std::max(need, std::min(tb - bStart, 18.0)), need, avail); }
                if (reach == 0 && (ext.times || gap > lim.tempo)) continue;
                const double limit = reach > 0 ? lim.wide * 1.05 : lim.tempo;
                // Vitesse réelle sur tout le trajet : un musicien qui presse ou ralentit ne doit pas faire dépasser la limite.
                { const int k = std::max(4, (int)std::ceil(inBeats)); if (std::fabs((ga.time(ia) - ga.time(ia - k)) / (gb.time(ib) - gb.time(ib - k)) - 1) > limit || std::fabs((ga.time(ia + 8) - ga.time(ia)) / (gb.time(ib + 8) - gb.time(ib)) - 1) > limit) continue; }
                const double e = energyScore(ta, tb, 4 * barB), phrase = 0.5 * (std::max(ba, relay ? 0.7 : 0.0) + bb) * (0.6 + 0.4 * bars4), rhythm = (1 - 0.45 * std::pow(gap / (reach > 0 ? lim.wide : lim.tempo), 2)) * clamp(conf / 0.85, 0.0, 1.0);
                const double room = (A.end - ta) / rate / barB; const bool firm = conf >= 0.8 && bars4 >= 0.4f;
                for (double o : {0.0, 1.0, 2.0, 4.0, 6.0, 8.0, 12.0, 16.0}) {
                    double outBars = std::min(o, room); if (o > 0 && room < o - 0.6 && o != 1) { if (room < 0.3) continue; double prev = o == 2 ? 1 : o == 4 ? 2 : o == 6 ? 5.2 : o == 8 ? 4 : o == 12 ? 8 : 12; if (room < prev + 0.4) continue; }
                    const double total = inBars + outBars; if (total > maxBars + 0.6 || total < 0.9) continue;
                    const bool keep = r.style != Style::soft && !ext.times && outBars > 1.9 && held(tb, bStart + total * barB, ta, ta + outBars * barB * rate, barB), dj = relay || keep;
                    if (o == 6 && !keep) continue;
                    // Chevauchements, pas à pas.
                    double both = 0, early = 0, late = 0, dense = 0, masked = 0, hole = 0, shared = 0; const double T = total * barB, sw = tb - bStart, up = lift(bStart, tb);
                    // Les basses du second tombent pile au relais : son intro peut tourner longtemps dessous.
                    const bool drop = sw > 6 && level(B.bass, tb, tb + 2 * barB) > fullB && level(B.bass, tb - 2 * barB, tb - 0.5) < fullB - 6;
                    for (double t = 0.25; t < T; t += kStep) {
                        double a = ta + (t - sw) * rate, pA = va.at(a) * (dj && a > leadEnd ? 0.4 : 1), pB = vb.at(bStart + t) * (dj ? sample(bStart + t) : 1), after01 = t > sw ? (t - sw) / std::max(0.1, T - sw) : 0; double w = 1 - 0.8 * after01;
                        both += pA * pB * w * kStep; if (t < sw - 0.6 * beat) early += (pB >= 0.5 ? 1 : 0) * kStep; if (t > sw + beat) late += (pA >= 0.5 && a < contentEnd ? 1 : 0) * after01 * kStep * (bStart + t < ext.end() - 0.5 ? 0.25 : 1);  // chanter sur l'instrumental du suivant, c'est un vrai mix
                        double la = curve(A.loud, a) - refA, lb = curve(B.loud, bStart + t) - refB + (t < sw ? up : 0); shared += la > -10 && lb > (t < 4 ? -10 : -8) ? kStep : 0; dense += clamp((la + 8) / 6, 0.0, 1.0) * clamp((lb + 8) / 6, 0.0, 1.0) * w * kStep; hole += clamp((-5 - std::max(la - 12 * after01 * after01, lb - (dj ? std::max(0.0, 14 - 5 * t) : 0))) / 5, 0.0, 1.0) * kStep; if (t < sw && t > 4 && !drop) masked += clamp((la - lb - 9) / 6, 0.0, 1.0) * kStep;
                    }
                    const double aEnd = ta + outBars * barB * rate, loss = after(lost, aEnd), cut = after(dj ? lead : sung, aEnd - 0.4), leave = dj && firm && aEnd > leadEnd && contentEnd - aEnd <= lim.leave && aEnd - A.start >= std::max(75.0, lim.share * lenA) ? 0.02 + 0.0015 * (contentEnd - aEnd) : leaving(aEnd, boundary(A, ga, qa + (int)std::lround(outBars), aEnd), conf >= 0.8 && bars4 >= 0.6f), stay = loss * perLoss * 0.6; if (cut > 0.6 && leave > 1) continue;
                    const bool left = cut > 0.6 || leave < stay; const double price = left ? leave : stay;
                    const double length = total <= ideal ? clamp(0.25 + 0.75 * total / ideal, 0.0, 1.0) : clamp(1 - (total - ideal) / (0.8 * ideal), 0.0, 1.0);
                    const double voice = clamp(1 - 0.16 * both - 0.25 * early - 0.25 * late, -1.0, 1.0);
                    if (voice < 0.3) continue;
                    const double linger = keep ? 0 : stays(T, std::min(sw, words)); if (linger > 2) continue;
                    // Au-delà de 8 %, une voix ralentie ou accélérée s'entend : seulement sur de l'instrumental.
                    // Chacun n'est déplacé que d'une part de l'écart : le second au début, le premier à la fin.
                    if (gap > 0.08) { double bent = 0; for (double t = 0; t < std::min(T, reach); t += kStep) { const double k = smoothstep(t / reach); bent += ((1 - k) * gap > 0.08 && vb.at(bStart + t) >= 0.5) || (k * gap > 0.08 && va.at(ta + (t - sw) * rate) >= 0.5) ? kStep : 0; } if (bent > 1.5) continue; }
                    double base = 0.03 + 0.26 * rhythm + 0.14 * harm + 0.12 * e + 0.20 * phrase + 0.14 * length + 0.16 * voice - price - 0.002 * dense - 0.012 * masked - 0.04 * std::max(0.0, hole - 1) - 0.05 * linger + 0.12 * clamp((std::min(shared, wish - 1) - 3) / (wish - 4), -0.3, 1.0) + (entry1 ? (vb.certain ? 0.08 : 0.04) : 0) + (relay ? 0.08 : 0) + (keep ? 0.05 : 0);
                    // Un échange de basses et de batterie au milieu fait le vrai mix ; une intro trop légère pour ça sonne comme un fondu.
                    base -= (outBars > 1.9 ? 0.006 : 0.02) * clamp(refB - 9 - level(B.loud, bStart + T, bStart + T + 2 * barB), 0.0, 10.0);  // le premier parti, il doit rester de la musique ; sinon il s'en va doucement
                    if (sw > 6) base += level(B.bass, bStart + 0.5 * sw, tb) > fullB ? 0.06 : drop ? 0.12 : -0.02;
                    // Passage emprunté : les basses changent de main au milieu, pas à la toute fin.
                    if (ext.times) base += 0.06 * clamp((std::min(inBars, outBars) * barB - 2) / 5, 0.0, 1.0);
                    Candidate c; c.matched = true; c.ia = ia; c.ib = ib; c.in = (int)std::lround(inBeats); c.out = (int)std::lround(outBars * M); c.factor = factorUsed; c.length = T; c.swap = sw; c.entry = entry; c.reach = reach; c.left = left; c.relay = relay; c.keep = keep;
                    c.s = {(float)rhythm, (float)harm, (float)e, (float)phrase, (float)length, (float)voice};
                    if (T >= std::min(lim.minBars * barB, lim.minBars * 1.75) - 0.3) {  // en mesures, ou l'équivalent en secondes d'un tempo lent
                        offer(c, Technique::bassSwap, base + 0.02);
                        offer(c, Technique::eq, base + 0.10 * (0.75 - harm) + 0.004 * std::min(10.0, dense));
                        if (lim.filter && outBars >= 2 && conf >= 0.75) offer(c, Technique::filter, base - 0.05 + 0.18 * (0.75 - harm));
                    }
                    const bool sure = conf >= 0.85 && bars4 >= 0.7f && ba >= 0.7 && bb >= 0.7;
                    if (lim.cut && sure && inBars < 0.3 && outBars <= 1.01 && harm >= 0.55 && e >= 0.8) offer(c, Technique::cut, base + 0.10);
                    if (lim.drop && sure && inBars >= 7.5 && outBars <= 1.01) { double jump = level(B.bass, tb, tb + 2 * barB) - level(B.bass, tb - 2 * barB, tb - 0.2); if (jump > 7 && e >= 0.8) offer(c, Technique::dropSwap, base + 0.12); }
                    // Boucle : la fin de A est trop courte pour porter l'intro de B ; ses dernières mesures sans voix tournent.
                    if (lim.loop && sure && A.steady && B.steady && o == 0 && inBars < 9) for (int bars : {4, 2, 1}) for (int extra : {8, 4}) {
                        if (total + extra > maxBars || ((r.style != Style::energetic) && bars == 1)) continue;
                        const double seg = bars * barB * rate, a0 = ta - seg; bool clean = a0 > from; for (double t = a0; t < ta - 0.1 && clean; t += kStep) clean = va.at(t) < 0.5 && curve(A.loud, t) > refA - 8;
                        if (!clean || seg < 3 || stays((inBars + extra) * barB, std::min(sw, words)) > 0.5 || !whole(a0, ta) || std::fabs(level(A.loud, a0, a0 + seg / 2) - level(A.loud, a0 + seg / 2, ta)) > 2.5) continue;
                        double both2 = 0; for (double t = sw; t < sw + extra * barB * 0.6; t += kStep) both2 += vb.at(bStart + t) >= 0.5 && va.at(a0) >= 0.3 ? kStep : 0;
                        Candidate l = c; l.loop = bars * M; l.out = extra * M; l.length = (inBars + extra) * barB; l.s[4] = (float)(total + extra <= ideal ? 0.25 + 0.75 * (total + extra) / ideal : clamp(1 - (total + extra - ideal) / (0.8 * ideal), 0.0, 1.0));
                        offer(l, Technique::loopOut, base + 0.14 * (l.s[4] - length) + (bars == 4 ? 0.04 : bars == 2 ? 0 : -0.03) - 0.02 * both2 + mood);
                    }
                    // La même, mais avant le relais : les dernières mesures du premier tournent sous l'intro du second, et s'arrêtent quand il prend la main.
                    // Une phrase chantée entière peut revenir une fois ; sinon la boucle est sans voix.
                    if (lim.loop && conf >= 0.85 && bars4 >= 0.7f && ba >= 0.6 && bb >= 0.7 && A.steady && B.steady && o == 0 && inBars >= 3.8) for (int bars : {4, 2}) for (int extra : {8, 4}) {
                        if (extra * barB > sw + 1e-3) continue;  // une boucle à cheval sur l'entrée du second ne tournerait pas
                        const double seg = bars * barB * rate, a0 = ta - seg, en = ta - (sw - extra * barB) * rate; if (en < from || a0 < from) continue;
                        bool clean = true, voiced = false; for (double t = a0; t < ta - 0.1 && clean; t += kStep) { voiced |= va.at(t) >= 0.5; clean = curve(A.loud, t) > refA - 8; }
                        if (!clean || seg < 3 || !whole(a0, ta) || std::fabs(level(A.loud, a0, a0 + seg / 2) - level(A.loud, a0 + seg / 2, ta)) > 2.5) continue;
                        if (voiced && (!va.certain || extra != bars || bars != 4 || !va.between(a0) || !va.between(ta))) continue;
                        double two = 0; for (double t = std::max(0.0, sw - extra * barB); t < sw - 0.6 * beat; t += kStep) two += vb.at(bStart + t) >= 0.5 ? kStep : 0;
                        if (two > 0.6) continue;
                        Candidate l = c; l.loop = bars * M; l.pre = extra * M; l.entry = en;
                        if (reach > 0) { const double need = std::max({ext.end() > 0 ? ext.end() - bStart + 2 : 0, gap / 0.014, 6.0}), avail = (A.duration - 2.2 - en) / (0.5 * (1 + std::max(1.0, rate))); if (need > avail) continue; l.reach = clamp(std::max(need, std::min(tb - bStart, 18.0)), need, avail); }
                        const double clash = voiced ? clamp(1 - 0.25 * two, -1.0, 1.0) : 1; l.s[5] = (float)std::max(voice, clash);
                        offer(l, Technique::loopOut, base + 0.16 * (l.s[5] - voice) + (bars == 4 ? 0.04 : 0) - (extra == 8 ? 0.01 : 0) + 1.4 * mood);
                    }
                }
            }
        }
    }

    // MARK: Boucle qui rejoint le tempo
    // Tempos éloignés : la fin du premier titre, sans voix, tourne et glisse vers le tempo du second (à hauteur constante). Son intro se pose
    // alors dessus, calée, ou bien il part directement sur son premier temps.
    if (lim.echo && !ext.times && grids && A.steady && B.steady && bars4 >= 0.4f && std::min(trust(A), trust(B)) >= 0.8) {
        const Grid ga = Grid::of(A, factorUsed); const int M = ga.meter, bars = ga.bars(); const double pb = gb.period(gb.index(4)), barB = pb * M;
        // `free` : mesure entière sans voix ; 2 : pleine, 1 : plus légère (une fin où la batterie s'est tue).
        std::vector<char> free(std::max(0, bars), 0);
        for (int q = 0; q < bars; q++) { const double t0 = ga.time(ga.index(q)), t1 = ga.time(ga.index(q + 1)); int ok = t0 >= A.start - 0.05 && t1 <= std::min(A.end, contentEnd) + 0.05 ? 2 : 0; for (double t = t0; t < t1 - 0.1 && ok; t += kStep) ok = va.at(t) >= 0.5 ? 0 : std::min(ok, curve(A.loud, t) > refA - 7 ? 2 : curve(A.loud, t) > refA - 12 ? 1 : 0); free[q] = (char)ok; }
        auto usable = [&](int q, int n, int full) { if (q < 0 || q + n > bars) return false; for (int i = 0; i < n; i++) if (free[q + i] < full) return false; const double t0 = ga.time(ga.index(q)), t1 = ga.time(ga.index(q + n)); return t1 - t0 > 3 && whole(t0, t1) && std::fabs(level(A.loud, t0, (t0 + t1) / 2) - level(A.loud, (t0 + t1) / 2, t1)) < 2.5; };
        int sings = -1; if (voiceIn < 1e8 && (vb.certain || B.voiceKnown)) for (int k = 0; k < gb.bars(); k++) { const double x = gb.time(gb.index(k)) - voiceIn; if (x > 1.6 * pb) break; if (x > -barB + 1.6 * pb) sings = k; }
        const double lively = B.opening == Opening::ambient ? 0 : r.style == Style::energetic ? 0.07 : 0.03;
        for (int qa = 1; qa < bars; qa++) {
            const int ia = ga.index(qa); const double ta = ga.time(ia), pa = ga.period(ia), rate = pa / pb, bend = std::fabs(std::log(rate)), ba = hinge(ga, qa, ta);
            if (ta < from + 1 || ta > A.end + 0.05 || ba < 0.3 || bend > 0.16) continue;  // au-delà, on n'entend plus que le ralenti
            const double gone = after(sung, ta - 0.4) > 0.6 ? 9e3 : after(lost, ta), cost = gone < 1e3 || heard.after(ta) >= 0.6 ? leaving(ta, ba, true) : 9; if ((cost > 1 && gone > 1e3) || level(A.loud, ta - 2 * M * pa, ta) < refA - 9) continue;
            double dead = 0; for (double t = ta - ga.meter * pa; t < ta - 0.1; t += kStep) dead += clamp((refA - curve(A.loud, t) - 9) / 6, 0.0, 1.0) * kStep;  // la musique s'est déjà tue avant la reprise
            for (int n : {4, 2, 1}) {
                // Ce qui tourne : la suite du titre si elle est sans voix, sinon les mesures juste avant, sinon le passage instrumental le plus
                // proche placé pareil dans la phrase (souvent l'intro) : la fin du titre est refaite avec sa propre musique.
                int q = usable(qa, n, 2) ? qa : usable(qa - n, n, 2) ? qa - n : -1; double borrowed = 0;
                if (q < 0) for (int k = qa - 2 * n; k >= 0 && ta - ga.time(ga.index(k)) < 200; k -= n) if (usable(k, n, 2)) { q = k; borrowed = 0.02; break; }
                if (q < 0) { q = usable(qa, n, 1) ? qa : usable(qa - n, n, 1) ? qa - n : -1; borrowed = 0.04; }
                if (q < 0) continue;
                // Assez de batterie pour tenir seule, sans basses ni médiums : rien qui jure avec les accords du second.
                double snap = 0; { const double t0 = ga.time(ga.index(q)), t1 = ga.time(ga.index(q + n)); int m = 0; for (double t = t0; t < t1; t += kStep, m++) snap += (int)(t / kStep) < (int)A.attack.size() ? A.attack[(int)(t / kStep)] : 0; snap /= std::max(1, m); } const bool crisp = snap >= 1.1;
                for (int turn : {2, 4, 6, 8}) {
                    if (bend / turn > 0.075) continue;
                    for (int qb = 0; qb < gb.bars(); qb++) {
                        const int ib = gb.index(qb); const double tb = gb.time(ib); if (tb < bStart - 0.05) continue; if (tb - bStart > 8.6 * barB + 12) break;
                        const bool entry1 = qb == sings; const double bb = std::max(boundary(B, gb, qb, tb), entry1 || qb == 0 ? 0.9 : 0.0); if (bb < 0.5) continue;
                        for (int shown : {-1, 0, 2, 4, 8}) {  // mesures d'intro entendues ; -1 : toute l'intro
                        const double b0 = shown < 0 ? bStart : ib - shown * M >= gb.index(0) ? gb.time(ib - shown * M) : -1, inBars = (tb - b0) / barB; if (b0 < bStart || inBars > 8.6 || (shown >= 0 && b0 < bStart + 0.3)) continue;
                        const int in = (int)std::lround(inBars * M), spin = turn * M + (M - in % M) % M; double last = 0; for (int j = 1; j <= spin; j++) last += pb * std::pow(rate, smoothstep((double)j / (spin + 1)));
                        // Le lecteur du premier titre porte la boucle jusqu'au départ du second : il lui faut encore du fichier, relais compris. S'il n'y
                        // en a plus (chant jusqu'à la fin), le second part plus tôt, muet, sur le début sans voix de son intro, et porte la boucle.
                        const double mute = std::max(0.0, ta + last + 2.4 - A.duration), skipped = b0 - bStart; if (mute > b0 || skipped > 12 || (shown >= 0 && mute <= bStart)) continue;
                        if (skipped > 0) { double sung2 = 0; for (double t = bStart; t < b0; t += kStep) sung2 += vb.at(t) >= 0.5 ? kStep : 0; if (sung2 > 0.3) continue; }
                        // Intro très douce : la boucle baisse et la porte, même chantée si les tonalités s'accordent. S'arrêter net dessus ferait un trou.
                        double early = 0, masked = 0, hole = 0, over2 = 0; auto soft = [&](double t) { return clamp((refB - curve(B.loud, b0 + t) - 9) / 6, 0.0, 1.0); };
                        for (double t = 0.25; t < tb - b0; t += kStep) { const double z = soft(t); masked += z * kStep; if (t < tb - b0 - 0.6 * pb && vb.at(b0 + t) >= 0.5) (z >= 0.5 && (crisp || harm >= 0.75) ? over2 : early) += kStep; } if (early > 0.6) continue;
                        for (double t = tb - b0 + 0.25; t < tb - b0 + 8; t += kStep) hole += soft(t) * kStep * (t < tb - b0 + 2 * barB ? 1.4 : 1);  // tout de suite après, le vide s'entend le plus
                        // Les mesures qui tournent disent la même chose que la fin instrumentale laissée : on n'en perd que le surplus.
                        const double stay = gone > 1e3 ? 9 : std::max(0.0, gone - last - (tb - b0)) * perLoss * 0.6;
                        const double turns = (double)(spin + in) / (n * M), e = energyScore(ta, tb, 4 * barB), over = clamp(in / (4.0 * M), 0.0, 1.0);
                        Candidate c; c.ia = ia; c.ib = ib; c.in = in; c.factor = factorUsed; c.loop = n * M; c.src = ga.index(q); c.turn = spin; c.entry = ta; c.swap = tb - b0; c.length = c.swap + pb; c.left = cost < stay; c.open = b0; c.mute = mute; c.bed = masked > 0.5 * (tb - b0) && in >= M; c.lean = c.bed && harm < 0.75 && crisp;
                        c.s = {(float)clamp(1 - 1.6 * bend, 0.0, 1.0), (float)harm, (float)e, (float)(0.5 * (ba + bb)), (float)over, 1};
                        // Tempos proches : un vrai mélange vaut mieux, la boucle ne sert que s'il n'y en a pas de bon.
                        offer(c, Technique::ride, (tempoGap > lim.tempo ? 0.62 : 0.48) + 0.06 * e + 0.08 * 0.5 * (ba + bb) + 0.10 * (harm - 0.6) * (0.4 + 0.6 * over) + 0.05 * over + (entry1 ? 0.04 : 0) + lively - 0.32 * bend - 0.004 * turn - (n == 4 ? 0 : n == 2 ? 0.01 : 0.03) - borrowed
                            - 0.012 * std::max(0.0, turns - 3) - (c.lean ? 0.004 : c.bed ? 0.003 : 0.012) * masked - 0.03 * hole - 0.03 * dead - 0.006 * over2 - 0.1 * early - (skipped > 0.3 ? 0.05 + 0.006 * skipped : 0) - std::min(cost, stay));
                        }
                    }
                }
            }
        }
    }

    // MARK: Sans calage
    {
        // Vif quand les deux titres sont pleins à cet endroit, long quand ils sont calmes.
        const double calm = clamp((refA - level(A.loud, meet - 10, meet - 1)) / 8, 0.0, 1.0) + clamp((refB - level(B.loud, B.start, B.start + 8)) / 8, 0.0, 1.0) + (A.ending == Ending::cut ? 0 : 0.5) + (A.bpm > 0 && A.bpm < 90 && B.bpm < 100 ? 0.3 : 0);
        const double wish = (r.style == Style::soft ? 10 : r.style == Style::energetic ? 6 : 8) + clamp(2.5 * calm - 2.5, -2.5, 3.0);
        const bool ga = A.gridUsable(0.6f) && A.downbeatConfidence >= 0.4f; Grid g = ga ? Grid::of(A, 1) : Grid();
        // Deux batteries qui ne sont pas calées galopent l'une sur l'autre : plus elles se croisent fort, plus le fondu doit être court.
        const bool gB = B.gridUsable(0.6f);
        auto hits = [](const Analysis& a, double t, double ref) { const int i = (int)(t / kStep); return i < 0 || i >= (int)a.attack.size() || curve(a.loud, t) < ref - 12 ? 0.0 : clamp((a.attack[i] - 0.9) / 0.8, 0.0, 1.0); };
        for (double L : {2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0, 13.0}) {
            if (L > wish + 2) continue;
            for (double t = std::max(from, A.end - 60); t <= A.end - std::min(L, 2.0) + 0.01; t += 0.5) {
                double en = t; if (ga) { double q = 1e9; for (int b = 0; b < g.bars(); b++) { double x = g.time(g.index(b)); if (std::fabs(x - t) < std::fabs(q - t)) q = x; } if (std::fabs(q - t) < 0.26) en = q; }
                // Là où les deux se croisent, un temps de l'un tombe sur un temps de l'autre : l'écart de tempo ne s'entend qu'après.
                if (ga && gB) { const double at = bStart + 0.45 * L; double x = 1e9; for (double b : B.beats) { if (std::fabs(b - at) < std::fabs(x - at)) x = b; if (b > at) break; } const double u = en + x - bStart; double y = 1e9; for (auto it = std::lower_bound(A.beats.begin(), A.beats.end(), u - 1); it != A.beats.end() && *it < u + 1; ++it) if (std::fabs(*it - u) < std::fabs(y - u)) y = *it; if (std::fabs(y - u) < 0.5) en += y - u; }
                const double aEnd = std::min(A.end, en + L), loss = after(lost, aEnd), cut = after(sung, aEnd - 0.4); if (cut > 0.6 || en < from) continue;
                double both = 0, late = 0, trail = 0, clash = 0; for (double q = 0.25; q < L; q += kStep) { double pA = va.at(en + q), pB = vb.at(bStart + q), x = q / L; both += pA * pB * (1 - 0.6 * std::fabs(2 * x - 1)) * kStep; if (en + q < contentEnd && pA >= 0.5) late += x * kStep; if (en + q > contentEnd) trail += clamp((curve(A.loud, en + q) - refA + 26) / 10, 0.0, 1.0) * kStep; clash += hits(A, en + q, refA) * hits(B, bStart + q, refB) * (1 - std::fabs(2 * x - 1)) * kStep; }
                const double voice = both > 0.4 * L ? 0 : clamp(1 - 0.14 * both - 0.14 * late, -1.0, 1.0), length = 1 - std::fabs(L - wish) / 14, e = energyScore(contentEnd - 1, B.start, 6);
                // Placement naturel : le fondu enveloppe la fin de la musique, sans trou derrière elle.
                const double gap = std::max(0.0, en + (A.ending == Ending::cut ? 0.95 : 0.4) * L - std::min(meet, contentEnd)), early = std::max(0.0, contentEnd - (en + L)); double place = clamp(1 - gap / 3 - early / 25, 0.0, 1.0);
                double base = 0.17 + 0.10 * e + 0.12 * place + 0.10 * length + 0.16 * voice - loss * perLoss * 0.6 - 0.02 * clash;
                Candidate c; c.entry = en; c.length = L; c.swap = L * 0.5; c.s = {0, (float)harm, (float)e, 0, (float)length, (float)voice}; offer(c, Technique::fade, base);
            }
        }
        // Enchaînement direct : quand A finit vraiment, sans rien superposer.
        { Candidate c; c.entry = A.end; double tail = A.ending == Ending::cut ? 1 : A.ending == Ending::tail ? 0.8 : A.ending == Ending::silence ? 0.6 : 0.2; c.s = {0, 0, 0, 0, 0, 1}; offer(c, Technique::none, 0.42 + 0.08 * tail - (r.style == Style::energetic ? 0.08 : 0)); }
        // Musique de B avant son premier temps : A tient jusque-là.
        double one = 0; if (B.gridUsable(0.6f) && B.downbeatConfidence >= 0.4f && B.downbeat + B.meter < (int)B.beats.size()) { const double d = B.beats[B.downbeat], bar = B.beats[B.downbeat + B.meter] - d; one = d - bStart; while (one > bar - 0.05) one -= bar; }
        const double drop = one > 0.02 && one < 2.6 ? one : 0;
        // Rien à superposer (tempos trop éloignés, ou deux voix) : la dernière mesure tourne en s'allégeant, part en écho, et le second titre
        // tombe pile sur son premier temps. Avant la fin de A, seulement si la suite a déjà été entendue.
        if (lim.echo && ga && trust(A) >= 0.8) {
            // Deux batteries à des vitesses différentes l'une sur l'autre : c'est ce qu'un fondu ferait entendre entre deux titres qui frappent.
            const double lively = (B.opening == Opening::ambient ? 0 : r.style == Style::energetic ? 0.07 : 0.02) - (grids && tempoGap <= lim.wide ? 0.03 : 0);
            for (int q = 1; q < g.bars(); q++) {
                const double t = g.time(g.index(q)), a0 = g.time(g.index(q - 1)), bar = t - a0, ba = hinge(g, q, t); if (t < from + 1 + 2 * bar || t > A.end + 0.05 || a0 < from || ba < 0.3) continue;
                const double cost = heard.after(t) >= 0.6 && contentEnd - t >= 6 ? leaving(t, ba, true) : 9, stay = after(sung, t - 0.4) > 0.6 ? 9 : after(lost, t) * perLoss * 0.6; if (std::min(cost, stay) > 1 || level(A.loud, t - 2 * bar, t) < refA - 6) continue;
                // Ce qui tourne : trois secondes au moins, quatre mesures si elles s'y prêtent, une fois.
                int turn = 0; if (A.steady) for (int n : {4, 2, 1}) { if (q < n) continue; const double x0 = g.time(g.index(q - n)); if (t - x0 < 3 || t - x0 > 12 || t + (t - x0) + 0.5 >= A.duration) continue; bool clean = true; for (double x = x0; x < t - 0.1 && clean; x += kStep) clean = va.at(x) < 0.5 && curve(A.loud, x) > refA - 8; if (clean && whole(x0, t)) { turn = n; break; } }
                const double e = energyScore(t, B.start, 6), beatA = bar / g.meter; Candidate c; c.entry = t; c.swap = drop; c.length = drop + clamp(beatA * 6, 2.5, 5.0); c.s = {0, (float)harm, (float)e, (float)ba, 0.5f, 1}; c.left = cost < stay;
                // Avant la fin, il reste de quoi faire tourner la boucle ; tout au bout, le lecteur de A n'a plus de fichier.
                if (turn) { c.loop = c.pre = turn * g.meter; c.ia = g.index(q); }
                offer(c, Technique::echoOut, 0.50 + 0.06 * e + 0.08 * ba + (c.loop ? 0.06 : 0) + lively - std::min(cost, stay));
            }
        }
        // Écho ou réverbération : A se termine net (souvent chanté jusqu'au bout) et rien ne permet de superposer.
        if (lim.echo && A.ending == Ending::cut && A.end - A.start > 60) {
            double e = energyScore(A.end - 1, B.start, 6), sure = ga && A.tempoConfidence >= 0.7f ? 1 : 0;
            Candidate c; c.length = 4; c.swap = 0; c.s = {0, (float)harm, (float)e, 0, 0.5f, 1};
            double beatA = ga ? g.period((int)g.beats.size() - 8) : 0.5; c.entry = A.end; if (ga) { int q = (int)g.beats.size() - 1; while (q > 0 && g.time(q) > A.end + 0.05) q--; double next = g.time(q + 1); c.entry = next - A.end < 0.6 * beatA ? next : g.time(q); if (c.entry < A.end - 0.6 * beatA) c.entry = A.end; }
            if (c.entry > from + 1) { if (sure > 0) { c.swap = std::min(drop, c.entry - from - 0.6); c.length = c.swap + clamp(beatA * 6, 2.5, 5.0); offer(c, Technique::echoOut, 0.53 + 0.06 * e); c.swap = 0; } c.length = 3.5; offer(c, Technique::reverbOut, (sure > 0 ? 0.47 : 0.53) + 0.04 * (1 - e)); }
        }
    }

    // MARK: Choix
    int top = 0; for (int i = 1; i < kTechniques; i++) if (best[i].score > best[top].score) top = i;
    // À peu près égaux, on choisit comme un DJ : un mix calé avant une sortie en écho, une sortie en écho sur le temps avant un fondu.
    if (r.style != Style::soft) {
        const int echo = (int)Technique::echoOut, fade = (int)Technique::fade; if (top == fade && best[echo].score > best[fade].score - 0.07) top = echo;
        if (top == echo || top == fade) { int m = -1; for (int i = 1; i < kTechniques; i++) if ((best[i].matched || i == (int)Technique::ride) && best[i].score > best[top].score - (best[i].matched && best[i].length > 7 ? 0.16 : 0.06) && (m < 0 || best[i].score > best[m].score)) m = i; if (m > 0) top = m; }
    }
    int pick = top;
    // Variété : si la même technique revient, une autre presque aussi bonne passe devant.
    if (top != 0 && (Technique)top == r.last) { int second = -1; for (int i = 1; i < kTechniques; i++) if (i != top && best[i].score > best[top].score - 0.05 && (second < 0 || best[i].score > best[second].score)) second = i; if (second > 0) pick = second; }
    const Candidate& c = best[pick];
    for (int i = 0; i < kTechniques; i++) if (i != pick && best[i].score > -1) out.others.push_back({kNames[i], best[i].score});
    std::stable_sort(out.others.begin(), out.others.end(), [](auto& x, auto& y) { return x.second > y.second; }); if (out.others.size() > 4) out.others.resize(4);
    out.technique = c.technique; out.score = c.score; out.scores = c.s; out.beatMatched = c.matched; out.bStart = bStart;
    if (pick != top) out.reasons.push_back(std::string("Varié : « ") + kLabels[top] + " » vient déjà de servir.");
    if (!grids) out.reasons.push_back(A.meter != B.meter ? std::string("Mesures différentes : pas de calage.") : text("Temps pas assez sûrs (%.0f BPM à %.0f %%, %.0f BPM à %.0f %%) : pas de calage.", A.bpm, A.tempoConfidence * 100, B.bpm, B.tempoConfidence * 100));
    else if (tempoGap > lim.wide && c.technique != Technique::ride) out.reasons.push_back(text("Tempos trop éloignés (%.1f et %.1f) : pas de calage.", A.bpm, B.bpm));
    if (va.certain && voiceEnd > 0) out.reasons.push_back(text("Dernier mot chanté à %.0f s sur %.0f.", voiceEnd, A.duration));
    if (c.technique == Technique::none) { out.aLead = out.aEntry = A.duration; out.bStart = bStart; out.reasons.push_back("Le premier titre se termine tout seul : rien à ajouter."); return out; }

    // MARK: Trajet du premier titre
    out.length = c.length; out.swap = c.swap;
    double beat = 0.5;
    if (c.matched) {
        Grid ga = Grid::of(A, c.factor); beat = gb.period(c.ib); const int first = -(int)std::ceil((gb.time(c.ib) - bStart) / beat) , last = c.out;
        // `slow` : lenteur du second titre à `x` secondes de son entrée ; `clock` : instant du mix où il y arrive.
        const double reach = c.reach, q0 = reach > 0 ? ga.period(c.ia - c.in / 2) / beat : 1; auto clock = [&](double x) { const double u = reach > 0 ? clamp(x / reach, 0.0, 1.0) : 1; return x + (reach > 0 ? (q0 - 1) * reach * (u - u * u * u + u * u * u * u / 2) : 0); };
        auto tau = [&](int k) { return clock(gb.time(c.ib + k) - bStart); };
        const int L = c.loop, E = c.pre;
        for (int k = first; k <= last; k++) {
            if (E) {  // boucle avant le relais
                if (k <= -E) out.map.push_back({tau(k), ga.time(c.ia + k + E)});
                if (k > -E) out.map.push_back({tau(k), ga.time((k + E) % L ? c.ia - L + (k + E) % L : c.ia)});
                if (k >= -E && k < 0 && (k + E) % L == 0) out.map.push_back({tau(k), ga.time(c.ia - L), true});
                if (k > 0) out.map.back().a = ga.time(c.ia + k);
                continue;
            }
            if (L && k > 0 && k % L == 0 && k < last) out.map.push_back({tau(k), ga.time(c.ia)});       // fin de boucle…
            int src = L && k > 0 ? c.ia - L + k % L : L && k == 0 ? c.ia : c.ia + k; if (L && k == last) src = c.ia;
            bool jump = L && k >= 0 && k < last && k % L == 0;
            if (jump) { if (k == 0) out.map.push_back({tau(0), ga.time(c.ia)}); out.map.push_back({tau(k), ga.time(c.ia - L), true}); }  // …et reprise
            else if (!(L && k == 0)) out.map.push_back({tau(k), ga.time(src)});
        }
        // Premier point exactement à l'entrée du second titre.
        // Une reprise qui tombe pile dessus garde ses deux côtés.
        while (out.map.size() > 1 && out.map[1].t <= 1e-6 && !(out.map[1].jump && out.map[1].t > -0.002)) out.map.erase(out.map.begin());
        if (out.map.size() > 1 && out.map[1].jump && out.map[1].t < 1e-6) out.map[0].t = out.map[1].t = 0;
        if (out.map[0].t < 0) { double f = (0 - out.map[0].t) / (out.map[1].t - out.map[0].t); out.map[0] = {0, out.map[0].a + f * (out.map[1].a - out.map[0].a)}; }
        out.tempo = ga.period(c.ia - c.in / 2) / beat; const double speed = reach > 0 ? 1 : out.tempo; out.swap = tau(0);
        if (reach > 0) {
            out.hand = clock(reach); out.headTempo = 1 / q0; const double all = clock(reach) + kHold + 0.5; double x = 0; out.head.push_back({0, ext.real(bStart)});
            // Nœuds serrés pendant le glissement, et un saut à chaque reprise du passage.
            const double grid = reach / std::ceil(reach / 0.25); int turn = ext.times ? 1 : 0;
            // Avant la première seconde du fichier il n'y a rien : le raccord attend que son fondu ait du son des deux côtés.
            auto late = [&](bool last) { return std::max(0.0, 0.02 - (last ? ext.at : ext.src)); };
            while (clock(x) < all) {
                double nx = std::fabs(q0 - 1) < 1e-9 ? x + 1 : x + grid; bool jump = false; const double seam = turn && turn <= ext.times ? (turn < ext.times ? ext.at + turn * ext.length : ext.end()) - bStart + late(turn == ext.times) : 1e18;
                if (nx >= seam - 1e-6) { nx = seam; jump = true; } if (x < reach && nx > reach) { nx = reach; jump = false; }
                if (jump) { const bool last = turn++ == ext.times; const double z = late(last); out.head.push_back({clock(nx), ext.src + ext.length - (last ? ext.cut : 0) + z}); out.head.push_back({clock(nx), (last ? ext.at : ext.src) + z, true}); } else out.head.push_back({clock(nx), turn && turn <= ext.times ? ext.src + ext.length - (turn == ext.times ? ext.cut : 0) + nx - (turn < ext.times ? ext.at + turn * ext.length : ext.end()) + bStart : ext.real(bStart + nx)});
                x = nx;
            }
            out.bHand = ext.real(bStart + reach); out.introBars = ext.bars; out.introTimes = ext.times;
            // Le passage reflue vers le niveau du vrai début, bande par bande, sur ses deux dernières mesures : le titre reprend sans marche.
            if (ext.times) for (auto& m : out.head) if (m.jump) out.ebbTo = m.t;
            if (ext.times) { const double bar = beat * A.meter, z = ext.end(); out.ebbFrom = out.ebbTo - std::min({2 * bar, out.ebbTo * 0.45, 3.8}); int k = 0; for (auto* v : {&B.bass, &B.mid, &B.high}) { const double low = k ? -14 : -20; out.ebb[k++] = (float)(0.75 * clamp(level(*v, z + 0.6, z + 0.6 + 1.5 * bar) - level(*v, z - 2 * bar, z - 0.5) + 1, low, 0.0)); } }
        }
        out.loopBars = c.loop / ga.meter; if (c.left) out.left = std::max(0.0, contentEnd - out.aAt(out.map.back().t));
        // Glissement progressif, au plus 0,4 % par seconde.
        double d = std::fabs(speed - 1), ramp = d < 0.0005 ? 0.5 : clamp(d / 0.004, 3.0, 16.0); ramp = std::min(ramp, std::max(0.5, out.map[0].a - r.from - 0.5)); out.lead = ramp;
        std::vector<MapPoint> pre; double a = out.map[0].a; const int n = 16; for (int i = n; i-- > 0;) { double x0 = (double)i / n, x1 = (double)(i + 1) / n; a -= ramp / n * (1 + (speed - 1) * 0.5 * (smoothstep(x0) + smoothstep(x1))); pre.push_back({-ramp * (1 - x0), a}); }
        std::reverse(pre.begin(), pre.end()); out.map.insert(out.map.begin(), pre.begin(), pre.end());
        out.aLead = out.map[0].a; out.aEntry = out.map[pre.size()].a; out.length = out.map.back().t; out.bars = out.length / (beat * ga.meter);
        if (out.aLead < r.from) return stop("Pas assez de temps pour préparer le mix.");
    } else if (c.technique == Technique::ride) {
        bStart = c.open;
        const Grid ga = Grid::of(A, c.factor); beat = gb.period(gb.index(4)); const double pa = ga.period(c.ia), ta = ga.time(c.ia); const int all = c.turn + c.in, len = c.loop;
        // Instants des battements : ceux du second titre depuis son entrée, et avant elle un passage progressif d'un tempo à l'autre.
        std::vector<double> at(all + 1); for (int k = 0; k <= c.in; k++) at[c.turn + k] = gb.time(c.ib - c.in + k) - bStart;
        for (int j = 1; j <= c.turn; j++) at[c.turn - j] = at[c.turn - j + 1] - beat * std::pow(pa / beat, smoothstep((double)j / (c.turn + 1)));
        out.lead = 0.5 - at[0]; out.map = {{-out.lead, ta - 0.5}, {at[0], ta}}; if (c.src != c.ia) out.map.push_back({at[0], ga.time(c.src), true});
        for (int k = 1; k <= all; k++) { const int m = k % len; out.map.push_back({at[k], ga.time(c.src + (m ? m : len))}); if (!m && k < all) out.map.push_back({at[k], ga.time(c.src), true}); }
        out.swap = at[all]; out.length = out.swap + beat; out.map.push_back({out.length, out.map.back().a + pa}); out.tempo = pa / beat; out.beatMatched = true;
        out.aLead = ta - 0.5; out.aEntry = out.aAt(0); out.loopBars = c.loop / ga.meter; if (c.left) out.left = std::max(0.0, contentEnd - ta); out.bars = out.length / (beat * ga.meter);
    } else {
        if (c.left) out.left = std::max(0.0, contentEnd - c.entry);
        if (A.gridUsable(0.6f)) beat = A.beats.size() > 8 ? (A.beats[A.beats.size() - 1] - A.beats[A.beats.size() - 9]) / 8 : 0.5;
        if (c.loop && c.pre) {
            // La dernière mesure revient `pre / loop` fois ; `swap` : le premier temps du second titre, où tout s'arrête.
            const Grid ga = Grid::of(A, 1); const double a0 = ga.time(c.ia - c.loop), a1 = ga.time(c.ia), bar = a1 - a0; const int turns = c.pre / c.loop; double t = c.swap - turns * bar; beat = bar / c.loop;
            out.lead = 0.5 - t; out.map = {{-out.lead, a1 - 0.5}, {t, a1}}; for (int i = 0; i < turns; i++) { out.map.push_back({t, a0, true}); t += bar; out.map.push_back({t, a1}); }
            out.map.push_back({out.length, a1 + out.length - c.swap}); out.aLead = a1 - 0.5; out.aEntry = out.aAt(0); out.loopBars = c.loop / ga.meter;
        } else {
            out.lead = 0.5; out.aEntry = c.entry - c.swap; if (c.technique == Technique::fade) out.aEntry = c.entry; out.aLead = std::max(0.0, out.aEntry - 0.5); out.map = {{-0.5, out.aEntry - 0.5}, {out.length, out.aEntry + out.length}};
        }
    }

    /// Retard de l'écho : les trois quarts d'un temps, ou d'un temps compté en deux quand le tempo est rapide. Trop court, il mitraille.
    auto echo = [](double b) { double e = b * 0.75; while (e < 0.42) e *= 2; return e; };

    /// Seconde du second titre (prolongé) entendue à l'instant `t`.
    auto bx = [&](double t) { if (out.head.empty() || t <= 0) return bStart + t; const double h = c.reach, q = out.headTempo > 0 ? 1 / out.headTempo - 1 : 0; auto at = [&](double x) { const double u = clamp(x / h, 0.0, 1.0); return x + q * h * (u - u * u * u + u * u * u * u / 2); }; double x = t; for (int i = 0; i < 12; i++) x += t - at(x); return bStart + x; };

    // MARK: Automations
    auto& L = out.lanes; const double P = out.swap, D = out.length; const bool soft = r.style == Style::soft; const float kill = soft ? -18 : -26;
    switch (c.technique) {
    case Technique::bassSwap: case Technique::eq: case Technique::filter: case Technique::loopOut: case Technique::dropSwap: case Technique::cut: case Technique::ride: {
        const bool eq = c.technique == Technique::eq || c.technique == Technique::filter, abrupt = c.technique == Technique::cut || c.technique == Technique::dropSwap;
        const double bar = beat * A.meter, half = (soft ? 2 : 1) * beat, s0 = std::max(0.0, P - half), s1 = P;  // tout est en place sur le premier temps
        // Les basses changent de main quand celles du second arrivent, ou dépassent celles du premier : son intro peut ne pas en avoir encore.
        double Q = P; if (!abrupt && c.loop == 0 && D - P > 1.5 * bar) {
            const double full = quantile(B.bass, 0.6) - 9; auto has = [&](double t) { const double x = bx(t), b = level(B.bass, x, x + bar), a = out.aAt(t); return b > full || b + r.gainB > level(A.bass, a, a + bar) + r.gainA - 3; };
            if (!has(P)) { Q = P + 0.7 * (D - P); for (int k = A.meter; k <= c.out; k += A.meter) { double t = P; for (auto& m : out.map) if (std::fabs(m.t - (P + k * beat)) < std::fabs(t - (P + k * beat))) t = m.t; if (t >= Q) break; if (has(t)) { Q = t; break; } } }
        }
        // Le premier garde sa place jusque-là, sauf si les deux chantent.
        double sung2 = 0; for (double t = P; t < Q; t += kStep) sung2 += va.at(out.aAt(t)) >= 0.5 && vb.at(bx(t)) >= 0.5 ? kStep : 0;
        bool late = Q > P + 0.5 * bar; const double q0 = Q - half, q1 = Q;
        // Échange de DJ, au milieu : le second arrive avec ses seules percussions ; sur un premier temps, basses et batterie changent de
        // main, après un temps sans basses qui l'annonce ; le premier ne garde que sa voix et ses mélodies, puis part filtré.
        double H = -1; const bool staged = !abrupt && !soft && c.technique != Technique::ride && !c.bed && !c.lean && P > std::max(3 * bar, 7.0);
        if (staged) {
            const double full = quantile(B.bass, 0.6) - 5; double best = 0.2;
            for (int k : {12, 8, 6, 4, 3, 2}) {
                double t = -1; for (auto& m : out.map) if (std::fabs(m.t - (P - k * bar)) < (t < 0 ? 0.6 * beat : std::fabs(t - (P - k * bar)))) t = m.t;
                if (t < 3.5 || P - t < 3.5) continue;
                const double part = t / P, x = bx(t), on = level(B.bass, x, x + bar), then = level(B.bass, x + bar, x + std::max(2 * bar, P - t)); if (on < full || then < full - 3) continue;
                const double a = out.aAt(t); if (on + r.gainB < level(A.bass, a - bar, a) + r.gainA - 9) continue;  // des basses bien plus faibles : l'échange viderait le son
                const double note = 1 - 2 * std::fabs(part - 0.5) + (k % 4 == 0 ? 0.25 : k % 2 == 0 ? 0.1 : 0); if (note > best) { best = note; H = t; }
            }
        }
        // Le premier n'a déjà plus de basses et celles du second attendent : elles entrent tout de suite, au lieu de laisser le son vide.
        if (H < 0 && !soft && c.technique != Technique::ride && !c.bed && !c.lean && P > std::max(3 * bar, 7.0)) {
            const double low = quantile(A.bass, 0.6) - 12;
            for (auto& m : out.map) { const double k = (P - m.t) / bar; if (m.t < std::max(3.5, 0.35 * P) || P - m.t < 3 || std::fabs(k - std::round(k)) * bar > 0.3 * beat) continue; const double a = level(A.bass, m.a, out.aAt(P - 0.3)); if (a < low && level(B.bass, bx(m.t), bx(P)) + r.gainB > a + r.gainA + 8) { H = m.t; break; } }
        }
        if (H > 0) late = false;
        double sings = 0; for (double z = std::max(P - 2 * bar, 0.0); z < P; z += kStep) sings += va.at(out.aAt(z)) >= 0.5 ? kStep : 0;
        // Second titre : entre sans basses, prend sa place au relais.
        if (H > 0) {
            const double in = std::min({H * 0.7, std::max(2 * bar, 4.0), 6.0}), on = std::max(in + 0.1, H - bar); line(L[bVolume], 0, kMute); line(L[bVolume], 0.05, -20); line(L[bVolume], in * 0.55, -7); line(L[bVolume], in, -1.5f); line(L[bVolume], on, -1.5f); line(L[bVolume], H, 0); line(L[bHigh], 0, -8); line(L[bHigh], in, 0);
            line(L[bLow], H - 0.4 * beat, kill); line(L[bLow], H, 0); line(L[bMid], 0, -10); line(L[bMid], on, -6); line(L[bMid], H, 0);
        }
        else if (c.bed) { fadeIn(L[bVolume], 0, std::min(bar, P * 0.5), 0); }
        else if (P > 1.5 * bar) { double in = clamp(P * 0.45, bar, std::max(5.0, 2 * bar)); const float v = (float)lift(bStart, bx(P)) - 1.5f; fadeIn(L[bVolume], 0, in, v); line(L[bVolume], std::max(in, P - bar), v); line(L[bVolume], std::max(in + 0.1, P - beat), 0); }
        else if (P > 0.3 * bar) fadeIn(L[bVolume], 0, P * 0.8);
        else { line(L[bVolume], 0, 0); }
        if (H > 0) {}
        else if (late) { line(L[bLow], q0, kill); line(L[bLow], q1, 0); }
        else if (P > 0.3 * bar) { const double early = D - P > 0.6 * bar ? 0 : half; line(L[bLow], std::max(0.0, s0 - early), kill); line(L[bLow], s1 - early * 0.5, 0); }
        if (H < 0 && P > 0.3 * bar) { if (eq) { line(L[bMid], 0, -8); line(L[bMid], P * 0.5, -3); line(L[bMid], P, 0); line(L[bHigh], 0, -5); line(L[bHigh], P * 0.4, 0); } else { line(L[bMid], 0, -4); line(L[bMid], P, 0); } }
        // Premier titre : perd ses basses au relais, puis s'efface.
        double voiced = 0; for (double z = std::max(H, 0.0); z < P; z += kStep) voiced += va.at(out.aAt(z)) >= 0.5 ? kStep : 0;
        const float thin = voiced > 0.3 * (P - H) ? -0.5f : -3;  // sa voix reste devant, sur la batterie du second
        if (H > 0) { line(L[aLow], H - beat, 0); line(L[aLow], H - 0.5 * beat, kill); const double w = std::min(bar, 0.6 * (P - H)); line(L[aMid], H - 0.3 * beat, 0); line(L[aMid], H + w, thin); line(L[aHigh], H - 0.3 * beat, 0); line(L[aHigh], H + w, -7); }
        // Montée : filtré de plus en plus haut sur ses deux dernières mesures, il laisse le second tomber avec ses basses et sa batterie.
        const bool rise = H < 0 && !late && !soft && c.technique != Technique::ride && !c.bed && !c.lean && D - P < 1.9 * bar && P > std::max(3.9 * bar, 6.0) && level(B.bass, bx(P), bx(P) + 2 * bar) > fullB && level(B.loud, bx(P), bx(P) + 2 * bar) > refB - 5;
        if (rise) { line(L[aHighPass], P - 2 * bar, 20); line(L[aHighPass], P - bar, 130); line(L[aHighPass], P, 520); if (D > P + 0.6 * bar) line(L[aHighPass], D, 1100); }
        // L'intro du second n'a pas de basses à échanger : sur les quatre dernières mesures, ce sont les aigus et les médiums qui changent de main.
        else if (H < 0 && eq && !late && !soft && D - P < 0.6 * bar && P > std::max(6 * bar, 8.0)) { const double z = P - 4 * bar; line(L[aHigh], z - beat, 0); line(L[aHigh], z, -7); line(L[aMid], z, 0); line(L[aMid], P - 2 * bar, -2); line(L[aMid], P, -4); }
        if (c.keep) {
            // Le second a un passage calme : la batterie du premier, sans basses ni médiums, le porte jusqu'à sa reprise, puis s'arrête net, en écho.
            if (H < 0) { line(L[aLow], late ? q0 : P > 0.3 * bar ? s0 : -std::min(out.lead, beat), 0); line(L[aLow], late ? q1 : P > 0.3 * bar ? s1 : 0, kill); line(L[aMid], P, 0); line(L[aMid], P + 2 * beat, -9); }
            else { line(L[aMid], P, thin); line(L[aMid], P + 2 * beat, -9); line(L[aHigh], P - 0.5 * beat, -7); line(L[aHigh], P, 0); }
            const double last = std::max(beat, 0.6); line(L[aVolume], P - 0.5 * beat, 0); line(L[aVolume], P + 0.5 * beat, 1.5f); line(L[aVolume], D - last, 1.5f); line(L[aVolume], D, kMute);
            line(L[aHighPass], D - 4 * beat, 20); line(L[aHighPass], D, 700); out.echoTime = echo(beat); line(L[aEcho], D - last, kMute); line(L[aEcho], D - last * 0.5, -9); line(L[aEcho], D - 0.02, -9); line(L[aEcho], D, kMute);
            if (!late || Q < D - bar) { line(L[bLow], D - beat, 0); line(L[bLow], D - 0.75 * beat, kill); line(L[bLow], D - 0.25 * beat, kill); line(L[bLow], D, 0); }  // un souffle avant la reprise
        } else if (D - P > 0.6 * bar) {
            if (H > 0) {}
            else if (late) { line(L[aLow], q0, 0); line(L[aLow], q1, kill); }
            else if (P > 0.3 * bar) { line(L[aLow], s0, 0); line(L[aLow], s1, kill); }
            else { line(L[aLow], -std::min(out.lead, beat), 0); line(L[aLow], 0, kill); }  // B arrive avec ses basses : A les quitte sur le dernier temps
            double hold = P + (D - P) * (abrupt ? 0 : 0.25); if (late && sung2 < 1) hold = std::max(hold, std::min(Q, P + 0.7 * (D - P))); line(L[aVolume], P, 0); L[aVolume].points.back().v = 0; if (hold > P + 0.05) line(L[aVolume], hold, -1.5f); fadeOut(L[aVolume], hold + 0.01, D, hold > P + 0.05 ? -1.5f : 0);
            const double R = late && sung2 < 1 ? Q : P;
            if (H > 0) { line(L[aMid], P, thin); line(L[aMid], P + (D - P) * 0.5, -10); }
            else if (eq) { line(L[aMid], R * 0.5, 0); line(L[aMid], R > 0.3 * bar ? R : R + (D - R) * 0.2, -4); line(L[aMid], R + (D - R) * 0.5, -10); line(L[aHigh], R, 0); line(L[aHigh], R + (D - R) * 0.6, -8); }
            else { line(L[aMid], R, 0); line(L[aMid], R + (D - R) * 0.5, -5); }
            if (c.technique == Technique::filter) { line(L[aHighPass], R, 20); line(L[aHighPass], D, 900); }
            // Sortie de DJ : sur huit secondes au moins, s'il y a la place, le premier titre s'amincit et recule, puis sa dernière frappe part en écho.
            else if (!soft && D - P > 1.9 * bar) {
                const double w = std::min(std::max(4 * bar, 9.0), (D - P) * 0.8), z = std::max(P + 0.02, D - w), last = std::max(beat, 0.6); line(L[aHighPass], z, 20); line(L[aHighPass], D - w * 0.35, H > 0 ? 300 : 160); line(L[aHighPass], D, H > 0 ? 1100 : 450);
                L[aVolume].points.clear(); line(L[aVolume], P, 0); if (z > P + 0.5) line(L[aVolume], z, -1.5f); line(L[aVolume], D - w * 0.4, -6); line(L[aVolume], D - last, -12); line(L[aVolume], D, kMute);
                out.echoTime = echo(beat); line(L[aEcho], D - 3 * last, kMute); line(L[aEcho], D - 2 * last, -4); line(L[aEcho], D - 0.02, -4); line(L[aEcho], D, kMute);
            }
        } else if (H > 0) {
            // Il part sur le relais : filtré sur ses deux dernières mesures, ou en écho s'il chante jusque-là.
            const double last = std::max(beat, 0.6); out.echoTime = echo(beat);
            if (sings < 2 && P - H > 2.5 * bar) { const double z = P - 2 * bar; line(L[aVolume], z, 0); line(L[aVolume], P - bar, -3); line(L[aVolume], P - last, -8); line(L[aHighPass], z, 20); line(L[aHighPass], P - bar, 350); line(L[aHighPass], P, 1100); line(L[aMid], P, -8); }
            else { line(L[aVolume], P - std::max(2 * beat, 1.0), 0); line(L[aVolume], P - 0.04, -6); }
            line(L[aVolume], P, kMute); line(L[aEcho], P - 3 * last, kMute); line(L[aEcho], P - 2 * last, -5); line(L[aEcho], P - 0.02, -5); line(L[aEcho], P, kMute);
        } else {
            // Pas de place après le relais : A s'efface en un temps, ou net pour une coupe.
            const bool ride = c.technique == Technique::ride;
            if (ride && P < 1.5 * bar) { line(L[aHighPass], out.map[1].t, 20); line(L[aHighPass], P, 180); }  // il part d'un coup : la boucle s'allège avant
            else if (c.pre && !rise && P > 3.5 * bar) { line(L[aHighPass], P - 2 * bar, 20); line(L[aHighPass], P - bar, 110); line(L[aHighPass], P, 480); }
            else if ((c.pre || ride) && !rise) { line(L[aHighPass], std::max(0.0, P - std::max(bar, 1.8)), 20); line(L[aHighPass], P, 200); }  // les basses tiennent jusqu'à la dernière mesure
            // Sous une intro déjà lancée, la boucle recule avant de partir : son arrêt ne fait pas de trou.
            const float away = (c.pre || ride) && P > 3.5 * bar && !c.bed && !c.lean ? (c.pre ? -5.0f : -4.0f) : 0.0f;
            double f = abrupt ? 0.03 : ride ? 0.06 : std::min(P > 3.5 * bar ? std::min((rise ? 1.0 : 1.5) * bar, 3.5) : beat * (c.pre ? 0.5 : 2), std::max(0.05, P)); if (c.lean) { const double w = std::min(bar, P * 0.4); line(L[aLow], -std::min(beat, out.lead), 0); line(L[aLow], 0, -14); line(L[aMid], -std::min(beat, out.lead), 0); line(L[aMid], w, -9); } else { line(L[aLow], ride ? P - beat : std::max(0.0, P - (c.pre ? beat : half * 2)), 0); line(L[aLow], P, abrupt ? 0 : kill); } if (c.bed) { line(L[aVolume], 0, 0); line(L[aVolume], std::min(2 * bar, P * 0.6), c.lean ? -0.5f : -5.0f); } if (away < 0) line(L[aVolume], std::max(0.1, P - (c.pre ? std::max(4 * bar, 6.0) : std::max(2 * bar, 4.0))), 0);
            fadeOut(L[aVolume], P - f, ride ? P : std::max(P, D), c.lean ? -0.5f : c.bed ? -5.0f : away);
            // Le second reprend presque à vide : le premier s'y éteint en réverbération, au lieu de laisser un trou.
            if (!soft && !ride && P > 3.5 * bar && level(B.loud, bx(P + 0.6), bx(P + 0.6 + bar)) + r.gainB < level(A.loud, out.aEntry, out.aAt(P - 0.3)) + r.gainA - 11) { line(L[aReverb], P - 1.5 * bar, kMute); line(L[aReverb], P - 0.75 * bar, -12); line(L[aReverb], P, -5); }
            // La dernière frappe de la boucle s'éteint en écho sous l'arrivée du second titre.
            if (ride || c.pre || (!abrupt && !soft && P > 3.5 * bar)) { out.echoTime = echo(beat); line(L[aEcho], P - beat, kMute); line(L[aEcho], P - beat * 0.5, away < 0 ? -9 : -11); }
        }
        break;
    }
    case Technique::echoOut:
        // L'écho s'entend sous le second titre : il revient sur ses temps à lui, pas sur ceux du premier.
        { double e = B.gridUsable(0.6f) ? 60 / B.bpm : beat; while (e > 1.42 * beat) e /= 2; while (e < 0.7 * beat) e *= 2; out.echoTime = echo(e); }
        line(L[aEcho], P - beat * 1.0, kMute); line(L[aEcho], P - beat * 0.5, -7); line(L[aVolume], P, 0); line(L[aVolume], P + 0.02, kMute); line(L[bVolume], 0, 0);
        if (c.pre) { const double w = std::min(c.pre * beat, std::max(c.loop / std::max(1, out.loopBars) * beat, 2.0)); line(L[aHighPass], P - w, 20); line(L[aHighPass], P, 320); line(L[aLow], P - w, 0); line(L[aLow], P, -8); }
        break;
    case Technique::reverbOut:
        line(L[aReverb], -0.5, kMute); line(L[aReverb], -0.1, -8); line(L[aVolume], 0, 0); line(L[aVolume], 0.03, kMute); line(L[bVolume], 0, 0); break;
    default: {  // fondu : le premier titre garde sa place tant qu'il chante
        const bool quiet = curve(B.loud, B.start + 1) < refB - 8; const double sings = clamp((voiceEnd - out.aEntry) / D, 0.0, 0.75); fadeOut(L[aVolume], D * std::max(fades ? 0.5 : 0.12, sings), D); fadeIn(L[bVolume], 0, D * (quiet ? 0.35 : 0.7));
        line(L[aLow], D * 0.3, 0); line(L[aLow], D * 0.6, -14); line(L[bLow], D * 0.3, -14); line(L[bLow], D * 0.6, 0);
        if (soft && D >= 6) { line(L[aHigh], D * 0.2, 0); line(L[aHigh], D, -8); }
        break;
    } }

    // MARK: Sonie constante
    {
        auto split = [&](const Analysis& x, double t) { std::array<double, 3> v{std::pow(10, curve(x.bass, t) / 10), std::pow(10, curve(x.mid, t) / 10), std::pow(10, curve(x.high, t) / 10)}; double s = v[0] * 0.5 + v[1] + v[2] + 1e-12, p = std::pow(10, curve(x.loud, t) / 10); v[0] *= 0.5 * p / s; v[1] *= p / s; v[2] *= p / s; return v; };
        auto pw = [](double d) { return std::pow(10, d / 10); };
        std::vector<Point> m; const double ra = (c.technique == Technique::ride ? level(A.loud, c.entry - 8, c.entry) : level(A.loud, out.aEntry - 8, out.aEntry + std::min(8.0, out.swap))) + r.gainA, rb = level(B.loud, bStart + std::min(out.swap, D * 0.7), bStart + out.swap + 12) + r.gainB;
        for (double t = 0; t <= D + 0.01; t += 0.5) {
            auto a = split(A, out.aAt(t)), b = split(B, bx(t)); double ga = pw(L[aVolume].at(t) + r.gainA), gbv = pw(L[bVolume].at(t) + r.gainB);
            double sum = ga * (a[0] * pw(L[aLow].at(t)) + a[1] * pw(L[aMid].at(t)) + a[2] * pw(L[aHigh].at(t))) + gbv * (b[0] * pw(L[bLow].at(t)) + b[1] * pw(L[bMid].at(t)) + b[2] * pw(L[bHigh].at(t)));
            double x = smoothstep(t / std::max(1.0, D)), target = ra + (rb - ra) * x; m.push_back({t, (float)clamp(0.8 * (target - 10 * std::log10(sum + 1e-9)), -3.0, 2.0)});
        }
        std::vector<Point> s; for (size_t i = 0; i < m.size(); i++) { double v = 0; int n = 0; for (int k = -4; k <= 4; k++) if ((int)i + k >= 0 && i + k < m.size()) { v += m[i + k].v; n++; } s.push_back({m[i].t, (float)(v / n)}); }
        if (s.size() > 8 && !(c.technique == Technique::echoOut || c.technique == Technique::reverbOut || c.technique == Technique::cut)) { for (size_t i = 0; i < s.size(); i++) { double edge = std::min({1.0, s[i].t / 2, (D - s[i].t) / 2}); s[i].v *= (float)std::max(0.0, edge); } for (size_t i = 0; i < s.size(); i += 2) L[makeUp].points.push_back(s[i]); L[makeUp].points.push_back({D, 0}); }
    }

    // Second titre parti plus tôt, muet : tout se décale, et il apparaît un cheveu avant son premier temps pour ne pas en rogner l'attaque.
    if (c.mute > 0) {
        const double z = c.mute; auto& v = L[bVolume].points; for (auto& l : L) for (auto& q : l.points) q.t += z;
        for (auto& m : out.map) m.t += z;
        out.lead -= z; out.swap += z; out.length += z; out.bStart = bStart - z;
        if (out.lead < 0.5) { const double more = 0.5 - out.lead; out.map[0] = {-0.5, out.map[0].a - more}; out.lead = 0.5; out.aLead -= more; }
        out.aEntry = out.aAt(0); if (v.empty()) v.push_back({z, 0}); if (v[0].v > kMute) { const float first = v[0].v; v.insert(v.begin(), {{z - 0.05, kMute}, {z - 0.02, first}}); }
    }

    if (c.matched) {
        out.reasons.push_back(text(out.head.empty() || std::fabs(out.headTempo - 1) < 0.0005 ? "Calé : %.1f vers %.1f BPM, le premier titre glisse de %.1f %%." : out.headTempo < 1 ? "Calé : %.1f vers %.1f BPM, le second titre entre ralenti puis accélère de %.1f %%." : "Calé : %.1f vers %.1f BPM, le second titre entre accéléré puis ralentit de %.1f %%.", A.bpm, B.bpm, out.head.empty() || std::fabs(out.headTempo - 1) < 0.0005 ? (out.tempo - 1) * 100 : std::fabs(out.headTempo - 1) * 100));
        if (out.introTimes) out.reasons.push_back(text(out.introTimes > 1 ? "Passage sans voix du second titre joué avant son début : %.0f mesures, %.0f fois (pris à %.0f s)." : "Passage sans voix du second titre joué avant son début : %.0f mesures, %.0f fois (pris à %.0f s).", out.introBars, out.introTimes, ext.src));
        if (out.loopBars) out.reasons.push_back(text(out.loopBars > 1 ? "Fin du premier titre répétée : boucle de %.0f mesures." : "Fin du premier titre répétée : boucle d'une mesure.", out.loopBars));
        out.reasons.push_back(text("%.0f mesures, relais après %.0f.", out.bars, out.swap / (beat * A.meter)));
        if (c.relay) out.reasons.push_back("Le second titre part de son début sous les dernières phrases du premier, et prend les basses quand le chant s'arrête.");
        if (c.keep) out.reasons.push_back("La batterie du premier porte le passage calme du second, jusqu'à ce qu'il reparte.");
    } else if (c.technique == Technique::ride) {
        const std::string loop = out.loopBars > 1 ? text("boucle de %.0f mesures", out.loopBars) : std::string("boucle d'une mesure"), way = out.tempo > 1 ? "accélère" : "ralentit";
        out.reasons.push_back(text(std::fabs(out.tempo - 1) > 0.06 ? "Tempos éloignés (%.1f et %.1f) : " : "Tempos proches (%.1f et %.1f) : ", A.bpm, B.bpm) + "la fin du premier titre tourne (" + loop + (c.src < c.ia - c.loop ? ", passage repris plus tôt" : "") + ") et " + way + text(" de %.0f %%.", std::fabs(out.tempo - 1) * 100));
        out.reasons.push_back(c.in < A.meter ? text("Tempo rejoint en %.0f mesures, puis le second titre part sur son premier temps.", c.turn / (double)A.meter) : text("Tempo rejoint en %.0f mesures, puis l'intro du second titre se pose dessus, calée (%.0f mesures).", c.turn / (double)A.meter, c.in / (double)A.meter));
        if (c.open - (B.start > 0.25 ? std::max(0.0, B.start - 0.1) : 0) > 0.3) out.reasons.push_back(text("Intro du second titre raccourcie de %.0f s, sans voix.", c.open - B.start));
        if (c.bed) out.reasons.push_back(c.lean ? "Intro très douce : seule la batterie de la boucle la porte, jusqu'à l'entrée de la sienne." : "Intro très douce : la boucle baisse et la porte jusqu'à l'entrée de la batterie.");
    } else if (!c.left) out.reasons.push_back(text("%.0f s, centré sur la fin de la musique (%.0f s).", out.length, contentEnd));
    if (out.left > 2) out.reasons.push_back(text(voiceEnd <= contentEnd - out.left + 0.5 ? "Départ %.0f s avant la fin : le chant est terminé." : leadEnd <= contentEnd - out.left + 0.5 ? "Départ %.0f s avant la fin : il ne reste que des mots isolés." : heard.after(contentEnd - out.left) >= 0.6 ? "Départ %.0f s avant la fin, entre deux phrases : la suite a déjà été entendue." : "Départ %.0f s avant la fin, entre deux phrases.", out.left));
    if (A.outroKey.number && B.introKey.number) out.reasons.push_back(text(harm >= 0.75 ? "Tonalités compatibles (%.0f et %.0f sur la roue)." : harm >= 0.5 ? "Tonalités neutres (%.0f et %.0f sur la roue)." : "Tonalités éloignées (%.0f et %.0f sur la roue).", A.outroKey.number, B.introKey.number));
    if (!va.certain || !vb.certain) out.reasons.push_back("Sans paroles synchronisées, la voix n'est qu'estimée.");
    // Même à vitesse égale, le début du second titre est rendu avec la fin du premier quand le fichier laisse la place : les deux
    // sont alors calés à l'échantillon, et le second lecteur a le temps de s'accorder en silence avant de prendre la suite.
    if (out.head.empty()) if (const double h = std::min(6.5, A.duration - 2.2 - (c.loop ? out.aLead + out.lead : out.aEntry)); h >= 3 && B.duration - bStart > h + kHold + 20) { out.hand = h; out.bHand = bStart + h; out.head = {{0, bStart}, {h, out.bHand}, {h + kHold + 0.5, out.bHand + kHold + 0.5}}; }
    (void)voiceIn; return out;
}
}  // namespace

std::string Plan::json() const {
    JsonWriter w; w.open(); w.str("technique", name(technique)).str("label", label(technique)).str("style", name(style)).flag("beatMatched", beatMatched).num("score", score);
    w.num("aLead", aLead, 4).num("aEntry", aEntry, 4).num("bStart", bStart, 4).num("lead", lead, 4).num("length", length, 4).num("swap", swap, 4).num("tempo", tempo, 5).num("echoTime", echoTime, 4).num("bars", bars, 1);
    if (!head.empty()) { w.num("hand", hand, 5).num("bHand", bHand, 5).num("headTempo", headTempo, 5).num("introBars", introBars, 0).num("introTimes", introTimes, 0); if (ebb[0] < 0 || ebb[1] < 0 || ebb[2] < 0) w.num("ebbFrom", ebbFrom, 4).num("ebbTo", ebbTo, 4).num("ebbLow", ebb[0], 2).num("ebbMid", ebb[1], 2).num("ebbHigh", ebb[2], 2); w.openArray("head"); for (auto& p : head) { w.open().num("t", p.t, 5).num("a", p.a, 5); if (p.jump) w.flag("jump", true); w.close(); } w.closeArray(); }
    if (loopBars) w.num("loopBars", loopBars, 0);
    if (left > 0) w.num("left", left, 1);
    w.open("scores").num("rhythm", scores[0], 2).num("harmony", scores[1], 2).num("energy", scores[2], 2).num("phrase", scores[3], 2).num("length", scores[4], 2).num("voice", scores[5], 2).close();
    w.openArray("map"); for (auto& p : map) { w.open().num("t", p.t, 5).num("a", p.a, 5); if (p.jump) w.flag("jump", true); w.close(); } w.closeArray();
    w.open("lanes"); for (int i = 0; i < kParams; i++) if (!lanes[i].points.empty()) { w.openArray(kParamNames[i]); for (auto& p : lanes[i].points) w.open().num("t", p.t).num("v", p.v, 2).close(); w.closeArray(); } w.close();
    w.openArray("reasons"); for (auto& r : reasons) w.str(nullptr, r); w.closeArray();
    w.openArray("others"); for (auto& o : others) w.open().str("technique", o.first).num("score", o.second).close(); w.closeArray();
    return w.close().out;
}

bool parse(const std::string& t, Request& r) {
    Json j; if (!Json::parse(t, j) || j.type != Json::object) return false;
    auto s = j["style"].str("normal"); r.style = s == "soft" ? Style::soft : s == "energetic" ? Style::energetic : s == "auto" ? Style::automatic : Style::normal;
    r.sameAlbum = j["sameAlbum"].flag(); r.mixAlbums = j["mixAlbums"].flag(); r.from = j["from"].num(); r.gainA = j["gainA"].num(); r.gainB = j["gainB"].num(); r.last = techniqueNamed(j["last"].str()); r.lastLength = j["lastLength"].num();
    auto read = [](const Json& l) { std::vector<Lyric> v; for (auto& x : l.a) v.push_back({x["time"].num(), (int)x["length"].num()}); return v; };
    r.lyricsA = read(j["lyricsA"]); r.lyricsB = read(j["lyricsB"]); r.instrumentalA = j["instrumentalA"].flag(); r.instrumentalB = j["instrumentalB"].flag(); return true;
}

}  // namespace automix
