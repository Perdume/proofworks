/* Excerpt of PostgreSQL 19.0, cut by research/fastdate/db/extract.py.
 * Source: https://ftp.postgresql.org/pub/source/v19.0/postgresql-19.0.tar.bz2
 * SHA-256: a89fd70efbad6a08c7dbed8d4872e3af30170d9e5ca9dc7906523be95b4e692d
 * Every piece below is the upstream text, unchanged, in the order listed in extract.py. */

/* ---- src/include/datatype/timestamp.h:108-108 (macro MONTHS_PER_YEAR) ---- */
#define MONTHS_PER_YEAR 12

/* ---- src/include/datatype/timestamp.h:126-126 (macro SECS_PER_DAY) ---- */
#define SECS_PER_DAY	86400

/* ---- src/include/datatype/timestamp.h:128-128 (macro SECS_PER_MINUTE) ---- */
#define SECS_PER_MINUTE 60

/* ---- src/include/datatype/timestamp.h:129-129 (macro MINS_PER_HOUR) ---- */
#define MINS_PER_HOUR	60

/* ---- src/include/datatype/timestamp.h:131-131 (macro USECS_PER_DAY) ---- */
#define USECS_PER_DAY	INT64CONST(86400000000)

/* ---- src/include/datatype/timestamp.h:132-132 (macro USECS_PER_HOUR) ---- */
#define USECS_PER_HOUR	INT64CONST(3600000000)

/* ---- src/include/datatype/timestamp.h:133-133 (macro USECS_PER_MINUTE) ---- */
#define USECS_PER_MINUTE INT64CONST(60000000)

/* ---- src/include/datatype/timestamp.h:134-134 (macro USECS_PER_SEC) ---- */
#define USECS_PER_SEC	INT64CONST(1000000)

/* ---- src/include/datatype/timestamp.h:220-220 (macro JULIAN_MINYEAR) ---- */
#define JULIAN_MINYEAR (-4713)

/* ---- src/include/datatype/timestamp.h:221-221 (macro JULIAN_MINMONTH) ---- */
#define JULIAN_MINMONTH (11)

/* ---- src/include/datatype/timestamp.h:222-222 (macro JULIAN_MINDAY) ---- */
#define JULIAN_MINDAY (24)

/* ---- src/include/datatype/timestamp.h:223-223 (macro JULIAN_MAXYEAR) ---- */
#define JULIAN_MAXYEAR (5874898)

/* ---- src/include/datatype/timestamp.h:224-224 (macro JULIAN_MAXMONTH) ---- */
#define JULIAN_MAXMONTH (6)

/* ---- src/include/datatype/timestamp.h:225-225 (macro JULIAN_MAXDAY) ---- */
#define JULIAN_MAXDAY (3)

/* ---- src/include/datatype/timestamp.h:227-231 (macro IS_VALID_JULIAN) ---- */
#define IS_VALID_JULIAN(y,m,d) \
	(((y) > JULIAN_MINYEAR || \
	  ((y) == JULIAN_MINYEAR && ((m) >= JULIAN_MINMONTH))) && \
	 ((y) < JULIAN_MAXYEAR || \
	  ((y) == JULIAN_MAXYEAR && ((m) < JULIAN_MAXMONTH))))

/* ---- src/include/datatype/timestamp.h:234-234 (macro UNIX_EPOCH_JDATE) ---- */
#define UNIX_EPOCH_JDATE		2440588 /* == date2j(1970, 1, 1) */

/* ---- src/include/datatype/timestamp.h:235-235 (macro POSTGRES_EPOCH_JDATE) ---- */
#define POSTGRES_EPOCH_JDATE	2451545 /* == date2j(2000, 1, 1) */

/* ---- src/include/datatype/timestamp.h:251-251 (macro DATETIME_MIN_JULIAN) ---- */
#define DATETIME_MIN_JULIAN (0)

