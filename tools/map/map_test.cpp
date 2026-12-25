// map_test <folder with cty.dat>: the world map's checks (tools/map/build.sh)
// GPL v3 or later.
#include "world_map.h"

#include <chrono>
#include <cmath>
#include <cstdio>
#include <fstream>
#include <iterator>

static int bad, all;
static void check(bool ok, const char *what) { all++; if (!ok) { bad++; printf("FAIL %s\n", what); } }
static std::string file(const std::string &p) {
  std::ifstream f(p, std::ios::binary);
  return {std::istreambuf_iterator<char>(f), {}};
}

int main(int argc, char **argv) {
  if (argc < 2) return 2;
  const std::string c = file(std::string(argv[1]) + "/cty.dat");
  droidmap::Place p;
  check(!droidmap::place("K1ABC", "FN42", p), "no place before the data is loaded");
  check(!droidmap::load("nothing"), "a wrong country file isn't taken");
  auto t0 = std::chrono::steady_clock::now();
  check(droidmap::load(c), "load");
  printf("load %.0f ms\n", std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - t0).count());
  check(droidmap::place("K1ABC", "FN42", p) && !p.approx && std::fabs(p.lat - 42.5) < 1e-6 && std::fabs(p.lon + 71) < 1e-6 && p.continent == "NA", "by grid");
  check(droidmap::place("VE7ABC", "", p) && p.approx && p.where == "British Columbia", "by call area");
  check(droidmap::place("JA1XYZ/P", "", p) && p.approx && p.continent == "AS", "with a suffix");
  check(droidmap::place("DL2ABC", "RR73", p) && !p.approx, "RR73 is a real grid here: the message reader keeps it out");
  check(!droidmap::place("", "", p), "nothing to go by");
  check(droidmap::continent("", "CN89") == "NA", "continent by grid");
  check(droidmap::country("K1ABC") == "United States" && droidmap::country("W5ABC") == "United States" && droidmap::country("JA1XYZ/P") == "Japan" && droidmap::country("KH6ABC") == "Hawaii" && droidmap::country("") == "", "the country, not the call area");
  auto q = droidmap::path(49.5, -123, 35.5, 139, 48);
  check(q.size() == 98 && std::fabs(q[96] - (139 - 360)) < 1e-6, "Vancouver to Tokyo runs west past 180");
  check(std::fabs(droidmap::distanceKm(49.5, -123, 35.5, 139) - 7550) < 100, "distance");
  auto v = droidmap::fit(49.5, -123, {42.5, -71, 32.5, -97}, 2955, 1095);
  check(v.px > 20 && v.lon > -123 && v.lon < -71, "a view of North America");
  printf("Map: %d/%d\n", all - bad, all);
  return bad ? 1 : 0;
}
