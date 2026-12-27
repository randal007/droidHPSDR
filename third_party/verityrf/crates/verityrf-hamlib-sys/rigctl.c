/* One rigctld command run by Hamlib's own rigctld parser (rigctl_parse, linked from
 * libhamlib_rigctl.a) against an open rig, with the command read from memory and the answer
 * written to memory. The caller keeps each session's parser state (VFO mode, extended answer,
 * answer separator) and serialises the calls: the parser has static state of its own. */
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <hamlib/rig.h>
#ifdef _WIN32
#include <windows.h>
#endif

typedef void (*verityrf_sync_cb)(int);
extern int rigctl_parse(RIG *rig, FILE *fin, FILE *fout, char *argv[], int argc, verityrf_sync_cb sync_cb,
                        int interactive, int prompt, int *vfo_mode, char send_cmd_term, int *ext_resp,
                        char *resp_sep, int use_password);
extern void rigctl_parse_init(void);
extern powerstat_t rig_powerstat;

/* The parser's thread key, and the power state rigctld assumes for its clients (on). */
void verityrf_rigctl_init(void)
{
    rigctl_parse_init();
    rig_powerstat = RIG_POWER_ON;
}

#ifdef _WIN32
/* A temporary file in the user's temporary directory, deleted when closed (the C runtime's
 * tmpfile() writes to the root of the drive, which a user may not write to). */
static FILE *temp_file(void)
{
    wchar_t dir[MAX_PATH + 1], name[MAX_PATH + 1];
    DWORD n = GetTempPathW(MAX_PATH + 1, dir);
    FILE *f;
    if (n == 0 || n > MAX_PATH || !GetTempFileNameW(dir, L"vrc", 0, name))
        return NULL;
    f = _wfopen(name, L"w+bTD");
    if (!f)
        DeleteFileW(name);
    return f;
}

static FILE *open_in(const char *cmd, size_t len)
{
    FILE *f = temp_file();
    if (!f)
        return NULL;
    if (fwrite(cmd, 1, len, f) != len || fflush(f) != 0) {
        fclose(f);
        return NULL;
    }
    rewind(f);
    return f;
}

static FILE *open_out(char **buf, size_t *n)
{
    *buf = NULL;
    *n = 0;
    return temp_file();
}

/* The bytes written to `f`, in a malloc'd buffer; `f` is closed. */
static int close_out(FILE *f, char **buf, size_t *n)
{
    long size;
    fflush(f);
    size = ftell(f);
    if (size < 0) {
        fclose(f);
        return -1;
    }
    *buf = malloc((size_t)size + 1);
    if (!*buf) {
        fclose(f);
        return -1;
    }
    rewind(f);
    *n = fread(*buf, 1, (size_t)size, f);
    fclose(f);
    return 0;
}
#else
static FILE *open_in(const char *cmd, size_t len)
{
    return fmemopen((void *)cmd, len, "r");
}

static FILE *open_out(char **buf, size_t *n)
{
    *buf = NULL;
    *n = 0;
    return open_memstream(buf, n);
}

static int close_out(FILE *f, char **buf, size_t *n)
{
    (void)buf;
    (void)n;
    return fclose(f) == 0 ? 0 : -1;
}
#endif

/* Run the command `cmd` (`len` bytes, one rigctld command and its arguments) as rigctld does
 * for a client: Hamlib's return code (RIG_OK, a negative RIG_E* code, or the parser's 1 end /
 * 2 error); the answer in *out (malloc'd, *out_len bytes; free it with
 * verityrf_rigctl_free), NULL when no memory stream could be made. */
int verityrf_rigctl_line(RIG *rig, const char *cmd, size_t len, int *vfo_mode, int *ext_resp, char *resp_sep,
                         char **out, size_t *out_len)
{
    char *argv[1] = { NULL };
    FILE *fin, *fout;
    int r;
    *out = NULL;
    *out_len = 0;
    if (len == 0)
        return -RIG_EINVAL;
    fin = open_in(cmd, len);
    if (!fin)
        return -RIG_EINTERNAL;
    fout = open_out(out, out_len);
    if (!fout) {
        fclose(fin);
        return -RIG_EINTERNAL;
    }
    errno = 0;
    r = rigctl_parse(rig, fin, fout, argv, 0, NULL, 1, 0, vfo_mode, '\r', ext_resp, resp_sep, 0);
    fclose(fin);
    if (close_out(fout, out, out_len) != 0) {
        free(*out);
        *out = NULL;
        *out_len = 0;
        return -RIG_EINTERNAL;
    }
    return r;
}

void verityrf_rigctl_free(char *p)
{
    free(p);
}
