/* Minimal surroundings for the SQLite excerpt (upstream/sqlite/excerpt.c).
 * Build flags: -O2 (the amalgamation's configure default). */
#include <assert.h>
#include <stdint.h>
#include <string.h>

typedef int64_t sqlite3_int64;
typedef int64_t i64;
typedef struct DateTime DateTime; /* sqlite3.c declares this on the line before the struct */

#include "../upstream/sqlite/excerpt.c"

/* julianday text -> iJD as computeJD sees it. hms = 0: date only. */
int fd_sqlite_compute_jd(int Y, int M, int D, int hms, int h, int m, double s, int64_t *iJD) {
	DateTime p;
	memset(&p, 0, sizeof(p));
	p.Y = Y; p.M = M; p.D = D; p.validYMD = 1;
	if (hms) { p.h = h; p.m = m; p.s = s; p.validHMS = 1; }
	computeJD(&p);
	if (p.isError) return 1;
	*iJD = p.iJD;
	return 0;
}
/* iJD -> (Y, M, D); returns 1 when computeYMD puts the value in its error state (SQL NULL). */
int fd_sqlite_compute_ymd(int64_t iJD, int *out) {
	DateTime p;
	memset(&p, 0, sizeof(p));
	p.iJD = iJD; p.validJD = 1;
	computeYMD(&p);
	if (p.isError) return 1;
	out[0] = p.Y; out[1] = p.M; out[2] = p.D;
	return 0;
}
/* iJD -> (h, m, s); also the two integers the formatters derive from s
 * (datetimeFunc/timeFunc: "(int)x.s" and "(int)(1000.0*x.s + 0.5)"). */
void fd_sqlite_compute_hms(int64_t iJD, int *out, double *s) {
	DateTime p;
	memset(&p, 0, sizeof(p));
	p.iJD = iJD; p.validJD = 1;
	computeHMS(&p);
	out[0] = p.h; out[1] = p.m;
	out[2] = (int)p.s;
	out[3] = (int)(1000.0*p.s + 0.5);
	*s = p.s;
}
int fd_sqlite_valid_jd(int64_t iJD) { return validJulianDay(iJD); }
