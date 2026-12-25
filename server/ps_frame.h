/* ps_frame.h — AmpView's frame for the phone (ps_frame.c). GPL v3 or later. */
#pragma once
#include <stddef.h>
/* d: droid_ps_disp()'s PSD_COUNT floats. Writes "0" when it doesn't fit (a full frame is about 49 KB). */
void ps_frame_text(const float *d, char *res, size_t rn);
