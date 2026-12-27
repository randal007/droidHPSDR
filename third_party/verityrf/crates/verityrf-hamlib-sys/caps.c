/* The model's transmit ranges (modes and frequencies), read from its caps here, compiled against
 * the Hamlib headers linked, so Rust touches no Hamlib struct. */
#include <hamlib/rig.h>

/* Transmit range `i` of `model` (list 1, then list 2): its frequencies, Hz, and modes; 0 past
 * the last range or for an unknown model. */
int verityrf_hamlib_tx_range(unsigned model, int i, double *start, double *end, unsigned long long *modes)
{
    const struct rig_caps *c = rig_get_caps(model);
    const freq_range_t *lists[2];
    int l, n;
    if (!c || i < 0)
        return 0;
    lists[0] = c->tx_range_list1;
    lists[1] = c->tx_range_list2;
    for (l = 0; l < 2; l++) {
        for (n = 0; n < HAMLIB_FRQRANGESIZ && !RIG_IS_FRNG_END(lists[l][n]); n++) {
            if (i-- == 0) {
                *start = lists[l][n].startf;
                *end = lists[l][n].endf;
                *modes = lists[l][n].modes;
                return 1;
            }
        }
    }
    return 0;
}
