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
double am_plan_end_position(const am_plan *);    /* dernière position du premier titre utilisée */
double am_plan_b_start(const am_plan *);
double am_plan_lead(const am_plan *);
double am_plan_length(const am_plan *);
double am_plan_swap(const am_plan *);

/* `pcm` : stéréo entrelacée du premier titre, commençant à `origin` secondes. `cancel` : non nul pour abandonner. */
am_stem *am_stem_render(const am_plan *, const float *pcm, long frames, double origin, double rate_in, double rate_out, const int32_t *cancel_or_null);
void am_stem_free(am_stem *);
double am_stem_end(const am_stem *);
/* Fil audio : additionne le premier titre à l'instant `t` du mix. */
void am_stem_add(const am_stem *, double t, float *left, float *right, int stride, int frames, float gain0, float gain1);

am_mixer *am_mixer_new(const am_plan *, const am_stem *, double rate, double gain_a_db, double gain_b_db);
void am_mixer_free(am_mixer *);
double am_mixer_end(const am_mixer *);
/* Fil audio : traite le second titre, dont le premier échantillon est à l'instant `t` du mix. */
void am_mixer_process(am_mixer *, double t, float *left, float *right, int stride, int frames);

#ifdef __cplusplus
}
#endif
#endif
