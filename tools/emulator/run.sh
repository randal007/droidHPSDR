#!/bin/bash
# A virtual phone the size of an S26 Ultra, for looking at the app when no phone is connected: the arm64 app as it is
# (the x86_64 system image runs arm64 code), GPU drawing on the PC's own graphics card, no window. No radio, no sound:
# "am start ... --ez demo true" for the demo band. Speed and battery say nothing about the real phone.
#   tools/emulator/run.sh          starts it (Ctrl+C stops); then, in another shell:
#   adb -s emulator-5580 install -r android/app/build/outputs/apk/debug/app-debug.apk
#   adb -s emulator-5580 exec-out screencap -p > shot.png
#   adb -s emulator-5580 root; tools/emulator/fingers.py "1300,900>1300,500" "1700,900>1690,510"      (two fingers)
# Once, into a folder of its own (4.4 GB; $E below):
#   sdkmanager --sdk_root=$E emulator platform-tools "system-images;android-35;google_apis;x86_64"
set -e
E=${EMULATOR_SDK:-$HOME/Android/emulator-sdk}; D=$E/avd/s26.avd
if [ ! -f "$D/config.ini" ]; then
  mkdir -p "$D"
  printf 'avd.ini.encoding=UTF-8\npath=%s\ntarget=android-35\n' "$D" > "$E/avd/s26.ini"
  cat > "$D/config.ini" <<X
AvdId=s26
PlayStore.enabled=false
abi.type=x86_64
disk.dataPartition.size=3G
hw.cpu.arch=x86_64
hw.cpu.ncore=6
hw.gpu.enabled=yes
hw.gpu.mode=host
hw.lcd.density=560
hw.lcd.height=3120
hw.lcd.width=1440
hw.ramSize=6144
image.sysdir.1=system-images/android-35/google_apis/x86_64/
tag.id=google_apis
X
fi
export ANDROID_SDK_ROOT=$E ANDROID_HOME=$E ANDROID_AVD_HOME=$E/avd
exec "$E/emulator/emulator" -avd s26 -port 5580 -no-window -no-audio -no-boot-anim -no-snapshot -gpu host
