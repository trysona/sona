// Pont JNI vers le cœur AutoMix (automix/core). Une classe Kotlin : `MixCore`. Aucune exception C++ n'en sort.
#include <jni.h>
#include <memory>
#include <string>
#include "automix.h"
#include "line.hpp"

using namespace automix;
namespace {

/// Lit un titre décodé : retire le remplissage de l'encodeur et le rend à sa cadence, exactement comme la sortie audio le fera.
struct Reader {
    am_analyzer* analyzer = nullptr; bool keep = false; const am_voice* voice = nullptr; bool analyze = false;
    std::unique_ptr<Line> line; double rate = 0, origin = -1; std::vector<float> pcm, block;
    ~Reader() { if (analyzer) am_free(am_analyzer_finish(analyzer, true)); }
    void drain() {
        auto& x = line->out(); if (x.empty()) return;
        if (origin < 0) origin = line->position(line->outTime());
        block.resize(x.size()); for (size_t i = 0; i < x.size(); i++) block[i] = x[i] / 32768.0f;
        if (analyzer) am_analyzer_push(analyzer, block.data(), (int)(block.size() / 2));
        if (keep) pcm.insert(pcm.end(), block.begin(), block.end());
        line->taken();
    }
};
struct PlanBox { am_plan* api; Plan plan; };

std::string text(JNIEnv* env, jbyteArray a) { const jsize n = env->GetArrayLength(a); std::string s((size_t)n, 0); env->GetByteArrayRegion(a, 0, n, (jbyte*)&s[0]); return s; }
/// Le JSON passe en octets : les chaînes JNI ne sont pas de l'UTF-8 ordinaire.
jbyteArray bytes(JNIEnv* env, const char* s) { if (!s) return nullptr; const jsize n = (jsize)std::strlen(s); jbyteArray a = env->NewByteArray(n); if (a) env->SetByteArrayRegion(a, 0, n, (const jbyte*)s); return a; }
template <class T> T* at(jlong p) { return reinterpret_cast<T*>(p); }
template <class F, class R> R guard(R fallback, F&& f) { try { return f(); } catch (...) { return fallback; } }

}  // namespace

#define SONA(type, name) extern "C" JNIEXPORT type JNICALL Java_fr_trysona_sona_player_mix_MixCore_##name

SONA(jint, version)(JNIEnv*, jobject) { return am_analysis_version(); }

SONA(jlong, voiceLoad)(JNIEnv* env, jobject, jbyteArray data) { return guard((jlong)0, [&] { auto s = text(env, data); return (jlong) am_voice_load(s.data(), s.size()); }); }

/// `rate` : cadence voulue, 0 pour celle du fichier.
SONA(jlong, readerNew)(JNIEnv*, jobject, jlong voice, jboolean analyze, jdouble rate) { return guard((jlong)0, [&] { auto r = new Reader; r->rate = rate; r->voice = at<am_voice>(voice); r->analyze = analyze; r->keep = !analyze; return (jlong)r; }); }
SONA(void, readerFree)(JNIEnv*, jobject, jlong p) { delete at<Reader>(p); }
SONA(jboolean, readerFormat)(JNIEnv*, jobject, jlong p, jdouble rate, jint channels, jint encoding, jint trimStart, jint trimEnd) {
    return guard((jboolean)false, [&]() -> jboolean {
        auto r = at<Reader>(p);
        if (!r->line) { if (rate < 8000 || rate > 400000) return false; if (r->rate <= 0) r->rate = rate; r->line = std::make_unique<Line>(r->rate); r->line->stream(1, 0); if (r->analyze) r->analyzer = am_analyzer_new(r->rate, 2, r->voice); }
        return r->line->format(rate, channels, encoding, trimStart, trimEnd);
    });
}
SONA(jboolean, readerPush)(JNIEnv* env, jobject, jlong p, jobject buffer, jint offset, jint frames, jdouble time) {
    return guard((jboolean)false, [&]() -> jboolean { auto r = at<Reader>(p); auto data = (const uint8_t*)env->GetDirectBufferAddress(buffer); if (!data || !r->line) return false; r->line->push(data + offset, frames, time); r->drain(); return true; });
}
/// Termine la lecture. Analyse : son JSON ; sinon rien, le son reste dans le lecteur de fichier.
SONA(jbyteArray, readerFinish)(JNIEnv* env, jobject, jlong p, jboolean cancelled) {
    return guard((jbyteArray) nullptr, [&]() -> jbyteArray {
        auto r = at<Reader>(p); if (!r->line) return nullptr;
        if (!cancelled) { r->line->finish(); r->drain(); }
        if (!r->analyzer) return nullptr;
        auto a = r->analyzer; r->analyzer = nullptr; char* json = am_analyzer_finish(a, cancelled); auto out = bytes(env, json); am_free(json); return out;
    });
}
SONA(jdouble, readerEnd)(JNIEnv*, jobject, jlong p) { auto r = at<Reader>(p); return r->origin < 0 || r->rate <= 0 ? 0 : r->origin + r->pcm.size() / 2 / r->rate; }

