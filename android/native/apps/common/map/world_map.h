/*
 * world_map.h — the apps' world map (docs/APPS-PLAN.md): OpenX6100's map code (third_party/openx6100-map) for any app
 * that shows stations on a map (FT8 now; JS8 and WSPR later). It says where a station is, how paths run and which
 * view fits; the drawing is the GPU's (WorldMap.kt, MapGl.kt). Runs on the phone only, in Direct and in
 * Remote. In a library of its own (libdroidmap.so: C++, nothing of the radio in it).
 * GPL v3 or later.
 */
#pragma once
#include <string>
#include <vector>

namespace droidmap {

/** A view: the centre (longitude; Web Mercator y, in degrees of longitude at the equator) and pixels a degree. */
struct View { double lon, merc, px; };

/** A station's place. merc is lat as Web Mercator y (as View's). */
struct Place {
  double lat = 0, lon = 0, merc = 0;
  bool approx = false;         /* by its callsign, not a grid */
  std::string continent;       /* "NA" ..., "" unknown */
  std::string where;           /* the grid, else "British Columbia", "Canada" ... */
};

/** The country file, once. False if it isn't one. */
bool load(const std::string &countries);
bool loaded();

/** Where a station is: its grid if it's one, else its callsign's region or country. */
bool place(const std::string &call, const std::string &grid, Place &out);
/** Your continent: your callsign's, else the country nearest your grid; "" unknown. */
std::string continent(const std::string &call, const std::string &grid);
/** The country a callsign is of, as the country file (and an award) counts them; "" unknown. */
std::string country(const std::string &call);

/** The view that shows home and the points (lat, lon pairs) with a margin, never closer in than 40 x 18 degrees. */
View fit(double lat, double lon, const std::vector<double> &pts, int w, int h);
/** The whole inhabited world, centred on lon. */
View world(double lon, int w, int h);

/** The great circle from a to b, n + 1 points as lon, merc pairs; longitudes run on past +-180. */
std::vector<double> path(double lat1, double lon1, double lat2, double lon2, int n);
double distanceKm(double lat1, double lon1, double lat2, double lon2);
double bearing(double lat1, double lon1, double lat2, double lon2);

}  // namespace droidmap
