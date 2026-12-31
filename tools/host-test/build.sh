#!/bin/bash
# The app's native side compiled for this PC (no phone, no screen): every object file the host tests and the
# server (server/) link, in $OUT/o, plus WDSP ($OUT/libwdsp.a) and deskHPSDR's radio simulator ($OUT/hpsdrsim).
# Needs gcc, fftw, and rnnoise + libspecbleach built for this PC
# (WLIBS, default: the desktop deskHPSDR's wdsp-libs folder) and libwebsockets (LWS, the same deskHPSDR's; LWS_NEEDS:
# the libraries that one was built to use, empty for one without TLS as in server/package.sh).
# The renames for rigctl.c / cw_engine.c are read from android/native/CMakeLists.txt.
# Writes $OUT/flags.sh: the compile flags (CF) and the libraries to link (LIBS), for the caller to source.
set -e -o pipefail
cd "$(dirname "$0")/../.."
LWS=${LWS:-$HOME/Work/deskhpsdr/libwebsockets-5/build}
export WLIBS=${WLIBS:-$HOME/Work/deskhpsdr/wdsp-libs} OUT=${OUT:-$PWD/build-android/host-test}
mkdir -p "$OUT/o" "$OUT/w"
android/deps/build-rade.sh pc   # RADE, FreeDV's digital voice (once: 20 s, and a download the first time)
tools/winlink/build.sh pc       # Winlink's modem (Rust: once a minute, and a download the first time)
rm -f "$OUT/o/main.o" "$OUT/o/q_ft8_wsjtx.o"   # each program brings its own main (it was here before)
export W=wdsp-2.20   # the WDSP deskHPSDR builds; also rebuilt when the library came from another one (review 2026-12-19)
if [ ! -f "$OUT/libwdsp.a" ] || [ "$(cat "$OUT/libwdsp.dir" 2>/dev/null)" != "$W" ] ||
   [ -n "$(find $W -name '*.[ch]' -newer "$OUT/libwdsp.a" -print -quit)" ]; then
  rm -f "$OUT"/w/*.o   # only this WDSP's files (2.11 had some 2.20 dropped)
  srcs=$(printf 'print-sources:\n\t@echo $(SOURCES)\n' | make -s --no-print-directory -C $W -f Makefile -f - print-sources 2>/dev/null | tail -1)
  printf '%s\n' $srcs | xargs -P"$(nproc)" -I{} sh -c 'gcc -O2 -std=gnu11 -w -fno-strict-aliasing -pthread -D_GNU_SOURCE -I$W -I"$WLIBS/include" -c $W/{} -o "$OUT/w/$(basename {} .c).o"'
  rm -f "$OUT/libwdsp.a"; ar rcs "$OUT/libwdsp.a" "$OUT"/w/*.o
  echo "$W" > "$OUT/libwdsp.dir"
fi
CF="-std=gnu17 -O1 -g -w -D_GNU_SOURCE -DAUDIO_RINGBUFFER -DMINIAUDIO -Itools/host-test/inc -Iandroid/native/compat -Iandroid/native/headless -Iandroid/native/app -Iandroid/native/apps/ft8 -Iandroid/native/apps/common -Iandroid/native/apps/js8 -Iandroid/native/apps/wspr -Ithird_party/openx6100-wspr -Iandroid/native/apps/text -Ithird_party/openx6100-text -Iandroid/native/apps/jtty -Iandroid/native/apps/dsc -Iandroid/native/apps/cwread -Iandroid/native/apps/finder -Iandroid/native/apps/rade -Ithird_party/freedv-text/pipeline -Ibuild-android/pc-rade/include -DCW_NARROW=$PWD/third_party/deepcw-engine/model_narrow.onnx -DCW_MODERN=$PWD/third_party/modern-cw-decoder/model.onnx -Ithird_party/openx6100-jtty -Iandroid/native/apps/wefax -Iandroid/native/apps/navtex -Ithird_party/openx6100-wefax -DWEFAX_MODEL=$PWD/third_party/openx6100-wefax/wefax_pp.bin -Iandroid/native/apps/sstv -Ithird_party/openx6100-sstv -DSSTV_MODEL=$PWD/third_party/openx6100-sstv/sstv_dnn.bin -Ithird_party/ft8-qmx/main -Ithird_party/ft8-qmx/components/ft8_lib -Isrc -I$W -I$LWS/include -pthread"
renames() { grep -A2 "set_source_files_properties(\${UPSTREAM}/$1 PROPERTIES COMPILE_DEFINITIONS" android/native/CMakeLists.txt | grep -oE '[a-z_0-9]+=droid_[a-z_]+' | sort -u | sed 's/^/-D/'; }
# all files at once, on every core
one() {
  case $1 in
    u:*) f=${1#u:}; x=; [ "$f" = rigctl ] && x="-include android/native/app/cat_recv.h"; [ "$f" = vfo ] && x="-include android/native/headless/xvtr_band.h"; [ "$f" = old_protocol ] && x="-include android/native/headless/xvtr_view.h"
         gcc $CF $(renames "$f.c") $x -c "src/$f.c" -o "$OUT/o/u_$f.o" ;;
    third_party/openx6100-text/*) gcc -iquote android/native/apps/text/standin -Iandroid/native/apps/text/standin $CF -O2 -c "$1" -o "$OUT/o/q_$(basename "$1" .c).o" ;;
    third_party/openx6100-jtty/jtty_rx.c) gcc $CF -O2 -Djtty_demod_search=jtty_hear_search -Djtty_demod_try=jtty_hear_try -Djtty_demod_ghost=jtty_hear_ghost -c "$1" -o "$OUT/o/q_jtty_rx.o" ;;
    third_party/openx6100-wefax/*) gcc -include android/native/apps/wefax/standin/quiet.h $CF -O2 -c "$1" -o "$OUT/o/q_$(basename "$1" .c).o" ;;
    third_party/openx6100-sstv/*) gcc -include android/native/apps/sstv/standin/quiet.h -Iandroid/native/apps/sstv/standin $CF -O2 -c "$1" -o "$OUT/o/q_$(basename "$1" .c).o" ;;
    */finder/finder.c|*/finder/finder_wide.c) gcc $CF -O3 -fopenmp-simd -c "$1" -o "$OUT/o/$(basename "$1" .c).o" ;;
    */apps/cwread/*) gcc $CF -O3 -c "$1" -o "$OUT/o/$(basename "$1" .c).o" ;;
    third_party/*|*/ft4_wsjtx.c) gcc $CF -O2 -DFT8_DECODER_WSJTX -c "$1" -o "$OUT/o/q_$(basename "$1" .c).o" ;;   # the FT8 and WSPR decoders, kept as they came
    *) gcc $CF -c "$1" -o "$OUT/o/$(basename "$1" .c).o" ;;
  esac
}
export CF; export -f one renames
UP="old_protocol old_discovery discovered message nw_toolset band mode filter receiver vfo store property \
    appearance buffered_audio transmitter tx_off vox sintab rigctl cw_engine tci tci_audio rtty_engine midi2 \
    midi3 actions"
