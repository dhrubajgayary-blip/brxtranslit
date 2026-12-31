/* Bodo typing engine, C interface. All text is UTF-8. */
#ifndef BRXTRANSLIT_H
#define BRXTRANSLIT_H
#ifdef __cplusplus
extern "C" {
#endif

typedef struct BrxEngine BrxEngine;

/* Load the engine from the folder with the data files; NULL if it fails. Make one and keep it. */
BrxEngine *brx_open(const char *folder);

/* The suggestion bar for a typed word, one suggestion per line. prev = the word before it in Devanagari, or NULL.
   english = 0: Bodo mode (best spelling, the word as typed, other spellings);
   english = 1: English mode (the word as typed, then Devanagari spellings).
   Free the result with brx_free_text. */
char *brx_suggest(const BrxEngine *engine, const char *typed, const char *prev, int english);

/* The engine's own answer before the bar is put together, for a keyboard that builds its own bar. One item per line:
   four digits (0 or 1: the first spelling is only a guess, is an exact word of the list, slot 3 is worth keeping, the
   first spelling is a known word), the first spelling with its ending written apart (may be empty), then the
   spellings, with the typed word second. light = 1 for the shorter English mode search. Free it the same way. */
char *brx_slots(const BrxEngine *engine, const char *typed, const char *prev, int light);

void brx_free_text(char *text);
void brx_close(BrxEngine *engine);

#ifdef __cplusplus
}
#endif
#endif
