// droidHPSDR mock-ups (GPL-3): draws the OpenX6100 shared map's base (x6100_gui src/js8, LGPL-2.1+) for the FT8 pictures.
// Render the X6100 shared map's base (GridTracker Dark Gray) for a mock-up, and project grids onto it.
// usage: mapshot data.bin out.ppm width height lon_c grid...   (whole-world view; prints "grid x y" in px)
#include "map_render.hpp"
#include <cstdio>
#include <cstring>
#include <cmath>
#include <string>
#include <cstdlib>
#include <vector>
using namespace x6100::js8;
int main(int argc, char **argv) {
  map::MapData d; if (!d.load(argv[1])) { fprintf(stderr, "load\n"); return 1; }
  int w = atoi(argv[3]), h = atoi(argv[4]); double lon = atof(argv[5]);
  geo::View v = geo::whole_world(lon, w, h);
  for (int i = 6; i < argc; i++) {   // @zoom, ^latitude at the centre
    if (argv[i][0] == '@') v.px_deg *= atof(argv[i] + 1);
    if (argv[i][0] == '^') v.merc_c = geo::mercator_y(atof(argv[i] + 1));
  }
  std::vector<uint32_t> px(w * h); map::render(d, v, px.data(), w);
  FILE *f = fopen(argv[2], "wb"); fprintf(f, "P6\n%d %d\n255\n", w, h);
  for (uint32_t p : px) { unsigned char c[3] = {(unsigned char)(p >> 16), (unsigned char)(p >> 8), (unsigned char)p}; fwrite(c, 1, 3, f); }
  fclose(f);
  for (int i = 6; i < argc; i++) { if (argv[i][0] == '@' || argv[i][0] == '^') continue;
    if (const char *dash = strchr(argv[i], '-')) {   // A-B: the great circle between two grids
      std::string a(argv[i], dash - argv[i]), b(dash + 1); auto ca = geo::grid_center(a), cb = geo::grid_center(b); if (!ca || !cb) continue;
      printf("%s", argv[i]); double prev = -1;
      for (auto q : geo::great_circle(*ca, *cb, 48)) { double x, y; v.project(q, x, y); if (prev >= 0 && fabs(x - prev) > w / 2) printf(" |"); printf(" %.1f %.1f", x, y); prev = x; }
      printf("\n"); continue; } auto c = geo::grid_center(argv[i]); if (!c) continue; double x, y; v.project(*c, x, y); printf("%s %.1f %.1f\n", argv[i], x, y); }
}
