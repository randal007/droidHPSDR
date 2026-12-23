/* quiet.h — included before OpenX6100's SSTV files: they report every step on stderr, which would fill the server's log; and the
 * neural denoiser's file is built in (sstv_work.c). GPL v3 or later. */
#pragma once
#include <stdio.h>
FILE *sstv_model_open(const char *path, const char *how);
#define fopen sstv_model_open
#ifndef SSTV_LOUD
#define fprintf(...) ((void)0)
#endif
