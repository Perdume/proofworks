// Minimal surroundings for the DuckDB excerpt (upstream/duckdb/excerpt.cpp): the
// value types, the class declarations and the helpers the excerpt calls, written
// from DuckDB 2.0.1's headers (date.hpp, datetime.hpp, timestamp.hpp,
// timestamp_base.hpp, interval.hpp, numeric_utils.hpp, assert.hpp). Release build:
// NDEBUG, so D_ASSERT is a no-op and UnsafeNumericCast is a static_cast. -O3.
#include <cassert>
#include <cstdint>
#include <limits>
#include <stdexcept>

namespace duckdb {

template <class T> struct NumericLimits {
	static constexpr T Maximum() { return std::numeric_limits<T>::max(); }
};
template <class TO, class FROM> TO UnsafeNumericCast(FROM in) { return static_cast<TO>(in); }
#define D_ASSERT assert
#define DUCKDB_UNLIKELY(...) __builtin_expect((__VA_ARGS__), 0)

struct TryMultiplyOperator {
	template <class TA, class TB, class TR> static bool Operation(TA left, TB right, TR &result) {
		return !__builtin_mul_overflow(left, right, &result);
	}
};
struct TryAddOperator {
	template <class TA, class TB, class TR> static bool Operation(TA left, TB right, TR &result) {
		return !__builtin_add_overflow(left, right, &result);
	}
};
struct ConversionException : std::runtime_error {
	explicit ConversionException(const char *msg) : std::runtime_error(msg) {}
};

struct Interval {
	static constexpr const int32_t SECS_PER_MINUTE = 60;
	static constexpr const int32_t MINS_PER_HOUR = 60;
	static constexpr const int64_t MICROS_PER_MSEC = 1000;
	static constexpr const int64_t MICROS_PER_SEC = 1000000;
	static constexpr const int64_t MICROS_PER_MINUTE = MICROS_PER_SEC * SECS_PER_MINUTE;
	static constexpr const int64_t MICROS_PER_HOUR = MICROS_PER_MINUTE * MINS_PER_HOUR;
	static constexpr const int64_t MICROS_PER_DAY = MICROS_PER_HOUR * 24;
};

struct date_t {
	int32_t days;
	date_t() = default;
	explicit inline constexpr date_t(int32_t days_p) : days(days_p) {}
	bool operator==(const date_t &r) const { return days == r.days; }
	bool operator!=(const date_t &r) const { return days != r.days; }
	static inline date_t infinity() { return date_t(NumericLimits<int32_t>::Maximum()); }
	static inline date_t ninfinity() { return date_t(-NumericLimits<int32_t>::Maximum()); }
	inline bool IsFinite() const { return *this != infinity() && *this != ninfinity(); }
};
struct dtime_t {
	int64_t value;
	dtime_t() = default;
	explicit inline constexpr dtime_t(int64_t micros_p) : value(micros_p) {}
};
struct timestamp_t {
	int64_t value;
	timestamp_t() = default;
	explicit inline constexpr timestamp_t(int64_t v) : value(v) {}
	bool operator==(const timestamp_t &r) const { return value == r.value; }
	bool operator!=(const timestamp_t &r) const { return value != r.value; }
	static constexpr timestamp_t infinity() { return timestamp_t(NumericLimits<int64_t>::Maximum()); }
	static constexpr timestamp_t ninfinity() { return timestamp_t(-NumericLimits<int64_t>::Maximum()); }
	inline bool IsFinite() const { return *this != infinity() && *this != ninfinity(); }
};

class Date {
public:
	static const int32_t NORMAL_DAYS[13];
	static const int32_t CUMULATIVE_DAYS[13];
	static const int32_t LEAP_DAYS[13];
	static const int32_t CUMULATIVE_LEAP_DAYS[13];
	static const int32_t CUMULATIVE_YEAR_DAYS[401];
	static const int8_t MONTH_PER_DAY_OF_YEAR[365];
	static const int8_t LEAP_MONTH_PER_DAY_OF_YEAR[366];
	constexpr static const int32_t DATE_MIN_YEAR = -5877641;
	constexpr static const int32_t DATE_MIN_MONTH = 6;
	constexpr static const int32_t DATE_MIN_DAY = 25;
	constexpr static const int32_t DATE_MAX_YEAR = 5881580;
	constexpr static const int32_t DATE_MAX_MONTH = 7;
	constexpr static const int32_t DATE_MAX_DAY = 10;
	constexpr static const int32_t EPOCH_YEAR = 1970;
	constexpr static const int32_t YEAR_INTERVAL = 400;
	constexpr static const int32_t DAYS_PER_YEAR_INTERVAL = 146097;
	static void ExtractYearOffset(int32_t &n, int32_t &year, int32_t &year_offset);
	static void Convert(date_t date, int32_t &out_year, int32_t &out_month, int32_t &out_day);
	static bool TryFromDate(int32_t year, int32_t month, int32_t day, date_t &result);
	static bool IsLeapYear(int32_t year);
	static bool IsValid(int32_t year, int32_t month, int32_t day);
};
class Time {
public:
	static dtime_t FromTime(int32_t hour, int32_t minute, int32_t second, int32_t microseconds = 0);
	static void Convert(dtime_t time, int32_t &out_hour, int32_t &out_min, int32_t &out_sec, int32_t &out_micros);
};
class Timestamp {
public:
	static date_t GetDate(timestamp_t timestamp);
	static dtime_t GetTime(timestamp_t timestamp);
	static bool TryCombineUnits(int64_t whole, int64_t part, int64_t unit, int64_t &result);
	static bool TryFromDatetime(date_t date, dtime_t time, timestamp_t &result);
	static void Convert(timestamp_t date, date_t &out_date, dtime_t &out_time);
};

#include "../upstream/duckdb/excerpt.cpp"

} // namespace duckdb

using namespace duckdb;

extern "C" {
void fd_duck_convert(int32_t days, int32_t *out) { Date::Convert(date_t(days), out[0], out[1], out[2]); }
int fd_duck_try_from_date(int32_t y, int32_t m, int32_t d, int32_t *days) {
	date_t r(0);
	bool ok = Date::TryFromDate(y, m, d, r);
	*days = r.days;
	return ok;
}
int fd_duck_is_valid(int32_t y, int32_t m, int32_t d) { return Date::IsValid(y, m, d); }
void fd_duck_time_convert(int64_t micros, int32_t *out) {
	Time::Convert(dtime_t(micros), out[0], out[1], out[2], out[3]);
}
int64_t fd_duck_from_time(int32_t h, int32_t m, int32_t s, int32_t us) { return Time::FromTime(h, m, s, us).value; }
// Timestamp::Convert; returns 1 when it throws (GetTime on an infinite timestamp).
int fd_duck_timestamp_convert(int64_t ts, int32_t *days, int64_t *micros) {
	try {
		date_t d(0);
		dtime_t t(0);
		Timestamp::Convert(timestamp_t(ts), d, t);
		*days = d.days;
		*micros = t.value;
		return 0;
	} catch (const ConversionException &) {
		return 1;
	}
}
int fd_duck_try_from_datetime(int32_t days, int64_t micros, int64_t *ts) {
	timestamp_t r(0);
	bool ok = Timestamp::TryFromDatetime(date_t(days), dtime_t(micros), r);
	*ts = r.value;
	return ok;
}
}