APP="compat/glib_compat headless/radio_state headless/stubs headless/net_target headless/n2adr headless/xvtr_band app/transmit \
     app/puresignal app/ps_voice_att app/cw app/cat app/tci_app app/midi_app app/oc app/xvtr app/autogain app/demo app/dsp \
     app/radio_core app/display_bridge app/hl2 app/playback app/engine_text app/netcheck app/cw_play app/tx_buffer apps/ft8/ft8_app apps/ft8/ft8_decode apps/ft8/ft8_qso apps/ft8/ft8_tx apps/common/audio_wf app/recorder apps/common/app_tap apps/common/app_tx apps/js8/js8_radio apps/wspr/wspr_app apps/wspr/wspr_tx apps/common/apps apps/common/apps_list apps/rade/rade_mode apps/rade/rade_voice apps/finder/finder_app apps/finder/finder apps/finder/finder_wide $(cd android/native; ls apps/winlink/*.c apps/aprs/*.c apps/text/*.c apps/jtty/*.c apps/wefax/wefax_{app,rx,image}.c apps/navtex/*.c apps/dsc/*.c apps/cwread/*.c apps/sstv/*.c | sed s/.c$//)"
FT8Q="android/native/apps/ft8/ft4_wsjtx.c $(printf 'third_party/ft8-qmx/components/ft8_lib/ft8/%s.c ' message text constants crc encode ldpc osd js8_tables) third_party/ft8-qmx/components/ft8_lib/fft/kiss_fft.c third_party/ft8-qmx/components/ft8_lib/fft/kiss_fftr.c"
WSPR=$(printf 'third_party/openx6100-wspr/%s.c ' wspr_encode wspr_demod wspr_fano wsprd/nhash wsprd/wsprd_utils)
python3 tools/host-test/mkstubs.py > "$OUT/stub.c"
{ printf 'u:%s\n' $UP; printf 'android/native/%s.c\n' $APP; printf '%s\n' $FT8Q $WSPR third_party/openx6100-text/*.c third_party/openx6100-jtty/jtty_{demod,fec,pack,proto,rx,source}.c third_party/openx6100-wefax/wefax_pp.c third_party/openx6100-sstv/*.c; echo "$OUT/stub.c"; echo sim; } |
  xargs -P"$(nproc)" -I{} bash -c 'if [ {} = sim ]; then gcc -O2 -w -D_GNU_SOURCE -o "$OUT/hpsdrsim" src/hpsdrsim.c src/newhpsdrsim.c -lm; else one {}; fi'
# JS8 (C++): js8core and OpenX6100's JS8 as they came (compiled again only when changed: jsc_map.cpp is a big one), and ours
JC=third_party/js8core JX=third_party/openx6100-js8
export JF="-std=c++20 -O2 -g1 -w -DNDEBUG -D_GNU_SOURCE -Iandroid/native/apps/js8/standin -I$JC/include -I$JC -I$JX -Iandroid/native/apps/js8 -Iandroid/native/apps/common -pthread"
cxx() {
  case $1 in third_party/js8core/*) o=$OUT/o/jc_ ;; third_party/freedv-text/*) o=$OUT/o/rt_ ;; third_party/*) o=$OUT/o/jx_ ;; *) o=$OUT/o/ ;; esac
  o=$o$(basename "$1" .cpp).o
  case $1 in third_party/*) [ "$o" -nt "$1" ] && return 0 ;; esac
  case $1 in third_party/freedv-text/*) set -- "$1" -Iandroid/native/apps/rade/standin/util ;; esac
  g++ $JF ${2:-} -c "$1" -o "$o"
}
export -f cxx
{ find $JC/src -name '*.cpp'; ls $JX/*.cpp | grep -v -e /js8_tx.cpp -e /testsignal.cpp; ls android/native/apps/js8/*.cpp; echo third_party/freedv-text/pipeline/{rade_text,ldpc_decode,ldpc_encode}.cpp | tr ' ' '\n'; } | xargs -P"$(nproc)" -I{} bash -c 'cxx {}'
{ printf 'CF=%q\n' "$CF"
  printf 'LIBS=(%q %q %q %q %q %q -lz '"${LWS_NEEDS--lssl -lcrypto -lcap}"' -Wl,--wrap=old_protocol_audio_samples -Wl,--wrap=tx_add_mic_sample -Wl,--wrap=SetAnalyzer -Wl,--wrap=recvfrom -Wl,--wrap=__recvfrom_chk -Wl,--wrap=sendto -Wl,--wrap=__sendto_chk -Wl,--wrap=fftwf_plan_dft_1d -Wl,--wrap=fftwf_plan_dft_r2c_1d -Wl,--wrap=fftwf_plan_r2r_1d -Wl,--wrap=fftwf_destroy_plan -Wl,--wrap=fftwf_export_wisdom_to_string -Wl,--wrap=fftwf_import_wisdom_from_string -Wl,--wrap=fftwf_forget_wisdom -lfftw3 -lfftw3f -lstdc++ -lm -pthread)\n' \
    "$OUT/libwdsp.a" "$WLIBS/lib/librnnoise.a" "$WLIBS/lib/libspecbleach.a" "$LWS/lib/libwebsockets.a" "$PWD/build-android/pc-rade/rade.o" "$PWD/build-android/winlink/cargo/release/libdroid_verity.a"; } > "$OUT/flags.sh"
