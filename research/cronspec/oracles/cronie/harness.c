/*
 * cronie oracle harness.
 *
 * Input (stdin), one case per line, tab separated:
 *     zone <TAB> expr <TAB> start (Unix seconds) <TAB> n
 * Output (stdout), one line per case:
 *     !error                      load_entry() rejected "expr cmd\n"
 *     t1 t2 ... tn                the first n runs after start (Unix seconds)
 *
 * Parsing is cronie's own load_entry() (entry.c, linked unmodified). Runs
 * come from replaying crond's main loop (cron.c main(), find_jobs()) minute
 * by minute with TZ=zone: the same virtualTime/timeRunning bookkeeping, the
 * same four wake-up cases (normal, small, medium = DST start, negative = DST
 * end, large) and the same wildcard rule (MIN_STAR|HR_STAR). Simplifications:
 * one job per crontab, jobs take no time (crond's sleep(10) after a batch of
 * catch-up runs is not modelled), no CRON_TZ, no RANDOM_DELAY. Days on which
 * the UTC offset is constant and crond is caught up are skipped quickly when
 * the day cannot match; this only skips minutes where find_jobs() would match
 * nothing.
 */
#define MAIN_PROGRAM
#include "config.h"
#include <pwd.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include "globals.h"
#include "funcs.h"
#include "macros.h"
#include "structs.h"
#include "bitstring.h"

/* Stubs for what load_entry() touches outside parsing. */
char *env_get(const char *name, char **envp) { (void)name; (void)envp; return NULL; }
char **env_copy(char **envp) { (void)envp; return calloc(1, sizeof(char *)); }
char **env_set(char **envp, const char *s) { (void)s; return envp; }
char **env_update_home(char **envp, const char *d) { (void)d; return envp; }
void env_free(char **envp) { free(envp); }
int glue_strings(char *buf, size_t n, const char *a, const char *b, char s) {
	return snprintf(buf, n, "%s%c%s", a, s, b) < (int)n;
}
void log_it(const char *a, PID_T p, const char *b, const char *c, int e) { (void)a; (void)p; (void)b; (void)c; (void)e; }
struct passwd *pw_dup(const struct passwd *pw) {
	struct passwd *p = calloc(1, sizeof *p);
	*p = *pw;
	p->pw_passwd = strdup(pw->pw_passwd ? pw->pw_passwd : "");
	return p;
}

static entry *E;
static time_t now;		/* real time of the minute being processed */
static time_t out[100000];
static int nout, want;

static void find_jobs(int vtime, int doWild, int doNonWild) {
	time_t vs = (time_t)vtime * SECONDS_PER_MINUTE;
	struct tm *tm = gmtime(&vs);
	int minute = tm->tm_min, hour = tm->tm_hour, dom = tm->tm_mday - FIRST_DOM;
	int month = tm->tm_mon + 1 - FIRST_MONTH, dow = tm->tm_wday;
	entry *e = E;
	if (bit_test(e->minute, minute) && bit_test(e->hour, hour) && bit_test(e->month, month) &&
	    (((e->flags & DOM_STAR) || (e->flags & DOW_STAR))
		 ? (bit_test(e->dow, dow) && bit_test(e->dom, dom))
		 : (bit_test(e->dow, dow) || bit_test(e->dom, dom)))) {
		if ((doNonWild && !(e->flags & (MIN_STAR | HR_STAR))) ||
		    (doWild && (e->flags & (MIN_STAR | HR_STAR)))) {
			if (nout == 0 || out[nout - 1] != now)
				out[nout++] = now;
		}
	}
}

static int day_can_match(int vtime) {
	time_t vs = (time_t)vtime * SECONDS_PER_MINUTE;
	struct tm *tm = gmtime(&vs);
	int dom = tm->tm_mday - FIRST_DOM, month = tm->tm_mon + 1 - FIRST_MONTH, dow = tm->tm_wday;
	entry *e = E;
	return bit_test(e->month, month) &&
	       (((e->flags & DOM_STAR) || (e->flags & DOW_STAR))
		    ? (bit_test(e->dow, dow) && bit_test(e->dom, dom))
		    : (bit_test(e->dow, dow) || bit_test(e->dom, dom)));
}