SONA(jlong, plan)(JNIEnv* env, jobject, jbyteArray a, jbyteArray b, jbyteArray request) {
    return guard((jlong)0, [&]() -> jlong {
        const std::string ta = text(env, a), tb = text(env, b), tr = text(env, request); Analysis x, y; Request q;
        if (!Analysis::parse(ta, x) || !Analysis::parse(tb, y) || !parse(tr, q)) return 0;
        auto api = am_plan_new(ta.c_str(), tb.c_str(), tr.c_str()); if (!api) return 0;
        return (jlong) new PlanBox{api, plan(x, y, q)};
    });
}
SONA(void, planFree)(JNIEnv*, jobject, jlong p) { auto b = at<PlanBox>(p); if (b) { am_plan_free(b->api); delete b; } }
SONA(jbyteArray, planJson)(JNIEnv* env, jobject, jlong p) { return guard((jbyteArray) nullptr, [&] { return bytes(env, at<PlanBox>(p)->plan.json().c_str()); }); }
/// Dernière seconde du premier titre dont le mix a besoin.
SONA(jdouble, planStart)(JNIEnv*, jobject, jlong p) { return am_plan_start_position(at<PlanBox>(p)->api); }
SONA(jdouble, planEnd)(JNIEnv*, jobject, jlong p) { return am_plan_end_position(at<PlanBox>(p)->api); }

/// Passage du second titre à décoder pour préparer le mix.
SONA(jdouble, planFromB)(JNIEnv*, jobject, jlong p) { return am_plan_b_need_from(at<PlanBox>(p)->api); }
SONA(jdouble, planToB)(JNIEnv*, jobject, jlong p) { return am_plan_b_need_to(at<PlanBox>(p)->api); }
/// Passage emprunté plus loin dans le second titre, à décoder à part ; 0 et 0 sans lui.
SONA(jdouble, planFarFromB)(JNIEnv*, jobject, jlong p) { return am_plan_b_far_from(at<PlanBox>(p)->api); }
SONA(jdouble, planFarToB)(JNIEnv*, jobject, jlong p) { return am_plan_b_far_to(at<PlanBox>(p)->api); }

/// Rend la fin du premier titre (`tail`) et le début du second (`head`), lus par des Reader, à la cadence de la sortie, et prépare
/// le mix : volume prévu d'avance, rien ne sature.
SONA(jlong, session)(JNIEnv*, jobject, jlong plan, jlong tail, jlong head, jlong far, jdouble rate, jdouble gainA, jdouble gainB) {
    return guard((jlong)0, [&]() -> jlong {
        auto b = at<PlanBox>(plan); auto r = at<Reader>(tail); auto h = at<Reader>(head); if (r->pcm.empty() || r->origin < 0 || h->pcm.empty() || h->origin < 0) return 0;
        auto stem = Stem::render(b->plan, r->pcm.data(), (long)r->pcm.size() / 2, r->origin, r->rate, rate); if (!stem) return 0;
        Stem::Far other{nullptr, 0, 0}; if (far) { auto f = at<Reader>(far); if (f->pcm.empty() || f->origin < 0 || std::fabs(f->rate - h->rate) > 0.5) return 0; other = {f->pcm.data(), (long)f->pcm.size() / 2, f->origin}; }
        const long n = (long)h->pcm.size() / 2; if (!b->plan.head.empty() && !(stem->head = Stem::renderHead(b->plan, h->pcm.data(), n, h->origin, h->rate, rate, nullptr, other))) return 0;
        auto s = std::make_shared<Session>(b->plan, stem, stem, rate, gainA, gainB); if (!s->protect(b->plan, h->pcm.data(), n, h->origin, h->rate)) return 0;
        return (jlong) new std::shared_ptr<Session>(std::move(s));
    });
}
SONA(void, sessionFree)(JNIEnv*, jobject, jlong p) { delete at<std::shared_ptr<Session>>(p); }

