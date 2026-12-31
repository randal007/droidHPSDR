# droidHPSDR native build: the headless receive test (m1-rx, milestone 1)
# and the app's JNI library (libdroidhpsdr.so, built by Gradle from android/app).
#
# Configure (from the repo root):
#   cmake -S android/native -B build-android/cmake -G Ninja \
#     -DCMAKE_TOOLCHAIN_FILE=$NDK/build/cmake/android.toolchain.cmake \
#     -DANDROID_ABI=arm64-v8a -DANDROID_PLATFORM=31 -DCMAKE_BUILD_TYPE=Release
#   cmake --build build-android/cmake
#
# Needs the libraries from android/deps/build-deps.sh in build-android/arm64-v8a.
# Upstream deskHPSDR files are compiled unchanged from ../../src.

cmake_minimum_required(VERSION 3.22)
project(droidhpsdr C CXX)   # C++ only for the world map (libdroidmap.so)

set(CMAKE_C_STANDARD 17)
set(CMAKE_C_EXTENSIONS ON)   # upstream uses GNU C (e.g. `linux` macro in WDSP headers)

get_filename_component(REPO ${CMAKE_CURRENT_SOURCE_DIR}/../.. ABSOLUTE)
# No folders of the PC that built it in a release (__FILE__, assert)
add_compile_options("$<$<NOT:$<CONFIG:Debug>>:-ffile-prefix-map=${REPO}/=>" "$<$<NOT:$<CONFIG:Debug>>:-ffile-prefix-map=${CMAKE_ANDROID_NDK}/=ndk/>")
set(DEPS ${REPO}/build-android/${ANDROID_ABI})
set(UPSTREAM ${REPO}/src)
set(FT8Q ${REPO}/third_party/ft8-qmx)   # the FT8 decoder, kept as it came
set(OXWSPR ${REPO}/third_party/openx6100-wspr)   # kept as it came
set(OXSSTV_DIR ${REPO}/third_party/openx6100-sstv)   # the same
file(GLOB OXSSTV ${OXSSTV_DIR}/*.c)
set(OXJTTY_DIR ${REPO}/third_party/openx6100-jtty)   # the same
set(OXWEFAX_DIR ${REPO}/third_party/openx6100-wefax)   # the same
set(FDVTEXT ${REPO}/third_party/freedv-text)   # the same
set(OXTEXT_DIR ${REPO}/third_party/openx6100-text)   # the same
file(GLOB OXTEXT ${OXTEXT_DIR}/*.c)
set(WDSP_DIR wdsp-2.20)   # the WDSP deskHPSDR builds (its Makefile's WDSP_DIR); build-deps.sh and tools/host-test/build.sh too

# deskHPSDR files compiled unchanged (see docs/PORTING-NOTES.md).
set(UPSTREAM_SOURCES
  old_protocol.c old_discovery.c discovered.c message.c nw_toolset.c
  band.c mode.c filter.c receiver.c
  vfo.c store.c property.c appearance.c)   # M4: VFO A/B, band stacks, RIT/CTUN, steps, memories, deskHPSDR's props file
list(TRANSFORM UPSTREAM_SOURCES PREPEND ${UPSTREAM}/)

add_library(droidcore STATIC
  ${UPSTREAM_SOURCES}
  compat/glib_compat.c
  headless/radio_state.c
  headless/stubs.c
  headless/net_target.c
  headless/n2adr.c
  headless/xvtr_band.c)
# the FT8 app's way to the receiver's sound (apps/ft8/ft8_app.c): receiver.c's hand-off to TCI goes through there
set_source_files_properties(${UPSTREAM}/receiver.c PROPERTIES COMPILE_DEFINITIONS
  "tci_audio_is_active=droid_rx_tap_on;tci_audio_rx_block=droid_rx_tap;fexchange0=droid_rx_exchange;tci_rx_iq_block=droid_rx_iq")   # RADE (apps/rade/rade_mode.c); the mode finder (apps/finder/finder_app.c)
# a VFO tuned out of a transverter band (headless/xvtr_band.h), and its band's drive (transmit.c, xvtr.c)
set_source_files_properties(${UPSTREAM}/vfo.c PROPERTIES COMPILE_DEFINITIONS
  "set_drive=droid_band_drive")
set_property(SOURCE ${UPSTREAM}/vfo.c APPEND PROPERTY COMPILE_OPTIONS -include ${CMAKE_CURRENT_SOURCE_DIR}/headless/xvtr_band.h)
set_property(SOURCE ${UPSTREAM}/old_protocol.c APPEND PROPERTY COMPILE_OPTIONS -include ${CMAKE_CURRENT_SOURCE_DIR}/headless/xvtr_view.h)
# compat/ first so <gtk/gtk.h>, <glib.h>, <gdk/gdk.h>, <cairo.h> are the shims.
target_include_directories(droidcore PUBLIC
  ${CMAKE_CURRENT_SOURCE_DIR}/compat
  ${CMAKE_CURRENT_SOURCE_DIR}/headless
  ${UPSTREAM}
  ${REPO}/${WDSP_DIR}
  ${DEPS}/fftw-double/include)
# Same audio defines as upstream's Linux build, so struct layouts match its headers.
target_compile_definitions(droidcore PUBLIC __linux__ AUDIO_RINGBUFFER MINIAUDIO)
target_compile_options(droidcore PRIVATE -Wno-unused-parameter)
set_target_properties(droidcore PROPERTIES POSITION_INDEPENDENT_CODE ON)   # linked into libdroidhpsdr.so

# build-deps.sh writes which WDSP built libwdsp.a; a library from another one would link without a word against
# these headers (2.11's SetAnalyzer returns nothing, 2.20's an int: review 2026-12-19)
set(WDSP_STAMP ${DEPS}/wdsp/WDSP_DIR)
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS ${WDSP_STAMP})
if(EXISTS ${WDSP_STAMP})
  file(STRINGS ${WDSP_STAMP} WDSP_BUILT LIMIT_COUNT 1)
endif()
if(NOT "${WDSP_BUILT}" STREQUAL "${WDSP_DIR}")
  message(FATAL_ERROR "libwdsp.a is from '${WDSP_BUILT}', the build uses ${WDSP_DIR}: run android/deps/build-deps.sh wdsp")
endif()
add_library(wdsp STATIC IMPORTED)
set_target_properties(wdsp PROPERTIES IMPORTED_LOCATION ${DEPS}/wdsp/libwdsp.a)
target_link_libraries(droidcore PUBLIC
  wdsp
  ${DEPS}/wdsp-libs/lib/librnnoise.a
  ${DEPS}/wdsp-libs/lib/libspecbleach.a
  ${DEPS}/fftw-double/lib/libfftw3.a
  ${DEPS}/fftw-float/lib/libfftw3f.a
  android log m)

# m1-rx stays RECEIVE ONLY by construction: headless/tx_null.c is its transmit side.
add_executable(m1-rx headless/m1_main.c headless/display_null.c headless/audio_null.c headless/tx_null.c)
target_link_libraries(m1-rx droidcore)

# The app: radio core + upstream display hook + GPU renderer + JNI bridge.
add_library(droidhpsdr SHARED
  ${UPSTREAM}/buffered_audio.c   # deskHPSDR's local audio engine, unchanged
  ${UPSTREAM}/transmitter.c      # M7: deskHPSDR's transmitter (WDSP TX channel), unchanged
  ${UPSTREAM}/tx_off.c           #     graceful MOX off (the speech tail goes out first)
  ${UPSTREAM}/vox.c
  ${UPSTREAM}/sintab.c
  app/transmit.c                 #     radio.c's transmit functions + droidHPSDR's safety
  app/ps_voice_att.c
  app/puresignal.c               #     ps_menu.c: PureSignal (M7 step 4)
  app/cw.c                       #     cw_menu.c: CW, the HL2+'s keyer (M7 step 3)
  ${UPSTREAM}/rigctl.c           # M8: deskHPSDR's CAT server, unchanged
  ${UPSTREAM}/cw_engine.c        #     CW text from a CAT program
  app/cat.c                      #     who may connect, "CAT may transmit"
  ${UPSTREAM}/tci.c              #     deskHPSDR's TCI server and its audio, unchanged
  ${UPSTREAM}/tci_audio.c
  ${UPSTREAM}/rtty_engine.c      #     RTTY from a TCI program
  app/tci_app.c                  #     who may connect, "TCI may transmit"
  ${UPSTREAM}/midi2.c            #     deskHPSDR's MIDI (which control does what) and its actions, unchanged
  ${UPSTREAM}/midi3.c
  ${UPSTREAM}/actions.c
  app/xvtr.c                     #     xvtr_menu.c: transverter bands
  app/oc.c                       #     oc_menu.c: the OC outputs
  app/midi_app.c                 #     the controllers' messages, "MIDI may transmit"
  app/audio_aaudio.c
  app/phone_beep.c
  app/autogain.c
  app/demo.c
  app/dsp.c
  app/radio_core.c
  app/display_bridge.c
  app/gl_render.c
  app/jni_bridge.c
  app/engine_text.c              # the status and lists as text, shared with the remote server
  app/hl2.c
  app/cw_play.c                  # a MIDI keyer's key presses, each at its own time
  app/cw_side.c                  # ...and in Remote its sidetone, on the phone
  app/tx_buffer.c                # CW over WiFi: more transmit signal in store in the radio
  app/netcheck.c                 # PureSignal only on USB Ethernet; times the radio's packets (bursts)
  app/playback.c
  app/remote_sound.c             # remote section 4: the server's sound (Opus) on the phone
  app/remote_mic.c               # remote section 7d: the phone's mic to the server
  apps/ft8/ft8_app.c             # the FT8 app: the receiver's sound in 15 s slots, decoded (docs/APPS-PLAN.md)
  apps/ft8/ft8_decode.c          #     the decoder's interface
  apps/ft8/ft8_qso.c             #     the auto sequence: which message is next
  apps/ft8/ft8_tx.c              #     its tones, keyed through transmit.c
  app/recorder.c                 # the Recorder app's sound
  apps/common/app_tap.c          # the receiver's sound for the apps (shared)
  apps/common/app_tx.c           # the apps' way to the transmitter (shared)
  apps/common/audio_wf.c         # the apps' audio waterfall (shared)
  apps/js8/js8_app.cpp           # the JS8 app: its messages, stations, automatic replies (OpenX6100's rules)
  apps/js8/js8_key.cpp           #     its sound, keyed through transmit.c
  apps/js8/js8_radio.c
  apps/js8/js8_store.cpp         #     the station history
  apps/js8/js8_port.cpp          #     FFTW's one lock
  apps/common/apps.c apps/common/apps_list.c   # the frame of the newer apps
  apps/text/text_app.c           # PSK31, RTTY, Olivia and Hellschreiber: what they share
  apps/text/psk_mode.c apps/text/rtty_mode.c apps/text/olivia_mode.c apps/text/olivia_level.c apps/text/olivia_sync.c
  apps/winlink/wl_app.c apps/winlink/wl_radio.c   # Winlink: its commands; its modem (apps/winlink/bridge, third_party/verityrf) and the radio
  apps/aprs/aprs_app.c           # APRS packets for APRSdroid, through Winlink's modem
  apps/winlink/wl_mail.c         #     its mail: Pat, a program of its own (apps/winlink/mail; build.gradle.kts builds it)
  apps/text/hell_mode.c apps/text/hell_kinds.c apps/text/hell_rx.c apps/text/hell_read.c apps/text/hell_tx.c
  ${OXTEXT}                      # third_party/openx6100-text, untouched
  apps/jtty/jtty_app.c apps/jtty/jtty_hear.c   # JTTY: its commands and the sound sent; what the receiver lacked
  ${OXJTTY_DIR}/jtty_demod.c ${OXJTTY_DIR}/jtty_fec.c ${OXJTTY_DIR}/jtty_pack.c ${OXJTTY_DIR}/jtty_proto.c ${OXJTTY_DIR}/jtty_rx.c ${OXJTTY_DIR}/jtty_source.c   # untouched
  apps/wefax/wefax_app.c         # WeFax: its commands
  apps/wefax/wefax_rx.c apps/wefax/wefax_image.c apps/wefax/wefax_jni.c   # the receiver; a chart straightened and cleaned; for Kotlin
  ${OXWEFAX_DIR}/wefax_pp.c      # untouched: the cleaning network
  apps/navtex/navtex_app.c apps/navtex/sitor_rx.c   # NAVTEX: its commands and pieces of text; the receiver, ours
  apps/dsc/dsc_app.c apps/dsc/dsc_rx.c   # DSC: its commands; the receiver
  apps/cwread/cw_app.c apps/cwread/cw_find.c apps/cwread/cw_read.c   # the CW reader: its commands; the stations found; each one read
  apps/cwread/cw_ear.c apps/cwread/cw_net.c apps/cwread/cw_code.c    # ...the sound and its spectrum; the two networks (third_party/deepcw-engine, modern-cw-decoder); the code
  apps/sstv/sstv_app.c           # SSTV: its commands, a picture finished and sent
  apps/sstv/sstv_rx.c apps/sstv/sstv_tx.c apps/sstv/sstv_work.c
  ${OXSSTV}                      # third_party/openx6100-sstv, untouched
  apps/rade/rade_mode.c apps/rade/rade_voice.c   # RADE V1 and V2, FreeDV's digital voice: as modes of the radio; the voice itself
  ${FDVTEXT}/pipeline/rade_text.cpp ${FDVTEXT}/pipeline/ldpc_decode.cpp ${FDVTEXT}/pipeline/ldpc_encode.cpp   # third_party/freedv-text, untouched: the callsign with it
  ${DEPS}/rade/rade.o            # android/deps/build-rade.sh
  apps/finder/finder_app.c apps/finder/finder.c apps/finder/finder_wide.c   # the mode finder: everything received, on a thread of its own; its engine
  apps/wspr/wspr_app.c           # the WSPR app: two-minute slots, decoded
  apps/wspr/wspr_tx.c            #     its beacon, keyed through transmit.c
  ${OXWSPR}/wspr_encode.c ${OXWSPR}/wspr_demod.c ${OXWSPR}/wspr_fano.c   # third_party/openx6100-wspr, untouched
  ${OXWSPR}/wsprd/nhash.c ${OXWSPR}/wsprd/wsprd_utils.c
  apps/ft8/ft4_wsjtx.c           #     WSJT-X's FT4 decoder in C, with third_party/ft8-qmx's ft8_wsjtx.c (FT8, untouched) in it
  ${FT8Q}/components/ft8_lib/ft8/message.c ${FT8Q}/components/ft8_lib/ft8/text.c ${FT8Q}/components/ft8_lib/ft8/constants.c
  ${FT8Q}/components/ft8_lib/ft8/crc.c ${FT8Q}/components/ft8_lib/ft8/encode.c ${FT8Q}/components/ft8_lib/ft8/ldpc.c
  ${FT8Q}/components/ft8_lib/ft8/osd.c ${FT8Q}/components/ft8_lib/ft8/js8_tables.c
  ${FT8Q}/components/ft8_lib/fft/kiss_fft.c ${FT8Q}/components/ft8_lib/fft/kiss_fftr.c)
set_source_files_properties(apps/ft8/ft4_wsjtx.c PROPERTIES COMPILE_DEFINITIONS FT8_DECODER_WSJTX)
set_source_files_properties(apps/ft8/ft4_wsjtx.c ${FT8Q}/components/ft8_lib/ft8/message.c ${FT8Q}/components/ft8_lib/ft8/text.c
  ${FT8Q}/components/ft8_lib/ft8/constants.c ${FT8Q}/components/ft8_lib/ft8/crc.c ${FT8Q}/components/ft8_lib/ft8/encode.c
  ${FT8Q}/components/ft8_lib/ft8/ldpc.c ${FT8Q}/components/ft8_lib/ft8/osd.c ${FT8Q}/components/ft8_lib/ft8/js8_tables.c
  ${FT8Q}/components/ft8_lib/fft/kiss_fft.c ${FT8Q}/components/ft8_lib/fft/kiss_fftr.c
  ${OXWSPR}/wspr_encode.c ${OXWSPR}/wspr_demod.c ${OXWSPR}/wspr_fano.c ${OXWSPR}/wsprd/nhash.c ${OXWSPR}/wsprd/wsprd_utils.c
  PROPERTIES COMPILE_OPTIONS "-Wno-everything;-O2")
set_source_files_properties(${FDVTEXT}/pipeline/rade_text.cpp ${FDVTEXT}/pipeline/ldpc_decode.cpp ${FDVTEXT}/pipeline/ldpc_encode.cpp PROPERTIES COMPILE_OPTIONS "-Wno-everything;-O2;-I${CMAKE_CURRENT_SOURCE_DIR}/apps/rade/standin/util")
set_source_files_properties(apps/rade/rade_voice.c PROPERTIES COMPILE_OPTIONS "-O2")
set_source_files_properties(apps/finder/finder.c apps/finder/finder_wide.c PROPERTIES COMPILE_OPTIONS "-O3;-fopenmp-simd")
set_source_files_properties(${DEPS}/rade/rade.o PROPERTIES EXTERNAL_OBJECT TRUE GENERATED TRUE)
# apps/text/standin: headers in place of OpenX6100's own, for its files only
set_source_files_properties(${OXTEXT} PROPERTIES COMPILE_OPTIONS "-Wno-everything;-O2;-iquote;${CMAKE_CURRENT_SOURCE_DIR}/apps/text/standin;-I${CMAKE_CURRENT_SOURCE_DIR}/apps/text/standin")
set_source_files_properties(apps/text/olivia_sync.c apps/text/olivia_level.c apps/text/rtty_mode.c apps/text/hell_rx.c apps/text/hell_read.c PROPERTIES COMPILE_OPTIONS "-O2")   # quick enough in a debug build too
# jtty_rx.c asks ours, which asks jtty_demod.c (apps/jtty/jtty_hear.c); quick enough in a debug build too
set_source_files_properties(${OXJTTY_DIR}/jtty_demod.c ${OXJTTY_DIR}/jtty_fec.c ${OXJTTY_DIR}/jtty_rx.c apps/jtty/jtty_hear.c PROPERTIES COMPILE_OPTIONS "-O2")
set_source_files_properties(${OXJTTY_DIR}/jtty_rx.c PROPERTIES COMPILE_DEFINITIONS "jtty_demod_search=jtty_hear_search;jtty_demod_try=jtty_hear_try;jtty_demod_ghost=jtty_hear_ghost")
# the same for WeFax: its network (1.2 MB) built in, nothing on stderr
set_source_files_properties(${OXWEFAX_DIR}/wefax_pp.c PROPERTIES COMPILE_OPTIONS "-Wno-everything;-O3;-include;${CMAKE_CURRENT_SOURCE_DIR}/apps/wefax/standin/quiet.h")
set_source_files_properties(apps/wefax/wefax_rx.c apps/wefax/wefax_image.c PROPERTIES COMPILE_OPTIONS "-O2")
set_source_files_properties(apps/wefax/wefax_image.c PROPERTIES COMPILE_DEFINITIONS "WEFAX_MODEL=${OXWEFAX_DIR}/wefax_pp.bin" OBJECT_DEPENDS ${OXWEFAX_DIR}/wefax_pp.bin)
# apps/sstv/standin: no libsndfile, nothing on stderr; quick enough in a debug build too. The neural denoiser's network is built in.
set_source_files_properties(${OXSSTV} PROPERTIES COMPILE_OPTIONS "-Wno-everything;-O3;-include;${CMAKE_CURRENT_SOURCE_DIR}/apps/sstv/standin/quiet.h;-I${CMAKE_CURRENT_SOURCE_DIR}/apps/sstv/standin")
set_source_files_properties(apps/navtex/sitor_rx.c PROPERTIES COMPILE_OPTIONS "-O2")
set_source_files_properties(apps/dsc/dsc_rx.c PROPERTIES COMPILE_OPTIONS "-O2")
set_source_files_properties(apps/cwread/cw_find.c apps/cwread/cw_read.c apps/cwread/cw_ear.c PROPERTIES COMPILE_OPTIONS "-O3")
set(CW_NARROW ${REPO}/third_party/deepcw-engine/model_narrow.onnx)
set(CW_MODERN ${REPO}/third_party/modern-cw-decoder/model.onnx)
set_source_files_properties(apps/cwread/cw_net.c PROPERTIES COMPILE_OPTIONS "-O3" COMPILE_DEFINITIONS "CW_NARROW=${CW_NARROW};CW_MODERN=${CW_MODERN}" OBJECT_DEPENDS "${CW_NARROW};${CW_MODERN}")
set_source_files_properties(apps/sstv/sstv_rx.c apps/sstv/sstv_tx.c apps/sstv/sstv_work.c PROPERTIES COMPILE_OPTIONS "-O2")
set_source_files_properties(apps/sstv/sstv_work.c PROPERTIES COMPILE_DEFINITIONS "SSTV_MODEL=${OXSSTV_DIR}/sstv_dnn.bin" OBJECT_DEPENDS ${OXSSTV_DIR}/sstv_dnn.bin)
# CAT's way to the transmitter and the network goes through cat.c (who may connect, "CAT may transmit"):
# these names are replaced in these two files only.
set_source_files_properties(${UPSTREAM}/rigctl.c PROPERTIES COMPILE_DEFINITIONS
  "radio_mox_update=droid_cat_mox;radio_tune_update=droid_cat_tune;tx_set_twotone=droid_cat_twotone;set_drive=droid_cat_drive;ext_mox_update=droid_cat_ext_mox;vox_enabled=droid_cat_vox;schedule_action=droid_cat_action;bind=droid_cat_bind;accept=droid_cat_accept;close=droid_cat_close;g_idle_add=droid_cat_idle_add;cw_engine_queue_text=droid_cat_queue_text;tx_ps_onoff=droid_ps_onoff;vfo_id_mode_changed=droid_program_mode;vfo_band_changed=droid_program_band;vfo_step=droid_program_step;vfo_id_step=droid_program_id_step;vfo_move=droid_program_move;vfo_id_move=droid_program_id_move;vfo_a_swap_b=droid_program_swap;vfo_a_to_b=droid_program_a_to_b;vfo_b_to_a=droid_program_b_to_a;vfo_ctun_update=droid_program_ctun")
set_source_files_properties(${UPSTREAM}/cw_engine.c PROPERTIES COMPILE_DEFINITIONS "ext_mox_update=droid_cat_ext_mox")
# The same for TCI (tci_app.c).
set_source_files_properties(${UPSTREAM}/tci.c PROPERTIES COMPILE_DEFINITIONS
  "ext_mox_update=droid_tci_mox;ext_mox_update_immediate=droid_tci_mox_now;g_idle_add=droid_tci_idle_add;cw_engine_set_terminal=droid_tci_cw_terminal;radio_set_drive=droid_tci_drive;cw_engine_queue_text=droid_tci_cw_text;cw_engine_queue_char=droid_tci_cw_char;rtty_engine_start=droid_tci_rtty_start;rtty_engine_queue_text=droid_tci_rtty_text;lws_create_context=droid_tci_create_context;cat_control=droid_tci_count;rigctl_debug=tci_debug;vfo_id_mode_changed=droid_program_mode")
set_source_files_properties(${UPSTREAM}/rtty_engine.c PROPERTIES COMPILE_DEFINITIONS
  "radio_set_mox=droid_tci_rtty_mox;radio_set_mox_immediate=droid_tci_rtty_off")
set_source_files_properties(${UPSTREAM}/transmitter.c PROPERTIES COMPILE_DEFINITIONS
  "tci_get_next_mic_sample=droid_tci_mic;tci_audio_tx_enabled=droid_tci_mic_on;ext_mox_update=droid_tx_gen_mox")
# The same for MIDI (midi_app.c): its actions go through there.
set_source_files_properties(${UPSTREAM}/midi3.c PROPERTIES COMPILE_DEFINITIONS "schedule_action=droid_midi_action")
set_source_files_properties(${UPSTREAM}/midi2.c ${UPSTREAM}/midi3.c ${UPSTREAM}/actions.c PROPERTIES COMPILE_OPTIONS "-Wno-everything")
# PureSignal only over USB Ethernet (puresignal.c): MIDI's and CAT's PS switch goes through droid_ps_onoff.
set_source_files_properties(${UPSTREAM}/actions.c PROPERTIES COMPILE_DEFINITIONS
  "tx_ps_onoff=droid_ps_onoff;vfo_band_changed=droid_program_band;vfo_bandstack_changed=droid_program_bandstack;store_memory_slot=droid_program_store;recall_memory_slot=droid_program_recall;vfo_step=droid_program_step;vfo_id_step=droid_program_id_step;vfo_move=droid_program_move;vfo_id_move=droid_program_id_move;vfo_a_swap_b=droid_program_swap;vfo_a_to_b=droid_program_a_to_b;vfo_b_to_a=droid_program_b_to_a;vfo_ctun_update=droid_action_ctun")
set_source_files_properties(${UPSTREAM}/rigctl.c ${UPSTREAM}/cw_engine.c ${UPSTREAM}/tci.c ${UPSTREAM}/tci_audio.c ${UPSTREAM}/rtty_engine.c
  PROPERTIES COMPILE_OPTIONS "-Wno-everything")
set_property(SOURCE ${UPSTREAM}/rigctl.c APPEND PROPERTY COMPILE_OPTIONS -include ${CMAKE_CURRENT_SOURCE_DIR}/app/cat_recv.h)
target_include_directories(droidhpsdr PRIVATE app apps/ft8 apps/js8 apps/wspr apps/common apps/text apps/jtty ${OXJTTY_DIR} apps/wefax ${OXWEFAX_DIR} apps/navtex apps/dsc apps/cwread apps/finder apps/rade ${FDVTEXT}/pipeline ${DEPS}/rade/include apps/sstv ${OXSSTV_DIR} ${OXTEXT_DIR} ${OXWSPR} ${FT8Q}/main ${FT8Q}/components/ft8_lib ${DEPS}/lws/include ${DEPS}/opus/include)
target_compile_options(droidhpsdr PRIVATE -Wall -Wno-unused-parameter)
# Winlink's modem, in Rust: cargo looks each time whether anything changed (tools/winlink/build.sh)
set(VERITY ${REPO}/build-android/winlink/cargo/aarch64-linux-android/release/libdroid_verity.a)
add_custom_target(verity COMMAND ${REPO}/tools/winlink/build.sh android BYPRODUCTS ${VERITY})
add_dependencies(droidhpsdr verity)
target_link_libraries(droidhpsdr droidjs8 droidcore GLESv3 aaudio ${DEPS}/lws/lib/libwebsockets.a ${DEPS}/opus/lib/libopus.a ${VERITY} z)
# js8_port.cpp: FFTW's planner has two users now (JS8 and NR4), one lock for both
foreach(f plan_dft_1d plan_dft_r2c_1d plan_r2r_1d destroy_plan export_wisdom_to_string import_wisdom_from_string forget_wisdom)
  target_link_options(droidhpsdr PRIVATE -Wl,--wrap=fftwf_${f})
endforeach()
# playback.c: no HL2+ audio while an IQ recording plays (receiver.c's call goes through playback.c)
target_link_options(droidhpsdr PRIVATE -Wl,--wrap=old_protocol_audio_samples)
# cw_play.c: a MIDI keyer's key, set for each transmitted sample
target_link_options(droidhpsdr PRIVATE -Wl,--wrap=tx_add_mic_sample)
# display_bridge.c: the analyzer's real FFT size, for how old a spectrum row is (no smear while tuning)
target_link_options(droidhpsdr PRIVATE -Wl,--wrap=SetAnalyzer)
# netcheck.c: old_protocol.c's packets are timed on their way in (the second is the fortified recvfrom)
target_link_options(droidhpsdr PRIVATE -Wl,--wrap=recvfrom -Wl,--wrap=__recvfrom_chk)
# tx_buffer.c: ... and changed, some of them, on their way out
target_link_options(droidhpsdr PRIVATE -Wl,--wrap=sendto -Wl,--wrap=__sendto_chk)
# 16 KB page devices (Android 15+): NDK 27 still links for 4 KB by default.
target_link_options(droidhpsdr PRIVATE "-Wl,-z,max-page-size=16384")
# JS8's word list is 500 000 pointers: relocations the short way (Android 11 and up), 12 MB less
target_link_options(droidhpsdr PRIVATE "-Wl,--pack-dyn-relocs=relr")

# JS8 (docs/APPS-PLAN.md): the modem (js8core, from JS8Call-improved) and OpenX6100's JS8 on top of it, both as they came.
# Not compiled: cpu_fence.cpp (js8_port.cpp instead), js8_tx.cpp (js8_key.cpp instead), testsignal.cpp (tests).
set(JS8CORE ${REPO}/third_party/js8core)
set(OXJS8 ${REPO}/third_party/openx6100-js8)
file(GLOB_RECURSE JS8CORE_SRC ${JS8CORE}/src/*.cpp)
file(GLOB OXJS8_SRC ${OXJS8}/*.cpp)
list(REMOVE_ITEM OXJS8_SRC ${OXJS8}/js8_tx.cpp ${OXJS8}/testsignal.cpp)
add_library(droidjs8 STATIC ${JS8CORE_SRC} ${OXJS8_SRC})
target_compile_features(droidjs8 PUBLIC cxx_std_20)
target_compile_options(droidjs8 PRIVATE -O2 -Wno-everything)
target_include_directories(droidjs8 PUBLIC ${OXJS8} PRIVATE apps/js8/standin ${JS8CORE}/include ${JS8CORE})   # standin: the little of Boost it uses
target_include_directories(droidjs8 PUBLIC ${DEPS}/fftw-float/include)

# The apps' world map (docs/APPS-PLAN.md): OpenX6100's map code, C++, in a library of its own; nothing of the radio in it.
set(OXMAP ${REPO}/third_party/openx6100-map)   # kept as it came
add_library(droidmap SHARED
  apps/common/map/map_jni.cpp
  apps/common/map/world_map.cpp
  ${OXMAP}/geo.cpp ${OXMAP}/callsign_place.cpp)
target_compile_features(droidmap PRIVATE cxx_std_20)
target_compile_options(droidmap PRIVATE -O2 -Wall -fvisibility=hidden)
target_include_directories(droidmap PRIVATE apps/common/map ${OXMAP})
target_link_options(droidmap PRIVATE "-Wl,-z,max-page-size=16384")
