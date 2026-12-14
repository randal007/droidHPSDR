"""audio_backend.h's functions doing nothing, and what the app's other files provide: for the host test."""
import re
h = open('src/audio_backend.h').read()
print('#include <stdio.h>\n#include <stdarg.h>\n#include <gtk/gtk.h>\n#include "radio.h"\n#include "audio_backend.h"\n#include "droid_app.h"')
h = re.sub(r'/\*.*?\*/|//[^\n]*', '', h, flags=re.S)
for m in re.finditer(r'(?:extern\s+)?([\w ]+?[\w\*])\s+(\**audio_backend_\w+)\s*\(([^;]*?)\)\s*;', h, flags=re.S):
    ret, name, args = m[1].strip().replace('extern ', ''), m[2], ' '.join(m[3].split())
    print(f"__attribute__((weak)) {ret} {name}({args}) {{ {'' if ret == 'void' and name[0] != '*' else 'return 0;'} }}")
print('''unsigned droid_mic_frames(void) { return 0; }
float droid_mic_peak(void) { return 0; }
int droid_test_mute(void) { return receiver[0]->local_audio_mute; }
void droid_log(const char *f, ...) { va_list a; va_start(a, f); fprintf(stderr, "[droid] "); vfprintf(stderr, f, a); fputc('\\n', stderr); va_end(a); }''')
