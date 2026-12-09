//! Weekdays against plain day counting from 1900-01-01 (a Monday).
use gongmun::weekday;

fn days_in_month(y: i64, m: u32) -> u32 {
    match m {
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

#[test]
fn weekdays_1900_to_2100() {
    let mut wd = 1usize; // 1900-01-01 = 월요일
    let mut n = 0;
    for y in 1900..=2100i64 {
        for m in 1..=12u32 {
            for d in 1..=days_in_month(y, m) {
                assert_eq!(weekday(y, m, d), wd, "{y}-{m}-{d}");
                wd = (wd + 1) % 7;
                n += 1;
            }
        }
    }
    assert_eq!(weekday(2026, 12, 9), 3); // 수요일
    println!("weekday: {n} days from 1900-01-01 to 2100-12-31 agree with day counting");
}
