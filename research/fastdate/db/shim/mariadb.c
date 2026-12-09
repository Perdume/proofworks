/* Minimal surroundings for the MariaDB excerpt (upstream/mariadb/excerpt.c).
 * Release build: DBUG_* compile to nothing (DBUG_OFF), DBUG_ASSERT is off. -O2. */
typedef unsigned int uint;
typedef unsigned char uchar;
typedef unsigned long ulong;
#define DBUG_ENTER(a)
#define DBUG_RETURN(a) return (a)
#define DBUG_PRINT(a, b)
#define DBUG_ASSERT(a)
typedef char bool;

#include "../upstream/mariadb/excerpt.c"

long fd_maria_calc_daynr(uint y, uint m, uint d) { return calc_daynr(y, m, d); }
int fd_maria_get_date_from_daynr(long daynr, uint *out) {
	return get_date_from_daynr(daynr, &out[0], &out[1], &out[2]);
}
uint fd_maria_days_in_year(uint y) { return calc_days_in_year(y); }
