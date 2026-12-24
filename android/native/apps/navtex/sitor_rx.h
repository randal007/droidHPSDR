/*
 * sitor_rx.h — a receiver for SITOR-B (ITU-R M.625, FEC mode B), NAVTEX's transmission: 100 baud, 170 Hz shift, a 7-bit code of
 * four high and three low, each character sent twice, 350 ms apart. Our own; tools/navtex/build.sh measures it.
 *
 * It listens at 13 frequencies (-60 to +60 Hz) and at every millisecond of the 140 ms in which a character and a repetition go by,
 * and adds up for each of those 1820 how much likelier what came in is as SITOR-B than as noise. The one that stands out is the
 * station. Each character is then the likeliest of the 35, from both copies, with the noise of that very moment taken into
 * account (static), and each tone's own strength (fading). GPL v3 or later.
 */
#ifndef SITOR_RX_H
#define SITOR_RX_H

typedef struct sitor_rx sitor_rx;

enum { SITOR_ON = -1, SITOR_OFF = -2 };         /* instead of a character: a station's rhythm found, gone again */

/* c: 'A'..'Z', figures, ' ', '\n' ('\r' and what prints nothing are left out), or SITOR_ON / SITOR_OFF.
 * sure: how sure, 0 to 9 = -3 log10(chance it's wrong); 0: worse than even, c is only the best guess ('*': not even that).
 * age: how long ago it was sent, ms */
typedef void (*sitor_cb)(void *u, int c, int sure, int age);

sitor_rx *sitor_new(float centre, sitor_cb cb, void *u);   /* 12 kHz audio; centre: halfway between the two tones, Hz */
void sitor_free(sitor_rx *);
void sitor_reset(sitor_rx *);                              /* another frequency: forget what's been heard, say nothing */
void sitor_hear(sitor_rx *, const float *x, int n);
void sitor_flush(sitor_rx *);                              /* what's still held back comes out now */

typedef struct { int locked; float off, db; float lead; } sitor_state; /* off: Hz from the centre; db: in 2.5 kHz; lead: 0..1, how near to finding one */
sitor_state sitor_now(const sitor_rx *);
#endif
