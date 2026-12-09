/* datefmt oracle: C strftime(3) of the running C library (glibc), C locale.
 *
 *   cc -std=gnu17 -O0 -o probe probe.c && ./probe CONTEXTS PATTERNS > out.tsv
 *
 * The zone is applied through TZ + tzset() + localtime_r(). strftime returns 0
 * both for an empty result and for an overflow; the 64 KiB buffer makes the
 * second impossible for the recorded patterns, so 0 is recorded as "".
 */
#define _GNU_SOURCE
#include <locale.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

static char *unesc(char *s) {
    char *o = s, *r = s;
    for (; *r; r++) {
        if (*r == '\\' && r[1]) {
            r++;
            *o++ = *r == 't' ? '\t' : *r == 'n' ? '\n' : *r == 'r' ? '\r' : *r;
        } else *o++ = *r;
    }
    *o = 0;
    return s;
}

static void put_esc(const char *s) {
    for (; *s; s++) {
        if (*s == '\\') fputs("\\\\", stdout);
        else if (*s == '\t') fputs("\\t", stdout);
        else if (*s == '\n') fputs("\\n", stdout);
        else if (*s == '\r') fputs("\\r", stdout);
        else putchar(*s);
    }
}

int main(int argc, char **argv) {
    if (argc != 3) return 2;
    setlocale(LC_ALL, "C");
    static long long sec[4096];
    static char zone[4096][64];
    int n = 0;
    char line[8192];
    FILE *f = fopen(argv[1], "r");
    while (n < 4096 && fgets(line, sizeof line, f)) {
        char id[16];
        long long ns;
        if (sscanf(line, "%15s %lld %lld %63s", id, &sec[n], &ns, zone[n]) == 4) n++;
    }
    fclose(f);
    f = fopen(argv[2], "r");
    static char buf[65536];
    while (fgets(line, sizeof line, f)) {
        line[strcspn(line, "\n")] = 0;
        unesc(line);
        for (int i = 0; i < n; i++) {
            setenv("TZ", zone[i], 1);
            tzset();
            time_t t = (time_t)sec[i];
            struct tm tm;
            localtime_r(&t, &tm);
            size_t k = strftime(buf, sizeof buf, line, &tm);
            buf[k] = 0;
            if (i) putchar('\t');
            put_esc(buf);
        }
        putchar('\n');
    }
    fclose(f);
    return 0;
}