// Sortie : tout ce qui suit s'appelle depuis le seul fil de lecture.
SONA(jlong, lineNew)(JNIEnv*, jobject, jdouble rate) { return guard((jlong)0, [&] { return (jlong) new Line(rate); }); }
SONA(void, lineFree)(JNIEnv*, jobject, jlong p) { delete at<Line>(p); }
SONA(void, lineFlush)(JNIEnv*, jobject, jlong p) { at<Line>(p)->flush(); }
SONA(void, lineStream)(JNIEnv*, jobject, jlong p, jlong id, jdouble offset) { guard(0, [&] { at<Line>(p)->stream(id, offset); return 0; }); }
SONA(jboolean, lineFormat)(JNIEnv*, jobject, jlong p, jdouble rate, jint channels, jint encoding, jint trimStart, jint trimEnd) { return guard((jboolean)false, [&]() -> jboolean { return at<Line>(p)->format(rate, channels, encoding, trimStart, trimEnd); }); }
SONA(void, linePush)(JNIEnv* env, jobject, jlong p, jobject buffer, jint offset, jint frames, jdouble time) {
    guard(0, [&] { if (auto data = (const uint8_t*)env->GetDirectBufferAddress(buffer)) at<Line>(p)->push(data + offset, frames, time); return 0; });
}
SONA(void, lineFinish)(JNIEnv*, jobject, jlong p) { guard(0, [&] { at<Line>(p)->finish(); return 0; }); }
SONA(jint, lineReady)(JNIEnv*, jobject, jlong p) { return (jint)(at<Line>(p)->out().size() * 2); }
SONA(jdouble, lineOutTime)(JNIEnv*, jobject, jlong p) { return at<Line>(p)->outTime(); }
/// Copie le son prêt dans `out` (tampon direct, au moins `lineReady` octets) et l'oublie.
SONA(void, lineTake)(JNIEnv* env, jobject, jlong p, jobject out) { auto l = at<Line>(p); auto to = env->GetDirectBufferAddress(out); const size_t n = l->out().size() * 2; if (to && (size_t)env->GetDirectBufferCapacity(out) >= n) std::memcpy(to, l->out().data(), n); l->taken(); }
SONA(jdouble, linePosition)(JNIEnv*, jobject, jlong p, jdouble t) { return at<Line>(p)->position(t); }
SONA(void, lineArm)(JNIEnv*, jobject, jlong p, jlong session, jlong plan, jlong a, jlong b, jdouble lag) { guard(0, [&] { at<Line>(p)->arm(*at<std::shared_ptr<Session>>(session), at<PlanBox>(plan)->plan, a, b, lag); return 0; }); }
SONA(void, lineDisarm)(JNIEnv*, jobject, jlong p) { at<Line>(p)->disarm(); }
SONA(void, lineGain)(JNIEnv*, jobject, jlong p, jlong id, jdouble db) { guard(0, [&] { at<Line>(p)->setGain(id, db); return 0; }); }
SONA(jint, lineState)(JNIEnv*, jobject, jlong p) { return at<Line>(p)->state(); }
SONA(jdouble, lineCut)(JNIEnv*, jobject, jlong p) { return at<Line>(p)->cut(); }
SONA(jdouble, lineInto)(JNIEnv*, jobject, jlong p) { return at<Line>(p)->into(); }
SONA(void, lineListen)(JNIEnv*, jobject, jlong p) { auto& e = at<Line>(p)->ear(); e.prepare(at<Line>(p)->rate()); e.listen(); }
SONA(jdouble, lineHeard)(JNIEnv*, jobject, jlong p) { auto& e = at<Line>(p)->ear(); return e.heard() ? e.heardAt() : -1; }
/// Décalage entre ce qui sort et le fichier (secondes), ou NaN s'ils ne se ressemblent pas.
SONA(jdouble, lineMeasure)(JNIEnv*, jobject, jlong p, jlong reader, jdouble window) {
    return guard(std::numeric_limits<double>::quiet_NaN(), [&] { auto r = at<Reader>(reader); if (r->pcm.empty()) return std::numeric_limits<double>::quiet_NaN(); auto m = at<Line>(p)->ear().measure(r->pcm.data(), (long)r->pcm.size() / 2, r->origin, r->rate, window); return m.ok ? m.lag : std::numeric_limits<double>::quiet_NaN(); });
}
