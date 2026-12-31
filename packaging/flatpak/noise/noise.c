/* Noise cancellation for voices: RNNoise (BSD, xiph.org) as one effect of PipeWire's filter chain, in the LADSPA form it loads.
   One channel, 48 kHz. "Strength" is how much of the noise goes away, 0 to 1: the rest is the untouched sound, delayed to
   match, so nothing echoes. */
#include <stdlib.h>
#include "rnnoise.h"

#define FRAME 480            /* what RNNoise works on: 10 ms */
#define DELAY (2 * FRAME)    /* collecting one frame, and the one RNNoise holds back itself */

/* the parts of the LADSPA 1.1 interface used here */
typedef struct { int hints; float lower, upper; } Range;
typedef struct Descriptor {
  unsigned long id; const char *label; int properties; const char *name, *maker, *copyright;
  unsigned long ports; const int *port_kinds; const char *const *port_names; const Range *ranges; void *data;
  void *(*instantiate)(const struct Descriptor *, unsigned long);
  void (*connect_port)(void *, unsigned long, float *);
  void (*activate)(void *);
  void (*run)(void *, unsigned long);
  void (*run_adding)(void *, unsigned long);
  void (*set_run_adding_gain)(void *, float);
  void (*deactivate)(void *);
  void (*cleanup)(void *);
} Descriptor;
enum { INPUT = 1, OUTPUT = 2, CONTROL = 4, AUDIO = 8 };
enum { P_OUT, P_IN, P_STRENGTH, P_LATENCY, PORTS };

typedef struct {
  DenoiseState *rnn;
  float *port[PORTS];
  float in[FRAME], out[FRAME], before[FRAME];  /* being collected, being played, and the frame before as it came in */
  float mix;                                   /* follows Strength without clicks */
  int at;
} Noise;

static void *instantiate(const Descriptor *d, unsigned long rate) {
  (void)d; (void)rate;
  Noise *n = calloc(1, sizeof *n);
  if (n && !(n->rnn = rnnoise_create(NULL))) { free(n); return NULL; }
  return n;
}
static void latency(Noise *n) { if (n->port[P_LATENCY]) *n->port[P_LATENCY] = DELAY; }
static void connect_port(void *h, unsigned long i, float *p) { Noise *n = h; if (i < PORTS) n->port[i] = p; latency(n); }
static void cleanup(void *h) { Noise *n = h; rnnoise_destroy(n->rnn); free(n); }

static void frame(Noise *n) {
  float want = n->port[P_STRENGTH] ? *n->port[P_STRENGTH] : 0;
  want = want > 0 ? want < 1 ? want : 1 : 0;
  float clean[FRAME], step = (want - n->mix) / FRAME;
  /* at 0 (a subwoofer) only the delay is left, without the work */
  if (want > 0 || n->mix > 0) rnnoise_process_frame(n->rnn, clean, n->in);
  else for (int i = 0; i < FRAME; i++) clean[i] = 0;
  for (int i = 0; i < FRAME; i++) {
    n->mix += step;
    n->out[i] = (n->before[i] + (clean[i] - n->before[i]) * n->mix) / 32768;
    n->before[i] = n->in[i];
  }
  n->mix = want;
}
static void run(void *h, unsigned long count) {
  Noise *n = h;
  const float *in = n->port[P_IN]; float *out = n->port[P_OUT];
  latency(n);
  if (!out) return;
  for (unsigned long i = 0; i < count; i++) {
    float x = in ? in[i] : 0;   /* read first: both may be the same buffer */
    out[i] = n->out[n->at];
    /* RNNoise remembers what it heard, so one broken value would silence it for good */
    n->in[n->at] = x > -8 && x < 8 ? x * 32768 : 0;
    if (++n->at == FRAME) { n->at = 0; frame(n); }
  }
}

static const int kinds[PORTS] = { OUTPUT | AUDIO, INPUT | AUDIO, INPUT | CONTROL, OUTPUT | CONTROL };
static const char *const names[PORTS] = { "Out", "In", "Strength", "latency" };
static const Range ranges[PORTS] = { {0, 0, 0}, {0, 0, 0}, { 1 | 2 | 0x240, 0, 1 }, {0, 0, 0} };  /* bounded, usually 1 */
static const Descriptor noise = { 0, "noise", 0, "Noise cancellation", "AudioDeck, with RNNoise", "GPL-3.0, BSD", PORTS, kinds, names, ranges, NULL,
  instantiate, connect_port, NULL, run, NULL, NULL, NULL, cleanup };

__attribute__((visibility("default"))) const Descriptor *ladspa_descriptor(unsigned long i) { return i ? NULL : &noise; }
