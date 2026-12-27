/* An open rig's controls: what it offers (from its state, which for NET rigctl holds what
 * rigctld reported) and its levels, functions, RIT / XIT and tuning step read and set, compiled
 * against the Hamlib headers linked, so Rust touches no Hamlib struct or union. */
#include <hamlib/rig.h>

/* The rig's get / set masks: 0 get level, 1 set level, 2 get function, 3 set function. */
unsigned long long verityrf_hamlib_has(RIG *rig, int which)
{
    const struct rig_state *s = HAMLIB_STATE(rig);
    switch (which) {
    case 0: return s->has_get_level;
    case 1: return s->has_set_level;
    case 2: return s->has_get_func;
    case 3: return s->has_set_func;
    }
    return 0;
}

/* Level `level`'s range and step (1 when it is a float level, 0 an int level, -1 not one). */
int verityrf_hamlib_level_gran(RIG *rig, unsigned long long level, double *min, double *max, double *step)
{
    const struct rig_state *s = HAMLIB_STATE(rig);
    int i = rig_setting2idx(level);
    if (i < 0 || i >= RIG_SETTING_MAX)
        return -1;
    if (RIG_LEVEL_IS_FLOAT(level)) {
        *min = s->level_gran[i].min.f;
        *max = s->level_gran[i].max.f;
        *step = s->level_gran[i].step.f;
        return 1;
    }
    *min = s->level_gran[i].min.i;
    *max = s->level_gran[i].max.i;
    *step = s->level_gran[i].step.i;
    return 0;
}

/* A list into `out` (at most `n`), its length: 0 preamp steps (dB), 1 attenuator steps (dB),
 * 2 AGC levels (enum agc_level_e). */
int verityrf_hamlib_list(RIG *rig, int which, int *out, int n)
{
    const struct rig_state *s = HAMLIB_STATE(rig);
    int k = 0, i;
    if (which == 0 || which == 1) {
        const int *l = which == 0 ? s->preamp : s->attenuator;
        for (i = 0; i < HAMLIB_MAXDBLSTSIZ && l[i] != 0 && k < n; i++)
            out[k++] = l[i];
    } else if (which == 2) {
        for (i = 0; i < s->agc_level_count && i < HAMLIB_MAX_AGC_LEVELS && k < n; i++)
            out[k++] = (int)s->agc_levels[i];
    }
    return k;
}

/* The largest RIT (0), XIT (1) or IF shift (2), Hz; 0: none. */
long verityrf_hamlib_max_offset(RIG *rig, int which)
{
    const struct rig_state *s = HAMLIB_STATE(rig);
    return which == 0 ? s->max_rit : which == 1 ? s->max_xit : which == 2 ? s->max_ifshift : 0;
}

/* The tuning steps (Hz) for any mode into `out` (at most `n`), their count. */
int verityrf_hamlib_tuning_steps(RIG *rig, long *out, int n)
{
    const struct rig_state *s = HAMLIB_STATE(rig);
    int k = 0, i;
    for (i = 0; i < HAMLIB_TSLSTSIZ && s->tuning_steps[i].ts != 0 && k < n; i++)
        out[k++] = s->tuning_steps[i].ts;
    return k;
}

/* The VFOs the rig has (a mask of RIG_VFO_*). */
unsigned verityrf_hamlib_vfo_list(RIG *rig)
{
    return (unsigned)HAMLIB_STATE(rig)->vfo_list;
}

/* Read level `level` of `vfo` as a number. */
int verityrf_hamlib_get_level(RIG *rig, unsigned vfo, unsigned long long level, double *out)
{
    value_t v;
    int r = rig_get_level(rig, vfo, level, &v);
    if (r == RIG_OK)
        *out = RIG_LEVEL_IS_FLOAT(level) ? (double)v.f : (double)v.i;
    return r;
}

/* Set level `level` of `vfo`. */
int verityrf_hamlib_set_level(RIG *rig, unsigned vfo, unsigned long long level, double val)
{
    value_t v;
    if (RIG_LEVEL_IS_FLOAT(level))
        v.f = (float)val;
    else
        v.i = (int)(val < 0 ? val - 0.5 : val + 0.5);
    return rig_set_level(rig, vfo, level, v);
}

int verityrf_hamlib_get_func(RIG *rig, unsigned vfo, unsigned long long func, int *on)
{
    return rig_get_func(rig, vfo, func, on);
}

int verityrf_hamlib_set_func(RIG *rig, unsigned vfo, unsigned long long func, int on)
{
    return rig_set_func(rig, vfo, func, on);
}

/* RIT (0), XIT (1) or the tuning step (2), Hz: read. */
int verityrf_hamlib_get_offset(RIG *rig, unsigned vfo, int which, long *hz)
{
    shortfreq_t f = 0;
    int r = which == 0 ? rig_get_rit(rig, vfo, &f) : which == 1 ? rig_get_xit(rig, vfo, &f)
          : which == 2 ? rig_get_ts(rig, vfo, &f) : -RIG_EINVAL;
    *hz = f;
    return r;
}

/* RIT (0), XIT (1) or the tuning step (2), Hz: set. */
int verityrf_hamlib_set_offset(RIG *rig, unsigned vfo, int which, long hz)
{
    return which == 0 ? rig_set_rit(rig, vfo, hz) : which == 1 ? rig_set_xit(rig, vfo, hz)
         : which == 2 ? rig_set_ts(rig, vfo, hz) : -RIG_EINVAL;
}

/* A level's or function's name ("AF", "NB"): 0 level, 1 function; "" for none. */
const char *verityrf_hamlib_setting_name(int which, unsigned long long bit)
{
    const char *s = which == 0 ? rig_strlevel(bit) : rig_strfunc(bit);
    return s ? s : "";
}

const char *verityrf_hamlib_agc_name(int level)
{
    const char *s = rig_stragclevel((enum agc_level_e)level);
    return s ? s : "";
}

/* Whether the rig's backend has a call: 0 set VFO, 1 get VFO, 2 set RIT, 3 get RIT, 4 set XIT,
 * 5 get XIT, 6 set tuning step, 7 get tuning step, 8 the VFO toggle (A/B), 9 get PTT. */
int verityrf_hamlib_can(RIG *rig, int which)
{
    const struct rig_caps *c = rig->caps;
    switch (which) {
    case 0: return c->set_vfo != NULL;
    case 1: return c->get_vfo != NULL;
    case 2: return c->set_rit != NULL;
    case 3: return c->get_rit != NULL;
    case 4: return c->set_xit != NULL;
    case 5: return c->get_xit != NULL;
    case 6: return c->set_ts != NULL;
    case 7: return c->get_ts != NULL;
    case 8: return rig_has_vfo_op(rig, RIG_OP_TOGGLE) != 0;
    case 9: return c->get_ptt != NULL;
    }
    return 0;
}

/* Toggle between VFO A and B. */
int verityrf_hamlib_vfo_toggle(RIG *rig)
{
    return rig_vfo_op(rig, RIG_VFO_CURR, RIG_OP_TOGGLE);
}

/* The modes the rig has (a mask of RIG_MODE_*). */
unsigned long long verityrf_hamlib_mode_list(RIG *rig)
{
    return HAMLIB_STATE(rig)->mode_list;
}
