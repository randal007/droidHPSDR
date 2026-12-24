/* quiet.h — included before OpenX6100's WeFax files: they report every step, which would fill the server's log; and the cleaning network is
 * built in (wefax_image.c), not read from a file. GPL v3 or later. */
#pragma once
#include <stdio.h>
FILE *wefax_model_open(const char *path, const char *how);
#define fopen wefax_model_open
#ifndef WEFAX_LOUD
#define fprintf(...) ((void)0)
#define printf(...) ((void)0)
#endif
