# Makefile for WDSP 2.20 on Linux/macOS (deskHPSDR).
# Creates libwdsp.a for static linking.
UNAME_S := $(shell uname -s)
UNAME_M := $(shell uname -m)

CC ?= cc
AR ?= ar
RANLIB ?= ranlib

ifeq ($(UNAME_S), Darwin)
    # WDSP NNR debug output into working directory
    # CFLAGS ?= -O2 -flto -DNNET_PROFILE
    ifeq ($(UNAME_M), arm64)
        CFLAGS ?= -O2 -mcpu=native -flto
    else ifeq ($(UNAME_M), x86_64)
        CFLAGS ?= -O2 -march=native -flto
    else
        CFLAGS ?= -O2 -flto
    endif
else
    ifeq ($(UNAME_M), aarch64)
        CFLAGS ?= -O2 -mcpu=native
    else ifeq ($(UNAME_M), x86_64)
        CFLAGS ?= -O2 -march=native
    else
        CFLAGS ?= -O2
    endif
endif
CFLAGS += -std=gnu11 -fno-strict-aliasing -pthread -D_GNU_SOURCE -Wno-parentheses -Wcast-align
CPPFLAGS += -I../wdsp-libs/include

FFTW_LOCAL_PREFIX ?= ../fftw-3.3.11/build

ifneq ($(wildcard $(FFTW_LOCAL_PREFIX)/include/fftw3.h),)
$(info Local FFTW 3.3.11 found, using project header.)
FFTWINCLUDE := -I$(FFTW_LOCAL_PREFIX)/include
else
$(info Local FFTW 3.3.11 not found, using system FFTW via pkg-config.)
FFTWINCLUDE := $(shell pkg-config --cflags fftw3)
endif
COMPILE = $(CC) $(CPPFLAGS) $(CFLAGS) $(FFTWINCLUDE)

SOURCES = \
	RXA.c TXA.c amd.c ammod.c amsq.c analyzer.c anf.c anr.c \
	anull.c apfshadow.c bandpass.c calcc.c calculus.c cblock.c cfcomp.c cfir.c \
	channel.c cmath.c compress.c delay.c dexp.c div.c doublepole.c eer.c \
	emnr.c emph.c eq.c extrapolate.c fcurve.c fir.c firmin.c fmd.c \
	fmmod.c fmsq.c functions.c gain.c gaussian.c gen.c icfir.c iir.c \
	iobuffs.c iqc.c lmath.c main.c matchedCW.c meter.c meterlog10.c nbp.c \
	nnet.c nnio.c nnr.c nnr_model_0.c nnr_model_1.c nnr_model_2.c nnr_model_3.c nnrbypass.c \
	nob.c nobII.c nurbs.c nurbs_fit.c nurbs_spline.c osctrl.c patchpanel.c phrot.c \
	resample.c reshb.c rmatch.c sender.c shift.c siphon.c slew.c snb.c \
	snoop.c ssql.c utilities.c varsamp.c version.c wbfm.c wcpAGC.c wisdom.c \
	zetaHat.c wdsp_platform_posix.c rnnr.c sbnr.c

OBJS = $(SOURCES:.c=.o)
DEPS = $(OBJS:.o=.d)

all: libwdsp.a

libwdsp.a: $(OBJS)
	$(RM) $@
	$(AR) rcs $@ $(OBJS)
	$(RANLIB) $@

%.o: %.c
	$(COMPILE) -MMD -MP -c -o $@ $<

clean:
	$(RM) libwdsp.a $(OBJS) $(DEPS)

-include $(DEPS)

.PHONY: all clean