/* ---- src/include/datatype/timestamp.h:252-252 (macro DATE_END_JULIAN) ---- */
#define DATE_END_JULIAN (2147483494)	/* == date2j(JULIAN_MAXYEAR, 1, 1) */

/* ---- src/include/datatype/timestamp.h:253-253 (macro TIMESTAMP_END_JULIAN) ---- */
#define TIMESTAMP_END_JULIAN (109203528)	/* == date2j(294277, 1, 1) */

/* ---- src/include/datatype/timestamp.h:256-256 (macro MIN_TIMESTAMP) ---- */
#define MIN_TIMESTAMP	INT64CONST(-211813488000000000)

/* ---- src/include/datatype/timestamp.h:258-258 (macro END_TIMESTAMP) ---- */
#define END_TIMESTAMP	INT64CONST(9223371331200000000)

/* ---- src/include/datatype/timestamp.h:262-264 (macro IS_VALID_DATE) ---- */
#define IS_VALID_DATE(d) \
	((DATETIME_MIN_JULIAN - POSTGRES_EPOCH_JDATE) <= (d) && \
	 (d) < (DATE_END_JULIAN - POSTGRES_EPOCH_JDATE))

/* ---- src/include/datatype/timestamp.h:267-267 (macro IS_VALID_TIMESTAMP) ---- */
#define IS_VALID_TIMESTAMP(t)  (MIN_TIMESTAMP <= (t) && (t) < END_TIMESTAMP)

/* ---- src/include/utils/datetime.h:250-254 (macro TMODULO) ---- */
#define TMODULO(t,q,u) \
do { \
	(q) = ((t) / (u)); \
	if ((q) != 0) (t) -= ((q) * (u)); \
} while(0)

/* ---- src/include/common/int.h:234-259 (inline pg_add_s64_overflow) ---- */
static inline bool
pg_add_s64_overflow(int64 a, int64 b, int64 *result)
{
#if defined(HAVE__BUILTIN_OP_OVERFLOW)
	return __builtin_add_overflow(a, b, result);
#elif defined(HAVE_INT128)
	int128		res = (int128) a + (int128) b;

	if (res > PG_INT64_MAX || res < PG_INT64_MIN)
	{
		*result = 0x5EED;		/* to avoid spurious warnings */
		return true;
	}
	*result = (int64) res;
	return false;
#else
	if ((a > 0 && b > 0 && a > PG_INT64_MAX - b) ||
		(a < 0 && b < 0 && a < PG_INT64_MIN - b))
	{
		*result = 0x5EED;		/* to avoid spurious warnings */
		return true;
	}
	*result = a + b;
	return false;
#endif
}

/* ---- src/include/common/int.h:292-333 (inline pg_mul_s64_overflow) ---- */
static inline bool
pg_mul_s64_overflow(int64 a, int64 b, int64 *result)
{
#if defined(HAVE__BUILTIN_OP_OVERFLOW)
	return __builtin_mul_overflow(a, b, result);
#elif defined(HAVE_INT128)
	int128		res = (int128) a * (int128) b;

	if (res > PG_INT64_MAX || res < PG_INT64_MIN)
	{
		*result = 0x5EED;		/* to avoid spurious warnings */
		return true;
	}
	*result = (int64) res;
	return false;
#else
	/*
	 * Overflow can only happen if at least one value is outside the range
	 * sqrt(min)..sqrt(max) so check that first as the division can be quite a
	 * bit more expensive than the multiplication.
	 *
	 * Multiplying by 0 or 1 can't overflow of course and checking for 0
	 * separately avoids any risk of dividing by 0.  Be careful about dividing
	 * INT_MIN by -1 also, note reversing the a and b to ensure we're always
	 * dividing it by a positive value.
	 *
	 */
	if ((a > PG_INT32_MAX || a < PG_INT32_MIN ||
		 b > PG_INT32_MAX || b < PG_INT32_MIN) &&
		a != 0 && a != 1 && b != 0 && b != 1 &&
		((a > 0 && b > 0 && a > PG_INT64_MAX / b) ||
		 (a > 0 && b < 0 && b < PG_INT64_MIN / a) ||
		 (a < 0 && b > 0 && a < PG_INT64_MIN / b) ||
		 (a < 0 && b < 0 && a < PG_INT64_MAX / b)))
	{
		*result = 0x5EED;		/* to avoid spurious warnings */
		return true;
	}
	*result = a * b;
	return false;
#endif
}

