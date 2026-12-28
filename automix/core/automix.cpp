#include "automix.h"
#include "analysis.hpp"
#include "deck.hpp"
#include "planner.hpp"
#include "render.hpp"
#include "voice.hpp"
#include <new>

using namespace automix;
struct am_voice { std::unique_ptr<VoiceNet> net; };
struct am_analyzer { Analyzer a; };
struct am_plan { Plan p; };
struct am_stem { std::shared_ptr<Stem> s; };
struct am_mixer { Mixer m; };
struct am_session { std::shared_ptr<Session> s; };
struct am_deck { Deck d; };

static char* copy(const std::string& s) { char* c = (char*)std::malloc(s.size() + 1); if (c) std::memcpy(c, s.c_str(), s.size() + 1); return c; }
template <class T, class F> static T guard(T fallback, F f) { try { return f(); } catch (...) { return fallback; } }

extern "C" {
int am_analysis_version(void) { return kAnalysisVersion; }
void am_free(char* t) { std::free(t); }
am_voice* am_voice_load(const void* d, size_t n) { return guard<am_voice*>(nullptr, [&]() -> am_voice* { auto v = VoiceNet::load(d, n); return v ? new am_voice{std::move(v)} : nullptr; }); }
void am_voice_free(am_voice* v) { delete v; }
am_analyzer* am_analyzer_new(double r, int c, const am_voice* v) { return r < 8000 || r > 400000 || c < 1 || c > 8 ? nullptr : guard<am_analyzer*>(nullptr, [&] { return new am_analyzer{Analyzer(r, c, v ? v->net.get() : nullptr)}; }); }
void am_analyzer_set_rest(am_analyzer* a, void (*f)(void*), void* c) { if (a) guard(0, [&] { a->a.rest(f ? std::function<void()>([f, c] { f(c); }) : std::function<void()>()); return 0; }); }
void am_analyzer_push(am_analyzer* a, const float* x, int n) { if (a && x && n > 0) guard(0, [&] { a->a.push(x, n); return 0; }); }
char* am_analyzer_finish(am_analyzer* a, bool cancelled) { std::unique_ptr<am_analyzer> own(a); return !a || cancelled ? nullptr : guard<char*>(nullptr, [&] { return copy(a->a.finish().json()); }); }

am_plan* am_plan_new(const char* a, const char* b, const char* r) {
    return guard<am_plan*>(nullptr, [&]() -> am_plan* { Analysis x, y; Request q; if (!a || !b || !Analysis::parse(a, x) || !Analysis::parse(b, y)) return nullptr; if (r && !parse(r, q)) return nullptr; return new am_plan{plan(x, y, q)}; });
}
void am_plan_free(am_plan* p) { delete p; }
char* am_plan_json(const am_plan* p) { return p ? guard<char*>(nullptr, [&] { return copy(p->p.json()); }) : nullptr; }
bool am_plan_mixes(const am_plan* p) { return p && p->p.mixes(); }
double am_plan_lead_position(const am_plan* p) { return p->p.aLead; }
double am_plan_entry_position(const am_plan* p) { return p->p.aEntry; }
double am_plan_start_position(const am_plan* p) { double e = p->p.aLead; for (auto& m : p->p.map) e = std::min(e, m.a); return e; }
double am_plan_end_position(const am_plan* p) { double e = p->p.aEntry; for (auto& m : p->p.map) e = std::max(e, m.a); return e; }
double am_plan_b_start(const am_plan* p) { return p->p.bStart; }
double am_plan_lead(const am_plan* p) { return p->p.lead; }
double am_plan_length(const am_plan* p) { return p->p.length; }
double am_plan_swap(const am_plan* p) { return p->p.swap; }

am_stem* am_stem_render(const am_plan* p, const float* pcm, long n, double origin, double in, double out, const int32_t* cancel) {
    static_assert(sizeof(std::atomic<int32_t>) == sizeof(int32_t), "");
    return guard<am_stem*>(nullptr, [&]() -> am_stem* { if (!p || !pcm) return nullptr; auto s = Stem::render(p->p, pcm, n, origin, in, out, reinterpret_cast<const std::atomic<int32_t>*>(cancel)); return s ? new am_stem{s} : nullptr; });
}
bool am_plan_headed(const am_plan* p) { return p && !p->p.head.empty(); }
double am_plan_hand(const am_plan* p) { return p->p.head.empty() ? 0 : p->p.hand; }
double am_plan_b_hand(const am_plan* p) { return p->p.head.empty() ? p->p.bStart : p->p.bHand; }
double am_plan_b_need_from(const am_plan* p) { return p->p.needed().from; }
double am_plan_b_need_to(const am_plan* p) { return p->p.needed().to; }
double am_plan_b_far_from(const am_plan* p) { return p->p.needed().farFrom; }
double am_plan_b_far_to(const am_plan* p) { return p->p.needed().farTo; }
double am_plan_a_at(const am_plan* p, double t) { return p->p.aAt(t); }
double am_plan_b_at(const am_plan* p, double t) { return p->p.bAt(t); }
bool am_stem_add_head(am_stem* s, const am_plan* p, const float* pcm, long n, double origin, const float* far, long nFar, double farOrigin, double in, double out, const int32_t* cancel) { return s && p && pcm && guard(false, [&] { auto h = Stem::renderHead(p->p, pcm, n, origin, in, out, reinterpret_cast<const std::atomic<int32_t>*>(cancel), {nFar > 0 ? far : nullptr, nFar, farOrigin}); s->s->head = h; return h != nullptr; }); }
void am_stem_free(am_stem* s) { delete s; }
double am_stem_end(const am_stem* s) { return s ? s->s->end() : 0; }
void am_stem_add(const am_stem* s, double t, float* l, float* r, int stride, int n, float g0, float g1) { if (s && n > 0) s->s->add(t, l, r, stride, n, g0, g1); }
am_mixer* am_mixer_new(const am_plan* p, const am_stem* s, double rate, double ga, double gb) { return p && rate >= 8000 ? guard<am_mixer*>(nullptr, [&] { return new am_mixer{Mixer(p->p, s ? s->s : nullptr, rate, ga, gb)}; }) : nullptr; }
void am_mixer_free(am_mixer* m) { delete m; }
double am_mixer_end(const am_mixer* m) { return m ? m->m.end() : 0; }
void am_mixer_process(am_mixer* m, double t, float* l, float* r, int stride, int n) { if (m && n > 0) m->m.process(t, l, r, stride, n); }

am_session* am_session_new(const am_plan* p, const am_stem* a, const am_stem* b, double rate, double ga, double gb) { return p && a && b && rate >= 8000 ? guard<am_session*>(nullptr, [&] { return new am_session{std::make_shared<Session>(p->p, a->s, b->s, rate, ga, gb)}; }) : nullptr; }
bool am_session_protect(am_session* s, const am_plan* p, const float* pcm, long n, double origin, double rate, const int32_t* cancel) { return s && p && pcm && guard(false, [&] { return s->s->protect(p->p, pcm, n, origin, rate, reinterpret_cast<const std::atomic<int32_t>*>(cancel)); }); }
void am_session_free(am_session* s) { delete s; }
void am_session_hand_over(am_session* s, double at, double shift, double rest) { if (s) s->s->handOver(at, shift, rest); }
void am_session_release(am_session* s) { if (s) s->s->release(); }
void am_session_drop(am_session* s) { if (s) s->s->drop(); }
double am_session_end(const am_session* s) { return s ? s->s->end() : 0; }
double am_session_last_out(const am_session* s) { return s ? s->s->lastOut() : -1e9; }
double am_session_last_in(const am_session* s) { return s ? s->s->lastIn() : -1e9; }
void am_session_process_out(am_session* s, double t, float* l, float* r, int stride, int n, double rate, float g) { if (s && n > 0) s->s->processOut(t, l, r, stride, n, rate, g); }
void am_session_process_in(am_session* s, double t, float* l, float* r, int stride, int n) { if (s && n > 0) s->s->processIn(t, l, r, stride, n); }

am_deck* am_deck_new(void) { return guard<am_deck*>(nullptr, [] { return new am_deck; }); }
void am_deck_free(am_deck* d) { delete d; }
void am_deck_set_out(am_deck* d, const am_session* s) { if (d) guard(0, [&] { d->d.setOut(s ? s->s : nullptr); return 0; }); }
void am_deck_set_in(am_deck* d, const am_session* s) { if (d) guard(0, [&] { d->d.setIn(s ? s->s : nullptr); return 0; }); }
void am_deck_set_gain(am_deck* d, double db) { if (d) d->d.setGain(db); }
void am_deck_set_lag(am_deck* d, double s) { if (d) d->d.setLag(s); }
void am_deck_set_scale(am_deck* d, double s) { if (d) d->d.setScale(s); }
double am_deck_lag(const am_deck* d) { return d ? d->d.lag() : 0; }
double am_deck_position(const am_deck* d) { return d ? d->d.position() : std::numeric_limits<double>::quiet_NaN(); }
double am_deck_rate(const am_deck* d) { return d ? d->d.rate() : 0; }
void am_deck_prepare(am_deck* d, double rate) { if (d) d->d.prepare(rate); }
void am_deck_listen(am_deck* d) { if (d) d->d.listen(); }
bool am_deck_heard(const am_deck* d) { return d && d->d.heard(); }
bool am_deck_measure(const am_deck* d, const float* pcm, long n, double origin, double rate, double window, double* lag, double* scale) { return d && pcm && guard(false, [&] { auto m = d->d.measure(pcm, n, origin, rate, window); if (m.ok && lag) *lag = m.lag; if (m.ok && scale) *scale = m.scale; return m.ok; }); }
void am_deck_process(am_deck* d, double at, float* l, float* r, int stride, int n, double rate) { if (d && n > 0 && l && r) d->d.process(at, l, r, stride, n, rate); }
}
