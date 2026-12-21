/*
 * world_map.cpp — the apps' world map (world_map.h) on OpenX6100's map code. How a station is placed and a view
 * fitted follows OpenX6100's src/js8/js8_map.cpp (VE7NHW, LGPL-2.1-or-later).
 * GPL v3 or later.
 */
#include "world_map.h"

#include "callsign_place.hpp"
#include "geo.hpp"
#include "map_render.hpp"

#include <atomic>
#include <mutex>

namespace geo = x6100::js8::geo;

namespace droidmap {

/* written once by load(), read only after `ready` */
static x6100::js8::map::MapData data;
static x6100::js8::CountryFile countries;
static std::atomic<bool> ready{false};
static std::mutex loading;

bool load(const std::vector<uint8_t> &map, const std::string &cty) {
  std::lock_guard<std::mutex> l(loading);
  if (ready) return true;
  bool ok = data.parse(map);
  ok = countries.parse(cty) && ok;
  ready = ok;
  return ok;
}

bool loaded() { return ready; }

bool place(const std::string &call, const std::string &grid, Place &out) {
  out = Place();
  if (!ready) return false;
  auto pl = call.empty() ? std::nullopt : countries.find(call);
  if (pl) out.continent = pl->continent;
  if (auto c = geo::grid_center(grid)) {
    out.lat = c->lat;
    out.lon = c->lon;
    out.where = grid;
  } else if (pl) {
    out.lat = pl->pos.lat;
    out.lon = pl->pos.lon;
    out.approx = true;
    out.where = pl->region.empty() ? pl->country : pl->region;
  } else {
    return false;
  }
  out.merc = geo::mercator_y(out.lat);
  return true;
}

std::string continent(const std::string &call, const std::string &grid) {
  if (!ready) return "";
  if (!call.empty())
    if (auto pl = countries.find(call)) return pl->continent;
  if (auto c = geo::grid_center(grid))
    if (auto n = countries.continent_near(*c)) return *n;
  return "";
}

static View from(const geo::View &v) { return {v.lon_c, v.merc_c, v.px_deg}; }

View fit(double lat, double lon, const std::vector<double> &pts, int w, int h) {
  std::vector<geo::LatLon> p;
  for (size_t i = 0; i + 1 < pts.size(); i += 2) p.push_back({pts[i], pts[i + 1]});
  return from(geo::fit({lat, lon}, p, w, h));
}

View world(double lon, int w, int h) { return from(geo::whole_world(lon, w, h)); }

std::vector<double> path(double lat1, double lon1, double lat2, double lon2, int n) {
  std::vector<double> out;
  for (const auto &p : geo::great_circle({lat1, lon1}, {lat2, lon2}, n)) {
    out.push_back(p.lon);
    out.push_back(geo::mercator_y(p.lat));
  }
  return out;
}

double distanceKm(double lat1, double lon1, double lat2, double lon2) { return geo::distance_km({lat1, lon1}, {lat2, lon2}); }
double bearing(double lat1, double lon1, double lat2, double lon2) { return geo::bearing_deg({lat1, lon1}, {lat2, lon2}); }

bool render(const View &v, uint32_t *argb, int w, int h) {
  if (!ready || w <= 0 || h <= 0) return false;
  geo::View g;
  g.lon_c = v.lon;
  g.merc_c = v.merc;
  g.px_deg = v.px;
  g.width = w;
  g.height = h;
  x6100::js8::map::render(data, g, argb, w);
  return true;
}

}  // namespace droidmap
