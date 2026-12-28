/* API C du cœur AutoMix : c'est elle qu'appellent Swift et le pont JNI. Rien ici ne lève d'exception. */
#ifndef SONA_AUTOMIX_H
#define SONA_AUTOMIX_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

typedef struct am_voice am_voice;       /* modèle de voix, partageable entre fils */
typedef struct am_analyzer am_analyzer;
typedef struct am_plan am_plan;
typedef struct am_stem am_stem;         /* fin du premier titre, rendue à l'avance (compteur de références interne) */
typedef struct am_mixer am_mixer;

int am_analysis_version(void);
/* Les textes rendus se libèrent avec am_free. */
void am_free(char *text);

am_voice *am_voice_load(const void *data, size_t size);
void am_voice_free(am_voice *);

am_analyzer *am_analyzer_new(double rate, int channels, const am_voice *voice_or_null);
/* `rest(context)` est appelé régulièrement pendant `am_analyzer_finish` (plusieurs secondes de calcul), sur le même fil : il peut dormir. */
void am_analyzer_set_rest(am_analyzer *, void (*rest)(void *), void *context);
void am_analyzer_push(am_analyzer *, const float *interleaved, int frames);
/* Termine et libère. NULL si `cancelled` ou en cas d'erreur. */
char *am_analyzer_finish(am_analyzer *, bool cancelled);

/* Analyses et demande en JSON (voir docs/AUTOMIX_SPEC.md). NULL si une analyse est illisible. */
am_plan *am_plan_new(const char *analysis_a, const char *analysis_b, const char *request);
void am_plan_free(am_plan *);
char *am_plan_json(const am_plan *);
bool am_plan_mixes(const am_plan *);
double am_plan_lead_position(const am_plan *);   /* position du premier titre où commence notre rendu */
double am_plan_entry_position(const am_plan *);  /* position du premier titre quand le second entre */
double am_plan_start_position(const am_plan *);  /* première position du premier titre utilisée : une boucle peut reprendre avant `aLead` */
double am_plan_end_position(const am_plan *);    /* dernière position du premier titre utilisée */
double am_plan_b_start(const am_plan *);
double am_plan_lead(const am_plan *);
double am_plan_length(const am_plan *);
double am_plan_swap(const am_plan *);

/* `pcm` : stéréo entrelacée du premier titre, commençant à `origin` secondes. `cancel` : non nul pour abandonner. */
am_stem *am_stem_render(const am_plan *, const float *pcm, long frames, double origin, double rate_in, double rate_out, const int32_t *cancel_or_null);
/* Le second titre entre par une tête rendue d'avance (changement de vitesse, intro répétée) : `pcm_b` est alors nécessaire. */
bool am_plan_headed(const am_plan *);
double am_plan_hand(const am_plan *);            /* instant du mix où le lecteur du second titre prend le relais ; 0 sans tête */
double am_plan_b_hand(const am_plan *);          /* sa position à cet instant ; `b_start` sans tête */
double am_plan_b_need_from(const am_plan *);     /* passage du second titre à décoder pour la tête et la protection */
double am_plan_b_need_to(const am_plan *);
double am_plan_b_far_from(const am_plan *);      /* passage emprunté plus loin dans le titre, à décoder à part ; 0 et 0 sans lui */
double am_plan_b_far_to(const am_plan *);
double am_plan_a_at(const am_plan *, double t);  /* positions entendues des deux titres à l'instant `t` */
double am_plan_b_at(const am_plan *, double t);
/* Ajoute la tête au rendu du premier titre, à la même cadence `rate_out`. `far_pcm` : le passage emprunté, s'il y en a un, à la cadence
   `rate_in` lui aussi (NULL et 0 sinon). Faux si abandonné ou impossible. */
bool am_stem_add_head(am_stem *, const am_plan *, const float *pcm_b, long frames, double origin, const float *far_pcm, long far_frames, double far_origin, double rate_in, double rate_out, const int32_t *cancel_or_null);
void am_stem_free(am_stem *);
double am_stem_end(const am_stem *);
/* Fil audio : additionne le premier titre à l'instant `t` du mix. */
void am_stem_add(const am_stem *, double t, float *left, float *right, int stride, int frames, float gain0, float gain1);

am_mixer *am_mixer_new(const am_plan *, const am_stem *, double rate, double gain_a_db, double gain_b_db);
void am_mixer_free(am_mixer *);
double am_mixer_end(const am_mixer *);
/* Fil audio : traite le second titre, dont le premier échantillon est à l'instant `t` du mix. */
void am_mixer_process(am_mixer *, double t, float *left, float *right, int stride, int frames);

/* Un mix prêt à jouer, et les branchements des lecteurs (voir core/deck.hpp). Une session et un branchement se libèrent
   dans n'importe quel ordre : le branchement garde ce dont le fil audio a besoin. */
typedef struct am_session am_session;
typedef struct am_deck am_deck;
/* `stem_a` rendu à la cadence du premier lecteur, `stem_b` à `rate_b`, celle du second. Les rendus peuvent être libérés ensuite. */
am_session *am_session_new(const am_plan *, const am_stem *stem_a, const am_stem *stem_b, double rate_b, double gain_a_db, double gain_b_db);
/* À appeler avant de brancher la session : calcule d'avance la baisse de volume qui évite toute saturation. `pcm_b` : le second titre
   de `am_plan_b_need_from` à `am_plan_b_need_to`. Faux si abandonné ou impossible. */
bool am_session_protect(am_session *, const am_plan *, const float *pcm_b, long frames, double origin, double rate, const int32_t *cancel_or_null);
void am_session_free(am_session *);
void am_session_hand_over(am_session *, double at, double shift, double rest);
void am_session_drop(am_session *);
void am_session_release(am_session *);
double am_session_end(const am_session *);
double am_session_last_out(const am_session *);
double am_session_last_in(const am_session *);
/* Android : un seul flux, les deux titres passent l'un après l'autre. `t` : instant du mix. */
void am_session_process_out(am_session *, double t, float *left, float *right, int stride, int frames, double rate, float gain);
void am_session_process_in(am_session *, double t, float *left, float *right, int stride, int frames);

am_deck *am_deck_new(void);
void am_deck_free(am_deck *);
void am_deck_set_out(am_deck *, const am_session *or_null);
void am_deck_set_in(am_deck *, const am_session *or_null);
void am_deck_set_gain(am_deck *, double db);
void am_deck_set_lag(am_deck *, double seconds);
void am_deck_set_scale(am_deck *, double scale);
double am_deck_lag(const am_deck *);
double am_deck_position(const am_deck *);
double am_deck_rate(const am_deck *);
void am_deck_prepare(am_deck *, double rate);
void am_deck_listen(am_deck *);
bool am_deck_heard(const am_deck *);
/* Faux si l'extrait ne ressemble pas au fichier. */
bool am_deck_measure(const am_deck *, const float *pcm, long frames, double origin, double rate, double window, double *lag, double *scale);
/* Fil audio. */
void am_deck_process(am_deck *, double position, float *left, float *right, int stride, int frames, double rate);

#ifdef __cplusplus
}
#endif
#endif
