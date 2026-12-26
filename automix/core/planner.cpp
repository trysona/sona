#include "planner.hpp"
#include "dsp.hpp"
#include "json.hpp"

namespace automix {
namespace {

const char* const kNames[] = {"none", "fade", "bassSwap", "eq", "filter", "echoOut", "reverbOut", "loopOut", "cut", "dropSwap"};
const char* const kLabels[] = {"Enchaînement direct", "Fondu", "Échange de basses", "EQ progressif", "Filtre", "Sortie en écho", "Sortie en réverbération", "Boucle de sortie", "Coupe sur le temps", "Échange de drop"};

std::string text(const char* f, double a, double b = 0, double c = 0) { char s[200]; std::snprintf(s, sizeof s, f, a, b, c); for (char* p = s; *p; p++) if (*p == ',' && p > s && p[-1] >= '0' && p[-1] <= '9' && p[1] >= '0' && p[1] <= '9') *p = '.'; return s; }

// MARK: - Voix

/// Probabilité de chant par pas. Les paroles synchronisées font foi ; sinon le réseau, qui rate des voix : on garde un doute.
struct Voice {
    std::vector<float> p; bool certain = false;
    Voice(const Analysis& a, const std::vector<Lyric>& lyrics, bool instrumental) : p(a.loud.size(), 0) {
        std::vector<std::pair<double, double>> z;
        for (size_t i = 0; i < lyrics.size(); i++) {
            if (lyrics[i].length <= 0 || lyrics[i].time < 0 || lyrics[i].time > a.duration) continue;
            double d = clamp(1.0 + 0.075 * lyrics[i].length, 1.5, 8.0); double e = lyrics[i].time + d; if (i + 1 < lyrics.size() && lyrics[i + 1].time > lyrics[i].time) e = std::min(e, lyrics[i + 1].time);
            z.push_back({lyrics[i].time, e});
        }
        certain = z.size() >= 4;
        double ref = quantile(a.mid, 0.6);
        // Un réseau muet sur tout le titre ne prouve rien (instrumental, ou voix ratée) ; s'il a entendu une voix ailleurs, son silence compte.
        int heard = 0; for (float v : a.voice) heard += v > 0.1f; const float doubt = instrumental ? 0.05f : heard > 10 ? 0.18f : 0.42f;
        for (size_t i = 0; i < p.size(); i++) {
            float n = i < a.voice.size() ? a.voice[i] : 0, m = i < a.mid.size() ? a.mid[i] : -70;
            if (certain) p[i] = n > 0.4f ? 0.6f : n > 0.1f ? 0.3f : 0;
            else p[i] = n > 0.25f ? 0.95f : n > 0.08f ? 0.75f : n > 0.03f ? 0.5f : m > ref - 6 ? doubt : 0.1f;
        }
        if (certain) for (auto& s : z) for (int i = std::max(0, (int)((s.first - 0.1) / kStep)); i <= (int)((s.second - 0.05) / kStep) && i < (int)p.size(); i++) p[i] = 1;
    }
    double at(double t) const { int i = (int)(t / kStep); return t >= 0 && i < (int)p.size() ? p[i] : 0; }
    /// Fin du dernier passage chanté (0 si aucun).
    double last(double before) const { for (int i = std::min((int)p.size(), (int)(before / kStep)); i-- > 0;) if (p[i] >= 0.5f && (certain || (i > 0 && p[i - 1] >= 0.5f))) return (i + 1) * kStep; return 0; }
    double first(double after) const { for (int i = std::max(0, (int)(after / kStep)); i < (int)p.size(); i++) if (p[i] >= 0.5f && (certain || (i + 1 < (int)p.size() && p[i + 1] >= 0.5f))) return i * kStep; return 1e9; }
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
    if (t < a.start + 1.2 * bl) s = std::max(s, 0.8);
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

struct Limits { double tempo, minBars, maxBars, minConfidence; bool filter, echo, loop, cut, drop; };
Limits limits(Style s) {
    if (s == Style::soft) return {0.035, 8, 24, 0.6, false, false, false, false, false};
    if (s == Style::energetic) return {0.06, 2, 32, 0.5, true, true, true, true, true};
    return {0.05, 4, 32, 0.55, true, true, false, false, false};
}

struct Candidate {
    Technique technique = Technique::none; double score = -9; bool matched = false;
    int ia = 0, ib = 0, in = 0, out = 0;       // battements d'alignement, durées avant et après (battements)
    double entry = 0, length = 0, swap = 0;    // sans calage : position d'entrée dans A, durée, relais
    double factor = 1; int loop = 0;           // battements bouclés
    std::array<float, 6> s{};
};

}  // namespace

const char* const kParamNames[kParams] = {"aVolume", "aLow", "aMid", "aHigh", "aHighPass", "aEcho", "aReverb", "bVolume", "bLow", "bMid", "bHigh", "makeUp"};
const char* name(Technique t) { return kNames[(int)t]; }
const char* label(Technique t) { return kLabels[(int)t]; }
Technique techniqueNamed(const std::string& s) { for (int i = 0; i < 10; i++) if (s == kNames[i]) return (Technique)i; return Technique::none; }

float Lane::at(double t) const {
    if (points.empty()) return 0;
    if (t <= points.front().t) return points.front().v;
    if (t >= points.back().t) return points.back().v;
    size_t i = 1; while (points[i].t < t) i++;
    auto& p = points[i - 1]; auto& q = points[i]; double d = q.t - p.t; return d <= 0 ? q.v : (float)(p.v + (q.v - p.v) * smoothstep((t - p.t) / d));
}

Plan plan(const Analysis& A, const Analysis& B, const Request& r) {
    Plan out; const Limits lim = limits(r.style);
    auto stop = [&](const std::string& why) { out = Plan(); out.aLead = out.aEntry = A.duration; out.reasons.push_back(why); return out; };
    if (r.sameAlbum && !r.mixAlbums) return stop("Album écouté dans l'ordre : pas de mix.");
    double lenA = A.end - A.start, lenB = B.end - B.start;
    if (A.loud.empty() || B.loud.empty() || A.duration <= 0) return stop("Analyse absente : pas de mix.");
    if (lenA < 40 || lenB < 40) return stop("Titre trop court : pas de mix.");
    const Voice va(A, r.lyricsA, r.instrumentalA), vb(B, r.lyricsB, r.instrumentalB);
    const double refA = quantile(std::vector<float>(A.loud.begin() + (int)(A.start / kStep), A.loud.end()), 0.6), refB = quantile(B.loud, 0.6);

    // Morceau caché : après un long silence, la musique qui revient est jouée en entier ; on ne mixe qu'à la vraie fin.
    double resumed = 0; { int run = 0; for (double t = A.start + lenA * 0.3; t < A.end; t += kStep) { bool q = curve(A.loud, t) < -52; if (!q && run >= 12) resumed = t + 4; run = q ? run + 1 : 0; } }

    // Ce qui compte encore dans A : jusqu'à la fin, ou jusqu'au début d'un fondu déjà présent dans l'enregistrement.
    const bool fades = A.ending == Ending::fade && A.endingConfidence >= 0.3f;
    double quiet = A.end, meet = A.end; if (fades) for (double t = A.end; t > A.endingStart; t -= kStep) { if (curve(A.loud, t) < refA - 11) quiet = t; if (curve(A.loud, t) < refA - 5) meet = t; }
    const double contentEnd = fades ? quiet : A.ending == Ending::tail ? std::min(A.end, A.endingStart + 0.5) : A.end;
    const double voiceEnd = va.last(contentEnd), voiceIn = vb.first(B.start);
    const double bStart = B.start > 0.25 ? std::max(0.0, B.start - 0.1) : 0;  // silence de tête sauté, jamais de musique
    const double from = std::max({r.from, A.start + lenA * 0.5, resumed});
    if (r.from > A.end - 2.5) return stop("Trop tard pour préparer un mix.");
    const double perLoss = r.style == Style::soft ? 1.0 / 30 : r.style == Style::energetic ? 1.0 / 70 : 1.0 / 45;
    /// Musique de A jamais entendue si A se tait en `t` (secondes, pondérées par le niveau) ; et chant coupé.
    std::vector<double> lost(A.loud.size() + 1, 0), sung(A.loud.size() + 1, 0);
    for (int i = (int)A.loud.size(); i-- > 0;) { double t = i * kStep; bool in = t < contentEnd; lost[i] = lost[i + 1] + (in ? kStep * clamp((A.loud[i] - (refA - 14)) / 10, 0.0, 1.0) : 0); sung[i] = sung[i + 1] + (in && va.p[i] >= 0.5f ? kStep : 0); }
    auto after = [&](const std::vector<double>& c, double t) { int i = clamp((int)(t / kStep + 0.999), 0, (int)c.size() - 1); return c[i]; };
    auto energyScore = [&](double ta, double tb, double span) { double d = level(B.loud, tb, tb + span) + r.gainB - level(A.loud, ta - span, ta) - r.gainA; return clamp(d < 0 ? 1 - std::max(0.0, -d - 3) / 9 : 1 - std::max(0.0, d - 5) / 11, 0.0, 1.0); };

    std::vector<Candidate> best(10); for (int i = 0; i < 10; i++) best[i].technique = (Technique)i;
    auto offer = [&](Candidate c, Technique t, double score) { c.technique = t; c.score = score; if (score > best[(int)t].score + 1e-9) best[(int)t] = c; };

    // MARK: Mix calés sur les temps
    bool grids = A.gridUsable((float)lim.minConfidence) && B.gridUsable((float)lim.minConfidence) && A.meter == B.meter;
    double tempoGap = 1; Grid gb = grids ? Grid::of(B, 1) : Grid(); double harm = harmony(A.outroKey.confidence > 0.15f ? A.outroKey : A.key, B.introKey.confidence > 0.15f ? B.introKey : B.key, 0);
    double factorUsed = 1;
    if (grids) {
        double pb = gb.period(gb.index(4)), pa = Grid::of(A, 1).period((int)A.beats.size() - 12), bestGap = 9;
        for (double f : {1.0, 2.0, 0.5}) { if (f != 1 && A.meter != 4) continue; double gap = std::fabs(pa / f / pb - 1); if (gap < bestGap - 0.005) { bestGap = gap; factorUsed = f; } }
        tempoGap = bestGap;
    }
    const float bars4 = std::min(A.downbeatConfidence, B.downbeatConfidence);
    if (grids && tempoGap <= lim.tempo && bars4 >= 0.25f) {
        Grid ga = Grid::of(A, factorUsed); double conf = std::min(A.tempoConfidence, B.tempoConfidence);
        const int M = ga.meter; const double beat = gb.period(gb.index(4)), barB = beat * M; const double ideal = clamp(16 * barB, 16.0, 30.0) / barB, maxBars = std::min(lim.maxBars, 40 / barB);
        for (int qa = 0; qa < ga.bars(); qa++) {
            const int ia = ga.index(qa); const double ta = ga.time(ia); if (ta < from + 1 || ta > A.end + 0.05) continue;
            const double ba = boundary(A, ga, qa, ta); if (ba < 0.2 && std::fabs(ta - contentEnd) > barB) continue;
            if (after(sung, ta - 0.6) > 16 * barB) continue;
            const double rate = gb.period(gb.index(2)) > 0 ? ga.period(ia) / beat : 1; if (std::fabs(rate - 1) > lim.tempo) continue;
            for (int qb = 0; qb < gb.bars(); qb++) {
                const int ib = gb.index(qb); const double tb = gb.time(ib); if (tb < bStart - 0.05) continue; if (tb > B.start + 80) break;
                const double inBeats = (tb - bStart) / beat; const double inBars = inBeats / M; if (inBars > maxBars) break;
                const double bb = boundary(B, gb, qb, tb); if (bb < 0.2) continue;
                const double entry = ta - (tb - bStart) * rate; if (entry < from) continue;
                // Vitesse réelle sur tout le trajet : un musicien qui presse ou ralentit ne doit pas faire dépasser la limite.
                { const int k = std::max(4, (int)std::ceil(inBeats)); if (std::fabs((ga.time(ia) - ga.time(ia - k)) / (gb.time(ib) - gb.time(ib - k)) - 1) > lim.tempo || std::fabs((ga.time(ia + 8) - ga.time(ia)) / (gb.time(ib + 8) - gb.time(ib)) - 1) > lim.tempo) continue; }
                const double e = energyScore(ta, tb, 4 * barB), phrase = 0.5 * (ba + bb) * (0.6 + 0.4 * bars4), rhythm = (1 - 0.45 * std::pow(std::fabs(rate - 1) / lim.tempo, 2)) * clamp(conf / 0.85, 0.0, 1.0);
                const double room = (A.end - ta) / rate / barB;
                for (double o : {0.0, 1.0, 2.0, 4.0, 8.0, 12.0, 16.0}) {
                    double outBars = std::min(o, room); if (o > 0 && room < o - 0.6 && o != 1) { if (room < 0.3) continue; double prev = o == 2 ? 1 : o == 4 ? 2 : o == 8 ? 4 : o == 12 ? 8 : 12; if (room < prev + 0.4) continue; }
                    const double total = inBars + outBars; if (total > maxBars + 0.6 || total < 0.9) continue;
                    // Chevauchements, pas à pas.
                    double both = 0, early = 0, late = 0, dense = 0, masked = 0, hole = 0; const double T = total * barB, sw = tb - bStart;
                    for (double t = 0.25; t < T; t += kStep) {
                        double a = ta + (t - sw) * rate, pA = va.at(a), pB = vb.at(bStart + t), after01 = t > sw ? (t - sw) / std::max(0.1, T - sw) : 0; double w = 1 - 0.8 * after01;
                        both += pA * pB * w * kStep; if (t < sw - 0.6 * beat) early += (pB >= 0.5 ? 1 : 0) * kStep; if (t > sw + beat) late += (pA >= 0.5 && a < contentEnd ? 1 : 0) * after01 * kStep;
                        double la = curve(A.loud, a) - refA, lb = curve(B.loud, bStart + t) - refB; dense += clamp((la + 8) / 6, 0.0, 1.0) * clamp((lb + 8) / 6, 0.0, 1.0) * w * kStep; hole += clamp((-5 - std::max(la - 12 * after01 * after01, lb)) / 5, 0.0, 1.0) * kStep; if (t < sw && t > 4) masked += clamp((la - lb - 9) / 6, 0.0, 1.0) * kStep;
                    }
                    const double aEnd = ta + outBars * barB * rate, loss = after(lost, aEnd), cut = after(sung, aEnd - 0.4); if (cut > 0.6) continue;
                    const double length = total <= ideal ? clamp(0.25 + 0.75 * total / ideal, 0.0, 1.0) : clamp(1 - (total - ideal) / (2.2 * ideal), 0.3, 1.0);
                    const double voice = clamp(1 - 0.16 * both - 0.25 * early - 0.25 * late, -1.0, 1.0);
                    if (voice < 0.3) continue;
                    double base = 0.03 + 0.26 * rhythm + 0.14 * harm + 0.12 * e + 0.20 * phrase + 0.14 * length + 0.16 * voice - loss * perLoss * 0.6 - 0.006 * dense - 0.012 * masked - 0.025 * std::max(0.0, hole - 1);
                    Candidate c; c.matched = true; c.ia = ia; c.ib = ib; c.in = (int)std::lround(inBeats); c.out = (int)std::lround(outBars * M); c.factor = factorUsed; c.length = T; c.swap = sw; c.entry = entry;
                    c.s = {(float)rhythm, (float)harm, (float)e, (float)phrase, (float)length, (float)voice};
                    if (T >= std::min(lim.minBars * barB, lim.minBars * 1.75) - 0.3) {  // en mesures, ou l'équivalent en secondes d'un tempo lent
                        offer(c, Technique::bassSwap, base + 0.02);
                        offer(c, Technique::eq, base + 0.10 * (0.75 - harm) + 0.004 * std::min(10.0, dense));
                        if (lim.filter && outBars >= 2 && conf >= 0.75) offer(c, Technique::filter, base - 0.05 + 0.18 * (0.75 - harm));
                    }
                    const bool sure = conf >= 0.85 && bars4 >= 0.7f && ba >= 0.7 && bb >= 0.7;
                    if (lim.cut && sure && inBars < 0.3 && outBars <= 1.01 && harm >= 0.55 && e >= 0.8) offer(c, Technique::cut, base + 0.10);
                    if (lim.drop && sure && inBars >= 7.5 && outBars <= 1.01) { double jump = level(B.bass, tb, tb + 2 * barB) - level(B.bass, tb - 2 * barB, tb - 0.2); if (jump > 7 && e >= 0.8) offer(c, Technique::dropSwap, base + 0.12); }
                    // Boucle : la fin instrumentale de A est trop courte pour porter l'intro de B.
                    if (lim.loop && sure && A.steady && B.steady && o == 0 && room < 1.5 && inBars < 4 && ta - 4 * barB * rate > voiceEnd) { Candidate l = c; l.loop = 4 * M; l.out = 8 * M; l.length = (inBars + 8) * barB; l.s[4] = (float)clamp(0.25 + 0.75 * (inBars + 8) / ideal, 0.0, 1.0); offer(l, Technique::loopOut, base + 0.14 * (l.s[4] - length) - 0.02); }
                }
            }
        }
    }

    // MARK: Sans calage
    {
        const double wish = r.style == Style::soft ? 10 : r.style == Style::energetic ? 6 : 8;
        const bool ga = A.gridUsable(0.6f) && A.downbeatConfidence >= 0.4f; Grid g = ga ? Grid::of(A, 1) : Grid();
        for (double L : {2.0, 3.0, 4.0, 6.0, 8.0, 10.0, 12.0}) {
            if (L > wish + 2) continue;
            for (double t = std::max(from, A.end - 60); t <= A.end - std::min(L, 2.0) + 0.01; t += 0.5) {
                double en = t; if (ga) { double q = 1e9; for (int b = 0; b < g.bars(); b++) { double x = g.time(g.index(b)); if (std::fabs(x - t) < std::fabs(q - t)) q = x; } if (std::fabs(q - t) < 0.26) en = q; }
                const double aEnd = std::min(A.end, en + L), loss = after(lost, aEnd), cut = after(sung, aEnd - 0.4); if (cut > 0.6 || en < from) continue;
                double both = 0, late = 0, trail = 0; for (double q = 0.25; q < L; q += kStep) { double pA = va.at(en + q), pB = vb.at(bStart + q), x = q / L; both += pA * pB * (1 - 0.6 * std::fabs(2 * x - 1)) * kStep; if (en + q < contentEnd && pA >= 0.5) late += x * kStep; if (en + q > contentEnd) trail += clamp((curve(A.loud, en + q) - refA + 26) / 10, 0.0, 1.0) * kStep; }
                const double voice = both > 0.4 * L ? 0 : clamp(1 - 0.14 * both - 0.14 * late, -1.0, 1.0), length = 1 - std::fabs(L - wish) / 14, e = energyScore(contentEnd - 1, B.start, 6);
                // Placement naturel : le fondu enveloppe la fin de la musique, sans trou derrière elle.
                const double gap = std::max(0.0, en + (A.ending == Ending::cut ? 0.95 : 0.4) * L - std::min(meet, contentEnd)), early = std::max(0.0, contentEnd - (en + L)); double place = clamp(1 - gap / 3 - early / 25, 0.0, 1.0);
                double base = 0.17 + 0.10 * e + 0.12 * place + 0.10 * length + 0.16 * voice - loss * perLoss * 0.6;
                Candidate c; c.entry = en; c.length = L; c.swap = L * 0.5; c.s = {0, (float)harm, (float)e, 0, (float)length, (float)voice}; offer(c, Technique::fade, base);
            }
        }
        // Enchaînement direct : quand A finit vraiment, sans rien superposer.
        { Candidate c; c.entry = A.end; double tail = A.ending == Ending::cut ? 1 : A.ending == Ending::tail ? 0.8 : A.ending == Ending::silence ? 0.6 : 0.2; c.s = {0, 0, 0, 0, 0, 1}; offer(c, Technique::none, 0.42 + 0.08 * tail - (r.style == Style::energetic ? 0.08 : 0)); }
        // Écho ou réverbération : A se termine net (souvent chanté jusqu'au bout) et rien ne permet de superposer.
        if (lim.echo && A.ending == Ending::cut && A.end - A.start > 60) {
            double e = energyScore(A.end - 1, B.start, 6), sure = ga && A.tempoConfidence >= 0.7f ? 1 : 0;
            Candidate c; c.length = 4; c.swap = 0; c.s = {0, (float)harm, (float)e, 0, 0.5f, 1};
            double beatA = ga ? g.period((int)g.beats.size() - 8) : 0.5; c.entry = A.end; if (ga) { int q = (int)g.beats.size() - 1; while (q > 0 && g.time(q) > A.end + 0.05) q--; double next = g.time(q + 1); c.entry = next - A.end < 0.6 * beatA ? next : g.time(q); if (c.entry < A.end - 0.6 * beatA) c.entry = A.end; }
            if (c.entry > from + 1) { if (sure > 0) { c.length = clamp(beatA * 6, 2.5, 5.0); offer(c, Technique::echoOut, 0.53 + 0.06 * e); } c.length = 3.5; offer(c, Technique::reverbOut, 0.50 + 0.04 * (1 - e) + (sure > 0 ? 0 : 0.03)); }
        }
    }

    // MARK: Choix
    int top = 0; for (int i = 1; i < 10; i++) if (best[i].score > best[top].score) top = i;
    int pick = top;
    // Variété : si la même technique revient, une autre presque aussi bonne passe devant.
    if (top != 0 && (Technique)top == r.last) { int second = -1; for (int i = 1; i < 10; i++) if (i != top && best[i].score > best[top].score - 0.05 && (second < 0 || best[i].score > best[second].score)) second = i; if (second > 0) pick = second; }
    const Candidate& c = best[pick];
    for (int i = 0; i < 10; i++) if (i != pick && best[i].score > -1) out.others.push_back({kNames[i], best[i].score});
    std::stable_sort(out.others.begin(), out.others.end(), [](auto& x, auto& y) { return x.second > y.second; }); if (out.others.size() > 4) out.others.resize(4);
    out.technique = c.technique; out.score = c.score; out.scores = c.s; out.beatMatched = c.matched; out.bStart = bStart;
    if (pick != top) out.reasons.push_back(std::string("Varié : « ") + kLabels[top] + " » vient déjà de servir.");
    if (!grids) out.reasons.push_back(A.meter != B.meter ? "Mesures différentes : pas de calage." : "Temps pas assez sûrs : pas de calage.");
    else if (tempoGap > lim.tempo) out.reasons.push_back(text("Tempos trop éloignés (%.1f et %.1f) : pas de calage.", A.bpm, B.bpm));
    if (va.certain && voiceEnd > 0) out.reasons.push_back(text("Dernier mot chanté à %.0f s sur %.0f.", voiceEnd, A.duration));
    if (c.technique == Technique::none) { out.aLead = out.aEntry = A.duration; out.bStart = bStart; out.reasons.push_back("Le premier titre se termine tout seul : rien à ajouter."); return out; }

    // MARK: Trajet du premier titre
    out.length = c.length; out.swap = c.swap;
    double beat = 0.5;
    if (c.matched) {
        Grid ga = Grid::of(A, c.factor); beat = gb.period(c.ib); const int first = -(int)std::ceil((gb.time(c.ib) - bStart) / beat) , last = c.out;
        auto tau = [&](int k) { return gb.time(c.ib + k) - bStart; };
        const int L = c.loop;
        for (int k = first; k <= last; k++) {
            if (L && k > 0 && k % L == 0 && k < last) out.map.push_back({tau(k), ga.time(c.ia)});       // fin de boucle…
            int src = L && k > 0 ? c.ia - L + k % L : L && k == 0 ? c.ia : c.ia + k; if (L && k == last) src = c.ia;
            bool jump = L && k >= 0 && k < last && k % L == 0;
            if (jump) { if (k == 0) out.map.push_back({tau(0), ga.time(c.ia)}); out.map.push_back({tau(k), ga.time(c.ia - L), true}); }  // …et reprise
            else if (!(L && k == 0)) out.map.push_back({tau(k), ga.time(src)});
        }
        // Premier point exactement à l'entrée du second titre.
        while (out.map.size() > 1 && out.map[1].t <= 1e-6) out.map.erase(out.map.begin());
        if (out.map[0].t < 0) { double f = (0 - out.map[0].t) / (out.map[1].t - out.map[0].t); out.map[0] = {0, out.map[0].a + f * (out.map[1].a - out.map[0].a)}; }
        const double speed = ga.period(c.ia - c.in / 2) / beat; out.tempo = speed;
        // Glissement progressif, au plus 0,4 % par seconde.
        double d = std::fabs(speed - 1), ramp = d < 0.0005 ? 0.5 : clamp(d / 0.004, 3.0, 16.0); ramp = std::min(ramp, std::max(0.5, out.map[0].a - r.from - 0.5)); out.lead = ramp;
        std::vector<MapPoint> pre; double a = out.map[0].a; const int n = 16; for (int i = n; i-- > 0;) { double x0 = (double)i / n, x1 = (double)(i + 1) / n; a -= ramp / n * (1 + (speed - 1) * 0.5 * (smoothstep(x0) + smoothstep(x1))); pre.push_back({-ramp * (1 - x0), a}); }
        std::reverse(pre.begin(), pre.end()); out.map.insert(out.map.begin(), pre.begin(), pre.end());
        out.aLead = out.map[0].a; out.aEntry = out.map[pre.size()].a; out.length = out.map.back().t; out.bars = out.length / (beat * ga.meter);
        if (out.aLead < r.from) return stop("Pas assez de temps pour préparer le mix.");
    } else {
        out.lead = 0.5; out.aEntry = c.entry; out.aLead = std::max(0.0, c.entry - 0.5); out.map = {{-0.5, c.entry - 0.5}, {out.length, c.entry + out.length}};
        if (A.gridUsable(0.6f)) beat = A.beats.size() > 8 ? (A.beats[A.beats.size() - 1] - A.beats[A.beats.size() - 9]) / 8 : 0.5;
    }

    // MARK: Automations
    auto& L = out.lanes; const double P = out.swap, D = out.length; const bool soft = r.style == Style::soft; const float kill = soft ? -18 : -26;
    switch (c.technique) {
    case Technique::bassSwap: case Technique::eq: case Technique::filter: case Technique::loopOut: case Technique::dropSwap: case Technique::cut: {
        const bool eq = c.technique == Technique::eq || c.technique == Technique::filter, abrupt = c.technique == Technique::cut || c.technique == Technique::dropSwap;
        const double bar = beat * A.meter, half = (soft ? 2 : 1) * beat, s0 = std::max(0.0, P - half), s1 = P;  // tout est en place sur le premier temps
        // Les basses changent de main quand celles du second arrivent, ou dépassent celles du premier : son intro peut ne pas en avoir encore.
        double Q = P; if (!abrupt && c.loop == 0 && D - P > 1.5 * bar) {
            const double full = quantile(B.bass, 0.6) - 9; auto has = [&](double t) { const double b = level(B.bass, bStart + t, bStart + t + bar), a = out.aEntry + t * out.tempo; return b > full || b + r.gainB > level(A.bass, a, a + bar) + r.gainA - 3; };
            if (!has(P)) { Q = P + 0.7 * (D - P); for (int k = A.meter; k <= c.out; k += A.meter) { const double t = gb.time(c.ib + k) - bStart; if (t >= Q) break; if (has(t)) { Q = t; break; } } }
        }
        // Le premier garde sa place jusque-là, sauf si les deux chantent.
        double sung2 = 0; for (double t = P; t < Q; t += kStep) sung2 += va.at(out.aEntry + t * out.tempo) >= 0.5 && vb.at(bStart + t) >= 0.5 ? kStep : 0;
        const bool late = Q > P + 0.5 * bar; const double q0 = Q - half, q1 = Q;
        // Second titre : entre sans basses, prend sa place au relais.
        if (P > 1.5 * bar) { double in = clamp(P * 0.5, bar, 8 * bar); fadeIn(L[bVolume], 0, in, -1.5f); line(L[bVolume], std::max(in, P - bar), -1.5f); line(L[bVolume], std::max(in + 0.1, P - beat), 0); }
        else if (P > 0.3 * bar) fadeIn(L[bVolume], 0, P * 0.8);
        else { line(L[bVolume], 0, 0); }
        if (late) { line(L[bLow], q0, kill); line(L[bLow], q1, 0); }
        else if (P > 0.3 * bar) { const double early = D - P > 0.6 * bar ? 0 : half; line(L[bLow], std::max(0.0, s0 - early), kill); line(L[bLow], s1 - early * 0.5, 0); }
        if (P > 0.3 * bar) { if (eq) { line(L[bMid], 0, -9); line(L[bMid], P * 0.6, -5); line(L[bMid], P, 0); line(L[bHigh], 0, -6); line(L[bHigh], P * 0.5, 0); } else { line(L[bMid], 0, -4); line(L[bMid], P, 0); } }
        // Premier titre : perd ses basses au relais, puis s'efface.
        if (abrupt && D - P < 0.6 * bar) { double q = std::min(0.02, D - P); (void)q; }
        if (D - P > 0.6 * bar) {
            if (late) { line(L[aLow], q0, 0); line(L[aLow], q1, kill); }
            else if (P > 0.3 * bar) { line(L[aLow], s0, 0); line(L[aLow], s1, kill); }
            else { line(L[aLow], -std::min(out.lead, beat), 0); line(L[aLow], 0, kill); }  // B arrive avec ses basses : A les quitte sur le dernier temps
            double hold = P + (D - P) * (abrupt ? 0 : 0.25); if (late && sung2 < 1) hold = std::max(hold, std::min(Q, P + 0.7 * (D - P))); line(L[aVolume], P, 0); L[aVolume].points.back().v = 0; if (hold > P + 0.05) line(L[aVolume], hold, -1.5f); fadeOut(L[aVolume], hold + 0.01, D, hold > P + 0.05 ? -1.5f : 0);
            const double R = late && sung2 < 1 ? Q : P;
            if (eq) { line(L[aMid], R * 0.5, 0); line(L[aMid], R > 0.3 * bar ? R : R + (D - R) * 0.2, -4); line(L[aMid], R + (D - R) * 0.5, -10); line(L[aHigh], R, 0); line(L[aHigh], R + (D - R) * 0.6, -8); }
            else { line(L[aMid], R, 0); line(L[aMid], R + (D - R) * 0.5, -5); }
            if (c.technique == Technique::filter) { line(L[aHighPass], R, 20); line(L[aHighPass], D, 900); }
        } else {
            // Pas de place après le relais : A s'efface en un temps, ou net pour une coupe.
            double f = abrupt ? 0.03 : std::min(beat * 2, std::max(0.05, P)); line(L[aLow], std::max(0.0, P - half * 2), 0); line(L[aLow], P, abrupt ? 0 : kill); fadeOut(L[aVolume], abrupt ? P - f : P - f, std::max(P, D), 0);
        }
        break;
    }
    case Technique::echoOut:
        out.echoTime = beat * 0.75; line(L[aEcho], -beat * 1.0, kMute); line(L[aEcho], -beat * 0.5, -7); line(L[aVolume], 0, 0); line(L[aVolume], 0.02, kMute); line(L[bVolume], 0, 0); break;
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
        auto aAt = [&](double t) { size_t i = 1; while (i + 1 < out.map.size() && out.map[i].t < t) i++; auto& p = out.map[i - 1]; auto& q = out.map[i]; return q.t > p.t ? p.a + (q.a - p.a) * (t - p.t) / (q.t - p.t) : q.a; };
        auto pw = [](double d) { return std::pow(10, d / 10); };
        std::vector<Point> m; const double ra = level(A.loud, out.aEntry - 8, out.aEntry + std::min(8.0, out.swap)) + r.gainA, rb = level(B.loud, bStart + std::min(out.swap, D * 0.7), bStart + out.swap + 12) + r.gainB;
        for (double t = 0; t <= D + 0.01; t += 0.5) {
            auto a = split(A, aAt(t)), b = split(B, bStart + t); double ga = pw(L[aVolume].at(t) + r.gainA), gbv = pw(L[bVolume].at(t) + r.gainB);
            double sum = ga * (a[0] * pw(L[aLow].at(t)) + a[1] * pw(L[aMid].at(t)) + a[2] * pw(L[aHigh].at(t))) + gbv * (b[0] * pw(L[bLow].at(t)) + b[1] * pw(L[bMid].at(t)) + b[2] * pw(L[bHigh].at(t)));
            double x = smoothstep(t / std::max(1.0, D)), target = ra + (rb - ra) * x; m.push_back({t, (float)clamp(0.8 * (target - 10 * std::log10(sum + 1e-9)), -3.0, 2.0)});
        }
        std::vector<Point> s; for (size_t i = 0; i < m.size(); i++) { double v = 0; int n = 0; for (int k = -4; k <= 4; k++) if ((int)i + k >= 0 && i + k < m.size()) { v += m[i + k].v; n++; } s.push_back({m[i].t, (float)(v / n)}); }
        if (s.size() > 8 && !(c.technique == Technique::echoOut || c.technique == Technique::reverbOut || c.technique == Technique::cut)) { for (size_t i = 0; i < s.size(); i++) { double edge = std::min({1.0, s[i].t / 2, (D - s[i].t) / 2}); s[i].v *= (float)std::max(0.0, edge); } for (size_t i = 0; i < s.size(); i += 2) L[makeUp].points.push_back(s[i]); L[makeUp].points.push_back({D, 0}); }
    }

    if (c.matched) {
        out.reasons.push_back(text("Calé : %.1f vers %.1f BPM, le premier titre glisse de %.1f %%.", A.bpm, B.bpm, (out.tempo - 1) * 100));
        out.reasons.push_back(text("%.0f mesures, relais après %.0f.", out.bars, out.swap / (beat * A.meter)));
    } else out.reasons.push_back(text("%.0f s, centré sur la fin de la musique (%.0f s).", out.length, contentEnd));
    if (A.outroKey.number && B.introKey.number) out.reasons.push_back(text(harm >= 0.75 ? "Tonalités compatibles (%.0f et %.0f sur la roue)." : harm >= 0.5 ? "Tonalités neutres (%.0f et %.0f sur la roue)." : "Tonalités éloignées (%.0f et %.0f sur la roue).", A.outroKey.number, B.introKey.number));
    if (!va.certain || !vb.certain) out.reasons.push_back("Sans paroles synchronisées, la voix n'est qu'estimée.");
    (void)voiceIn; return out;
}

std::string Plan::json() const {
    JsonWriter w; w.open(); w.str("technique", name(technique)).str("label", label(technique)).flag("beatMatched", beatMatched).num("score", score);
    w.num("aLead", aLead, 4).num("aEntry", aEntry, 4).num("bStart", bStart, 4).num("lead", lead, 4).num("length", length, 4).num("swap", swap, 4).num("tempo", tempo, 5).num("echoTime", echoTime, 4).num("bars", bars, 1);
    w.open("scores").num("rhythm", scores[0], 2).num("harmony", scores[1], 2).num("energy", scores[2], 2).num("phrase", scores[3], 2).num("length", scores[4], 2).num("voice", scores[5], 2).close();
    w.openArray("map"); for (auto& p : map) { w.open().num("t", p.t, 5).num("a", p.a, 5); if (p.jump) w.flag("jump", true); w.close(); } w.closeArray();
    w.open("lanes"); for (int i = 0; i < kParams; i++) if (!lanes[i].points.empty()) { w.openArray(kParamNames[i]); for (auto& p : lanes[i].points) w.open().num("t", p.t).num("v", p.v, 2).close(); w.closeArray(); } w.close();
    w.openArray("reasons"); for (auto& r : reasons) w.str(nullptr, r); w.closeArray();
    w.openArray("others"); for (auto& o : others) w.open().str("technique", o.first).num("score", o.second).close(); w.closeArray();
    return w.close().out;
}

bool parse(const std::string& t, Request& r) {
    Json j; if (!Json::parse(t, j) || j.type != Json::object) return false;
    auto s = j["style"].str("normal"); r.style = s == "soft" ? Style::soft : s == "energetic" ? Style::energetic : Style::normal;
    r.sameAlbum = j["sameAlbum"].flag(); r.mixAlbums = j["mixAlbums"].flag(); r.from = j["from"].num(); r.gainA = j["gainA"].num(); r.gainB = j["gainB"].num(); r.last = techniqueNamed(j["last"].str());
    auto read = [](const Json& l) { std::vector<Lyric> v; for (auto& x : l.a) v.push_back({x["time"].num(), (int)x["length"].num()}); return v; };
    r.lyricsA = read(j["lyricsA"]); r.lyricsB = read(j["lyricsB"]); r.instrumentalA = j["instrumentalA"].flag(); r.instrumentalB = j["instrumentalB"].flag(); return true;
}

}  // namespace automix
