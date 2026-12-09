/* glibc wcwidth(3) for every scalar value, run-length encoded like
 * wcwidth_codepoints.txt (first two columns of values only):
 *   gcc -O2 -o /tmp/glibc_wcwidth glibc_wcwidth.c && /tmp/glibc_wcwidth > glibc.txt
 * Used by compare_glibc.py for FINDINGS.md; not a gate (each glibc release
 * ships its own Unicode version and rules). */
#define _XOPEN_SOURCE 700
#include <locale.h>
#include <stdio.h>
#include <wchar.h>

int main(void) {
    if (!setlocale(LC_ALL, "C.UTF-8")) {
        fprintf(stderr, "no C.UTF-8 locale\n");
        return 2;
    }
    long start = -1, last = -1;
    int prev = 99;
    for (long c = 0; c < 0x110000; c++) {
        if (c >= 0xD800 && c <= 0xDFFF) continue;
        int w = wcwidth((wchar_t)c);
        if (w != prev || c != last + 1) {
            if (start >= 0) printf("%04lX %04lX %d\n", start, last, prev);
            start = c;
            prev = w;
        }
        last = c;
    }
    printf("%04lX %04lX %d\n", start, last, prev);
    return 0;
}