/* crond state */
static long GMToff;
static int isdst_s, clockTime;

static void set_time(void) {
	struct tm tm = *localtime(&now);
	if (tm.tm_isdst != isdst_s) {
		isdst_s = tm.tm_isdst;
		GMToff = get_gmtoff(&now, &tm);
	}
	clockTime = (int)((now + GMToff) / SECONDS_PER_MINUTE);
}

static void run(time_t start, time_t limit) {
	enum { small, medium, large, negative } kind;
	struct tm tm;
	now = start - (start % 60 + 60) % 60;
	tm = *localtime(&now);
	isdst_s = tm.tm_isdst;
	GMToff = get_gmtoff(&now, &tm);
	clockTime = (int)((now + GMToff) / SECONDS_PER_MINUTE);
	int virtualTime = clockTime, timeRunning = clockTime;
	nout = 0;
	while (nout < want && now < limit) {
		/* Fast path: caught up, same offset for the next day, and the
		 * local day cannot match -> jump to just before local midnight. */
		if (virtualTime == timeRunning) {
			time_t ahead = now + 86400;
			struct tm ta = *localtime(&ahead);
			if (ta.tm_isdst == isdst_s && !day_can_match(clockTime + 1)) {
				int lm = (clockTime + 1) % 1440;	/* local minute of day */
				int skip = 1440 - lm - 1;		/* stay before midnight */
				if (skip > 0) {
					now += (time_t)skip * 60;
					clockTime += skip;
					virtualTime = timeRunning = clockTime;
				}
			}
		}
		now += 60;
		set_time();
		timeRunning = clockTime;
		int timeDiff = timeRunning - virtualTime;
		if (timeDiff == 1) {
			virtualTime = timeRunning;
			find_jobs(virtualTime, 1, 1);
			continue;
		}
		if (timeDiff > (3 * MINUTE_COUNT) || timeDiff < -(3 * MINUTE_COUNT))
			kind = large;
		else if (timeDiff > 5)
			kind = medium;
		else if (timeDiff > 0)
			kind = small;
		else
			kind = negative;
		switch (kind) {
		case small:
			do {
				virtualTime++;
				find_jobs(virtualTime, 1, 1);
			} while (virtualTime < timeRunning);
			break;
		case medium:
			find_jobs(timeRunning, 1, 0);
			do {
				virtualTime++;
				find_jobs(virtualTime, 0, 1);
				set_time();
			} while (virtualTime < timeRunning && clockTime == timeRunning);
			break;
		case negative:
			find_jobs(timeRunning, 1, 0);
			break;
		default:
			virtualTime = timeRunning;
			find_jobs(timeRunning, 1, 1);
		}
	}
}

int main(void) {
	static char line[1 << 16];
	struct passwd pw = {0};
	pw.pw_name = "u";
	pw.pw_passwd = "";
	pw.pw_dir = "/tmp";
	pw.pw_uid = 1000;
	setvbuf(stdout, NULL, _IOFBF, 1 << 20);
	while (fgets(line, sizeof line, stdin)) {
		line[strcspn(line, "\n")] = 0;
		char *zone = strtok(line, "\t"), *expr = strtok(NULL, "\t");
		char *st = strtok(NULL, "\t"), *nn = strtok(NULL, "\t");
		if (!zone || !expr || !st || !nn) {
			puts("!input");
			continue;
		}
		static char buf[1 << 16];
		snprintf(buf, sizeof buf, "%s cmd\n", expr);
		FILE *f = fmemopen(buf, strlen(buf), "r");
		E = load_entry(f, NULL, &pw, NULL);
		fclose(f);
		if (!E) {
			puts("!error");
			continue;
		}
		setenv("TZ", zone, 1);
		tzset();
		want = atoi(nn);
		if (want > 100000) want = 100000;
		time_t start = (time_t)atoll(st);
		run(start, start + (time_t)100 * 366 * 86400);
		for (int i = 0; i < nout; i++)
			printf(i ? " %lld" : "%lld", (long long)out[i]);
		putchar('\n');
		free_entry(E);
	}
	return 0;
}
