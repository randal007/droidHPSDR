/* hell_kinds.c — see hell.h. GPL v3 or later. */
#include "hell.h"

#include <stddef.h>
#include <string.h>

#define W (28 / 7 / 1.5)
const hell_kind hell_kinds[] = {
  /* id       how         cols    dots shift   bw    width rsid wide */
  { "feld",   HELL_AM,    17.5,   14,  0,      190,  250,  104, W },          /* 122.5 baud: a dot is never one of the 14 alone */
  { "fm105",  HELL_FM,    17.5,   14,  55,     170,  170,  107, W },
  { "fm245",  HELL_FM,    17.5,   14,  122.5,  300,  300,  108, W },
  { "psk105", HELL_PSK,   17.5,   6,   0,      170,  210,  105, W },
  { "psk245", HELL_PSK,   17.5,   14,  0,      380,  490,  105, W },
  { "duplo",  HELL_DUPLO, 17.5,   14,  245,    95,   370,  0,   W },
  { "duplo490", HELL_DUPLO, 17.5, 14,  490,    95,   615,  0,   W },
  { "slow",   HELL_AM,    2.1875, 14,  0,      24,   32,   0,   W },
  { "msk31",  HELL_FM,    31.25 / 6, 14, 15.625, 51, 52,   0,   W },
  { "msk63",  HELL_FM,    62.5 / 6,  14, 31.25, 101, 100,  0,   W },
  { "press",  HELL_AM,    35,     14,  0,      380,  500,  0,   W },          /* F-Hell, the newspapers' */
  { "hell80", HELL_FM,    35,     14,  300,    800,  800,  106, W },
  { "x5",     HELL_AM,    87.5,   14,  0,      950,  1250, 0,   W },
  { "x9",     HELL_AM,    157.5,  14,  0,      1710, 2250, 0,   W },
  { "smt",    HELL_SEQ,   30,     7,   30,     0,    240,  0,   1.25 },
  { "cmt",    HELL_CHORD, 31.25,  14,  15.625, 0,    240,  0,   W / 2 },
  { NULL, 0, 0, 0, 0, 0, 0, 0, 0 },
};

const hell_kind *hell_find(const char *id) {
  for (const hell_kind *k = hell_kinds; k->id; k++) if (!strcmp(k->id, id)) return k;
  return NULL;
}
