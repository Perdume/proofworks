/* Minimal surroundings for the PostgreSQL excerpt (upstream/postgres/excerpt.c).
 * Only the types and helpers the excerpt refers to; nothing here changes what the
 * upstream functions compute. Build flags follow PostgreSQL's configure:
 * -O2 -fwrapv -fexcess-precision=standard -fno-strict-aliasing. */
#include <limits.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef int32_t int32;
typedef int64_t int64;
typedef int64 Timestamp;
typedef int64 TimeOffset;
typedef int32 fsec_t;
typedef int64 pg_time_t;
#define INT64CONST(x) INT64_C(x)
#define PG_INT64_MAX INT64_MAX
#define PG_INT64_MIN INT64_MIN
#define HAVE__BUILTIN_OP_OVERFLOW 1
#define unlikely(x) __builtin_expect((x) != 0, 0)

/* src/include/pgtime.h */
struct pg_tm {
	int tm_sec;
	int tm_min;
	int tm_hour;
	int tm_mday;
	int tm_mon;
	int tm_year;
	int tm_wday;
	int tm_yday;
	int tm_isdst;
	long int tm_gmtoff;
	const char *tm_zone;
};
typedef struct pg_tz pg_tz;
/* The harness always passes tzp == NULL (UTC), so the time zone path is never taken. */
static pg_tz *session_timezone = NULL;
static struct pg_tm *pg_localtime(const pg_time_t *t, const pg_tz *tz) {
	(void)t;
	(void)tz;
	__builtin_trap();
}

#include "../upstream/postgres/excerpt.c"

int fd_pg_date2j(int y, int m, int d) { return date2j(y, m, d); }
void fd_pg_j2date(int jd, int *out) { j2date(jd, &out[0], &out[1], &out[2]); }
int fd_pg_j2day(int jd) { return j2day(jd); }
int fd_pg_is_valid_julian(int y, int m, int d) { return IS_VALID_JULIAN(y, m, d); }
int fd_pg_is_valid_date(int64 d) { return IS_VALID_DATE(d); }
int fd_pg_is_valid_timestamp(int64 t) { return IS_VALID_TIMESTAMP(t); }
void fd_pg_dt2time(int64 t, int *out) { fsec_t f; dt2time(t, &out[0], &out[1], &out[2], &f); out[3] = f; }
int64 fd_pg_time2t(int h, int m, int s, int f) { return time2t(h, m, s, f); }
/* out: year, month, day, hour, minute, second, fsec */
int fd_pg_timestamp2tm(int64 dt, int *out) {
	struct pg_tm tm = {0};
	fsec_t fsec = 0;
	int r = timestamp2tm(dt, NULL, &tm, &fsec, NULL, NULL);
	out[0] = tm.tm_year; out[1] = tm.tm_mon; out[2] = tm.tm_mday;
	out[3] = tm.tm_hour; out[4] = tm.tm_min; out[5] = tm.tm_sec; out[6] = fsec;
	return r;
}
int fd_pg_tm2timestamp(const int *in, int64 *result) {
	struct pg_tm tm = {0};
	tm.tm_year = in[0]; tm.tm_mon = in[1]; tm.tm_mday = in[2];
	tm.tm_hour = in[3]; tm.tm_min = in[4]; tm.tm_sec = in[5];
	return tm2timestamp(&tm, in[6], NULL, result);
}
int64 fd_pg_const(int which) {
	switch (which) {
	case 0: return POSTGRES_EPOCH_JDATE;
	case 1: return DATE_END_JULIAN;
	case 2: return TIMESTAMP_END_JULIAN;
	case 3: return MIN_TIMESTAMP;
	case 4: return END_TIMESTAMP;
	case 5: return USECS_PER_DAY;
	default: return 0;
	}
}
