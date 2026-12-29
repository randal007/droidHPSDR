/* apps_list.c — the apps in apps.c's frame. GPL v3 or later. */
#include <stddef.h>
#include "apps.h"
extern const droid_app app_psk, app_rtty, app_olivia, app_hell, app_sstv, app_jtty, app_wefax, app_navtex, app_dsc, app_cw, droid_winlink_app, droid_aprs_app;
const droid_app *const droid_apps[] = { &app_psk, &app_rtty, &app_olivia, &app_hell, &app_sstv, &app_jtty, &app_wefax, &app_navtex, &app_dsc, &app_cw, &droid_winlink_app, &droid_aprs_app, NULL };