/* ---- src/backend/utils/adt/datetime.c:296-319 (func date2j) ---- */
int
date2j(int year, int month, int day)
{
	int			julian;
	int			century;

	if (month > 2)
	{
		month += 1;
		year += 4800;
	}
	else
	{
		month += 13;
		year += 4799;
	}

	century = year / 100;
	julian = year * 365 - 32167;
	julian += year / 4 - century + century / 4;
	julian += 7834 * month / 256 + day;

	return julian;
}								/* date2j() */

/* ---- src/backend/utils/adt/datetime.c:321-344 (func j2date) ---- */
void
j2date(int jd, int *year, int *month, int *day)
{
	unsigned int julian;
	unsigned int quad;
	unsigned int extra;
	int			y;

	julian = jd;
	julian += 32044;
	quad = julian / 146097;
	extra = (julian - quad * 146097) * 4 + 3;
	julian += 60 + quad * 3 + extra / 146097;
	quad = julian / 1461;
	julian -= quad * 1461;
	y = julian * 4 / 1461;
	julian = ((y != 0) ? ((julian + 305) % 365) : ((julian + 306) % 366))
		+ 123;
	y += quad * 4;
	*year = y - 4800;
	quad = julian * 2141 / 65536;
	*day = julian - 7834 * quad / 256;
	*month = (quad + 10) % MONTHS_PER_YEAR + 1;
}								/* j2date() */

/* ---- src/backend/utils/adt/datetime.c:354-364 (func j2day) ---- */
int
j2day(int date)
{
	date += 1;
	date %= 7;
	/* Cope if division truncates towards zero, as it probably does */
	if (date < 0)
		date += 7;

	return date;
}								/* j2day() */

/* ---- src/backend/utils/adt/timestamp.c:2139-2143 (func time2t) ---- */
static TimeOffset
time2t(const int hour, const int min, const int sec, const fsec_t fsec)
{
	return (((((hour * MINS_PER_HOUR) + min) * SECS_PER_MINUTE) + sec) * USECS_PER_SEC) + fsec;
}

/* ---- src/backend/utils/adt/timestamp.c:2145-2150 (func dt2local) ---- */
static Timestamp
dt2local(Timestamp dt, int timezone)
{
	dt -= (timezone * USECS_PER_SEC);
	return dt;
}

/* ---- src/backend/utils/adt/timestamp.c:1890-1903 (func dt2time) ---- */
void
dt2time(Timestamp jd, int *hour, int *min, int *sec, fsec_t *fsec)
{
	TimeOffset	time;

	time = jd;

	*hour = time / USECS_PER_HOUR;
	time -= (*hour) * USECS_PER_HOUR;
	*min = time / USECS_PER_MINUTE;
	time -= (*min) * USECS_PER_MINUTE;
	*sec = time / USECS_PER_SEC;
	*fsec = time - (*sec * USECS_PER_SEC);
}								/* dt2time() */

