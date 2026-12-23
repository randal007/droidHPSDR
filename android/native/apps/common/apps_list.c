/* apps_list.c — the apps in apps.c's frame. GPL v3 or later. */
#include <stddef.h>
#include "apps.h"
extern const droid_app app_psk, app_rtty, app_olivia, app_sstv, app_jtty;
const droid_app *const droid_apps[] = { &app_psk, &app_rtty, &app_olivia, &app_sstv, &app_jtty, NULL };
