// map_test <folder with js8_map.bin and cty.dat> <output folder>: the world map's checks (tools/map/build.sh)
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
  if (argc < 3) return 2;
  const std::string in = argv[1], out = argv[2];
  const std::string m = file(in + "/js8_map.bin"), c = file(in + "/cty.dat");
  droidmap::Place p;
  check(!droidmap::place("K1ABC", "FN42", p), "no place before the data is loaded");
  check(!droidmap::load({1, 2, 3}, c), "a wrong map file isn't taken");
  auto t0 = std::chrono::steady_clock::now();
  check(droidmap::load({m.begin(), m.end()}, c), "load");
  printf("load %.0f ms\n", std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - t0).count());
  check(droidmap::place("K1ABC", "FN42", p) && !p.approx && std::fabs(p.lat - 42.5) < 1e-6 && std::fabs(p.lon + 71) < 1e-6 && p.continent == "NA", "by grid");
  check(droidmap::place("VE7ABC", "", p) && p.approx && p.where == "British Columbia", "by call area");
  check(droidmap::place("JA1XYZ/P", "", p) && p.approx && p.continent == "AS", "with a suffix");
  check(droidmap::place("DL2ABC", "RR73", p) && !p.approx, "RR73 is a real grid here: the message reader keeps it out");
  check(!droidmap::place("", "", p), "nothing to go by");
  check(droidmap::continent("", "CN89") == "NA", "continent by grid");
  auto v = droidmap::world(-123, 2900, 1000);
  auto q = droidmap::path(49.5, -123, 35.5, 139, 48);
  check(q.size() == 98 && std::fabs(q[96] - (139 - 360)) < 1e-6, "Vancouver to Tokyo runs west past 180");
  check(std::fabs(droidmap::distanceKm(49.5, -123, 35.5, 139) - 7550) < 100, "distance");
  const struct { const char *name; droidmap::View v; int w, h; } views[] = {
    {"world", v, 2955, 1095},
    {"split", droidmap::fit(49.5, -123, {42.5, -71, 52.5, 13, 35.5, 139}, 2955, 465), 2955, 465},
    {"near", droidmap::fit(49.5, -123, {42.5, -71, 32.5, -97}, 2955, 1095), 2955, 1095}};
  for (const auto &s : views) {
    std::vector<uint32_t> px((size_t)s.w * s.h);
    double best = 1e9;
    for (int k = 0; k < 5; k++) {
      t0 = std::chrono::steady_clock::now();
      check(droidmap::render(s.v, px.data(), s.w, s.h), "render");
      best = std::min(best, std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - t0).count());
    }
    printf("%s %dx%d: %.0f ms (%.1f px a degree)\n", s.name, s.w, s.h, best, s.v.px);
    std::ofstream f(out + "/" + s.name + ".ppm", std::ios::binary);
    f << "P6\n" << s.w << " " << s.h << "\n255\n";
    for (uint32_t x : px) { const char rgb[3] = {(char)(x >> 16), (char)(x >> 8), (char)x}; f.write(rgb, 3); }
  }
  printf("Map: %d/%d\n", all - bad, all);
  return bad ? 1 : 0;
}