/* ---- src/backend/utils/adt/timestamp.c:1917-2003 (func timestamp2tm) ---- */
int
timestamp2tm(Timestamp dt, int *tzp, struct pg_tm *tm, fsec_t *fsec, const char **tzn, pg_tz *attimezone)
{
	Timestamp	date;
	Timestamp	time;
	pg_time_t	utime;

	/* Use session timezone if caller asks for default */
	if (attimezone == NULL)
		attimezone = session_timezone;

	time = dt;
	TMODULO(time, date, USECS_PER_DAY);

	if (time < INT64CONST(0))
	{
		time += USECS_PER_DAY;
		date -= 1;
	}

	/* add offset to go from J2000 back to standard Julian date */
	date += POSTGRES_EPOCH_JDATE;

	/* Julian day routine does not work for negative Julian days */
	if (date < 0 || date > (Timestamp) INT_MAX)
		return -1;

	j2date((int) date, &tm->tm_year, &tm->tm_mon, &tm->tm_mday);
	dt2time(time, &tm->tm_hour, &tm->tm_min, &tm->tm_sec, fsec);

	/* Done if no TZ conversion wanted */
	if (tzp == NULL)
	{
		tm->tm_isdst = -1;
		tm->tm_gmtoff = 0;
		tm->tm_zone = NULL;
		if (tzn != NULL)
			*tzn = NULL;
		return 0;
	}

	/*
	 * If the time falls within the range of pg_time_t, use pg_localtime() to
	 * rotate to the local time zone.
	 *
	 * First, convert to an integral timestamp, avoiding possibly
	 * platform-specific roundoff-in-wrong-direction errors, and adjust to
	 * Unix epoch.  Then see if we can convert to pg_time_t without loss. This
	 * coding avoids hardwiring any assumptions about the width of pg_time_t,
	 * so it should behave sanely on machines without int64.
	 */
	dt = (dt - *fsec) / USECS_PER_SEC +
		(POSTGRES_EPOCH_JDATE - UNIX_EPOCH_JDATE) * SECS_PER_DAY;
	utime = (pg_time_t) dt;
	if ((Timestamp) utime == dt)
	{
		struct pg_tm *tx = pg_localtime(&utime, attimezone);

		tm->tm_year = tx->tm_year + 1900;
		tm->tm_mon = tx->tm_mon + 1;
		tm->tm_mday = tx->tm_mday;
		tm->tm_hour = tx->tm_hour;
		tm->tm_min = tx->tm_min;
		tm->tm_sec = tx->tm_sec;
		tm->tm_isdst = tx->tm_isdst;
		tm->tm_gmtoff = tx->tm_gmtoff;
		tm->tm_zone = tx->tm_zone;
		*tzp = -tm->tm_gmtoff;
		if (tzn != NULL)
			*tzn = tm->tm_zone;
	}
	else
	{
		/*
		 * When out of range of pg_time_t, treat as GMT
		 */
		*tzp = 0;
		/* Mark this as *no* time zone available */
		tm->tm_isdst = -1;
		tm->tm_gmtoff = 0;
		tm->tm_zone = NULL;
		if (tzn != NULL)
			*tzn = NULL;
	}

	return 0;
}

/* ---- src/backend/utils/adt/timestamp.c:2014-2047 (func tm2timestamp) ---- */
int
tm2timestamp(struct pg_tm *tm, fsec_t fsec, int *tzp, Timestamp *result)
{
	TimeOffset	date;
	TimeOffset	time;

	/* Prevent overflow in Julian-day routines */
	if (!IS_VALID_JULIAN(tm->tm_year, tm->tm_mon, tm->tm_mday))
	{
		*result = 0;			/* keep compiler quiet */
		return -1;
	}

	date = date2j(tm->tm_year, tm->tm_mon, tm->tm_mday) - POSTGRES_EPOCH_JDATE;
	time = time2t(tm->tm_hour, tm->tm_min, tm->tm_sec, fsec);

	if (unlikely(pg_mul_s64_overflow(date, USECS_PER_DAY, result) ||
				 pg_add_s64_overflow(*result, time, result)))
	{
		*result = 0;			/* keep compiler quiet */
		return -1;
	}
	if (tzp != NULL)
		*result = dt2local(*result, -(*tzp));

	/* final range check catches just-out-of-range timestamps */
	if (!IS_VALID_TIMESTAMP(*result))
	{
		*result = 0;			/* keep compiler quiet */
		return -1;
	}

	return 0;
}
