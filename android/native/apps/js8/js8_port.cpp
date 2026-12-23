/*
 * js8_port.cpp — what OpenX6100's JS8 needs that's different here.
 *  - fence_decoder_thread(): on the X6100 it keeps the decoder off one core, for the screen; Android's scheduler does that
 *    by itself (and has no pthread_setaffinity_np before API 36), so only the priority is lowered. cpu_fence.cpp isn't
 *    compiled.
 *  - FFTW's planner isn't thread safe, and there are two users of the float one now: js8core (its own mutex) and
 *    NR4 (libspecbleach, on WDSP's threads). Both go through one lock here (-Wl,--wrap in CMakeLists.txt).
 * GPL v3 or later.
 */
#include "cpu_fence.hpp"

#include <fftw3.h>
#include <mutex>
#include <sys/resource.h>
#include <sys/syscall.h>
#include <unistd.h>

int x6100::js8::fence_decoder_thread(int nice) {
  if (nice > 0) setpriority(PRIO_PROCESS, (id_t)syscall(SYS_gettid), nice);
  return -1;
}

static std::recursive_mutex planner;
#define PLANNER std::lock_guard<std::recursive_mutex> l(planner)

extern "C" {
fftwf_plan __real_fftwf_plan_dft_1d(int n, fftwf_complex *in, fftwf_complex *out, int sign, unsigned flags);
fftwf_plan __real_fftwf_plan_dft_r2c_1d(int n, float *in, fftwf_complex *out, unsigned flags);
fftwf_plan __real_fftwf_plan_r2r_1d(int n, float *in, float *out, fftwf_r2r_kind kind, unsigned flags);
void __real_fftwf_destroy_plan(fftwf_plan p);
char *__real_fftwf_export_wisdom_to_string(void);
int __real_fftwf_import_wisdom_from_string(const char *s);
void __real_fftwf_forget_wisdom(void);

fftwf_plan __wrap_fftwf_plan_dft_1d(int n, fftwf_complex *in, fftwf_complex *out, int sign, unsigned flags) { PLANNER; return __real_fftwf_plan_dft_1d(n, in, out, sign, flags); }
fftwf_plan __wrap_fftwf_plan_dft_r2c_1d(int n, float *in, fftwf_complex *out, unsigned flags) { PLANNER; return __real_fftwf_plan_dft_r2c_1d(n, in, out, flags); }
fftwf_plan __wrap_fftwf_plan_r2r_1d(int n, float *in, float *out, fftwf_r2r_kind kind, unsigned flags) { PLANNER; return __real_fftwf_plan_r2r_1d(n, in, out, kind, flags); }
void __wrap_fftwf_destroy_plan(fftwf_plan p) { PLANNER; __real_fftwf_destroy_plan(p); }
char *__wrap_fftwf_export_wisdom_to_string(void) { PLANNER; return __real_fftwf_export_wisdom_to_string(); }
int __wrap_fftwf_import_wisdom_from_string(const char *s) { PLANNER; return __real_fftwf_import_wisdom_from_string(s); }
void __wrap_fftwf_forget_wisdom(void) { PLANNER; __real_fftwf_forget_wisdom(); }
}
