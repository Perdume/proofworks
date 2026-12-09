//! The parsed form shared by every dialect, and day-of-month / day-of-week
//! evaluation.

use alloc::string::String;

use crate::civil::{Civil, days_from_civil, days_in_month, weekday};

/// A cron dialect: whose rules decide what an expression means.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Dialect {
    /// cronie (Vixie cron 4 lineage; the `crond` of Fedora, RHEL, Arch,
    /// openSUSE). Reference: cronie `src/entry.c` and `src/cron.c`.
    Cronie,
    /// Kubernetes CronJob `.spec.schedule`: robfig/cron v3.0.1
    /// `ParseStandard` and `SpecSchedule.Next`.
    K8s,
    /// Quartz Scheduler 2.5.2 `CronExpression` (seconds field first,
    /// Sunday = 1).
    Quartz,
    /// GitHub Actions `on.schedule` (documented rules; no public oracle).
    Github,
    /// AWS EventBridge `cron()` (documented rules; no public oracle).
    Aws,
}

impl Dialect {
    pub const ALL: [Dialect; 5] = [Dialect::Cronie, Dialect::K8s, Dialect::Quartz, Dialect::Github, Dialect::Aws];

    pub const fn name(self) -> &'static str {
        match self {
            Dialect::Cronie => "cronie",
            Dialect::K8s => "k8s",
            Dialect::Quartz => "quartz",
            Dialect::Github => "github",
            Dialect::Aws => "aws",
        }
    }

    pub fn from_name(s: &str) -> Option<Dialect> {
        Some(match s.to_ascii_lowercase().as_str() {
            "cronie" | "vixie" | "crontab" | "cron" => Dialect::Cronie,
            "k8s" | "kubernetes" | "robfig" | "cronjob" => Dialect::K8s,
            "quartz" => Dialect::Quartz,
            "github" | "gha" | "github-actions" | "actions" => Dialect::Github,
            "aws" | "eventbridge" | "aws-eventbridge" => Dialect::Aws,
            _ => return None,
        })
    }

    /// Where the dialect's behaviour comes from.
    pub const fn source(self) -> &'static str {
        match self {
            Dialect::Cronie => "cronie master 57c2913 (entry.c, cron.c), checked against a harness built from that source",
            Dialect::K8s => "robfig/cron v3.0.1 ParseStandard + SpecSchedule.Next (used by the Kubernetes CronJob controller), checked against the library",
            Dialect::Quartz => "Quartz 2.5.2 org.quartz.CronExpression, checked against the library",
            Dialect::Github => "docs.github.com 'Events that trigger workflows: schedule' (no public implementation)",
            Dialect::Aws => "docs.aws.amazon.com EventBridge Scheduler 'Schedule types' (no public implementation)",
        }
    }

    /// True if expressions carry a seconds field.
    pub const fn has_seconds(self) -> bool {
        matches!(self, Dialect::Quartz)
    }
}

impl core::fmt::Display for Dialect {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.name())
    }
}

/// How the day-of-month and day-of-week fields combine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DayRule {
    /// A day matches if either field matches (both fields restricted).
    Or,
    /// A day matches only if both fields match.
    And,
    /// Day-of-week is `?`: only day-of-month counts (Quartz, AWS).
    DomOnly,
    /// Day-of-month is `?`: only day-of-week counts (Quartz, AWS).
    DowOnly,
}

pub(crate) const MIN_STAR: u8 = 1;
pub(crate) const HR_STAR: u8 = 2;
pub(crate) const DOM_STAR: u8 = 4;
pub(crate) const DOW_STAR: u8 = 8;

/// First year a year field can name and the size of the year bitset.
pub(crate) const YEAR0: i64 = 1970;
pub(crate) const YEARS: usize = 256; // 1970..=2225

/// A parsed cron expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schedule {
    pub(crate) dialect: Dialect,
    pub(crate) sec: u64,
    pub(crate) min: u64,
    pub(crate) hour: u32,
    /// Bits 1..=31.
    pub(crate) dom: u32,
    /// Bits 1..=12.
    pub(crate) mon: u16,
    /// Bits 0..=6, Sunday = 0.
    pub(crate) dow: u8,
    pub(crate) rule: DayRule,
    /// Quartz/AWS `L-k`: bit k set means "k days before the last day".
    pub(crate) dom_last: u32,
    /// Quartz/AWS `dW`: nearest weekday to day d (bit d).
    pub(crate) dom_near: u32,
    /// Quartz `L-kW`: nearest weekday to the k-th day before the last.
    pub(crate) dom_near_last: u32,
    /// Quartz/AWS `dL`: the last such weekday of the month.
    pub(crate) dow_last: bool,
    /// Quartz/AWS `d#n`: the n-th such weekday of the month (0 = unused).
    pub(crate) dow_nth: u8,
    /// Year field (Quartz, AWS); `None` = every year.
    pub(crate) years: Option<[u64; YEARS / 64]>,
    /// cronie's MIN_STAR/HR_STAR/DOM_STAR/DOW_STAR flags (first character
    /// of the field is `*`), robfig's star bits for DOM/DOW.
    pub(crate) stars: u8,
    /// `CRON_TZ=`/`TZ=` prefix (robfig only).
    pub(crate) tz: Option<String>,
}

impl Schedule {
    pub(crate) fn empty(dialect: Dialect) -> Schedule {
        Schedule {
            dialect,
            sec: 1,
            min: 0,
            hour: 0,
            dom: 0,
            mon: 0,
            dow: 0,
            rule: DayRule::Or,
            dom_last: 0,
            dom_near: 0,
            dom_near_last: 0,
            dow_last: false,
            dow_nth: 0,
            years: None,
            stars: 0,
            tz: None,
        }
    }

    pub fn dialect(&self) -> Dialect {
        self.dialect
    }

    /// Time zone named by a `CRON_TZ=`/`TZ=` prefix, if any.
    pub fn tz(&self) -> Option<&str> {
        self.tz.as_deref()
    }

    pub fn seconds(&self) -> u64 {
        self.sec
    }
    pub fn minutes(&self) -> u64 {
        self.min
    }
    pub fn hours(&self) -> u32 {
        self.hour
    }
    pub fn days_of_month(&self) -> u32 {
        self.dom
    }
    pub fn months(&self) -> u16 {
        self.mon
    }
    /// Day-of-week bits, Sunday = bit 0, whatever the dialect's numbering.
    pub fn days_of_week(&self) -> u8 {
        self.dow
    }
    pub fn day_rule(&self) -> DayRule {
        self.rule
    }

    /// cronie treats a job as "wildcard" for clock changes when its minute
    /// or hour field starts with `*` (cron.c `find_jobs`).
    pub fn is_wildcard_job(&self) -> bool {
        self.stars & (MIN_STAR | HR_STAR) != 0
    }

    pub(crate) fn year_ok(&self, y: i64) -> bool {
        match &self.years {
            None => true,
            Some(b) => {
                let k = y - YEAR0;
                (0..YEARS as i64).contains(&k) && b[k as usize / 64] >> (k % 64) & 1 == 1
            }
        }
    }

    /// Bit d (1..=31) set when day d of the month matches the day fields.
    pub fn day_mask(&self, y: i64, m: u32) -> u32 {
        let n = days_in_month(y, m);
        let full = ((1u64 << (n + 1)) - 2) as u32;
        let wd1 = weekday(days_from_civil(y, m, 1));
        let dow_days = |bits: u8| -> u32 {
            let mut out = 0u32;
            for w in 0..7 {
                if bits >> w & 1 == 1 {
                    let mut d = 1 + (w + 7 - wd1) % 7;
                    while d <= n {
                        out |= 1 << d;
                        d += 7;
                    }
                }
            }
            out
        };
        match self.rule {
            DayRule::Or => (self.dom & full) | dow_days(self.dow),
            DayRule::And => self.dom & full & dow_days(self.dow),
            DayRule::DomOnly => {
                let mut out = self.dom & full;
                let wd = |d: u32| (wd1 + d - 1) % 7;
                let nearest = |d: u32| -> u32 {
                    match wd(d) {
                        6 if d == 1 => 3,
                        6 => d - 1,
                        0 if d == n => d - 2,
                        0 => d + 1,
                        _ => d,
                    }
                };
                for k in 0..31 {
                    if self.dom_last >> k & 1 == 1 && n > k {
                        out |= 1 << (n - k);
                    }
                    if self.dom_near_last >> k & 1 == 1 && n > k {
                        out |= 1 << nearest(n - k);
                    }
                }
                for d in 1..=n {
                    if self.dom_near >> d & 1 == 1 {
                        out |= 1 << nearest(d);
                    }
                }
                out
            }
            DayRule::DowOnly => {
                let plain = dow_days(self.dow);
                if self.dow_nth > 0 {
                    let mut out = 0;
                    for d in 1..=n {
                        if plain >> d & 1 == 1 && (d - 1) / 7 + 1 == self.dow_nth as u32 {
                            out |= 1 << d;
                        }
                    }
                    out
                } else if self.dow_last {
                    let mut out = 0;
                    for d in 1..=n {
                        if plain >> d & 1 == 1 && d + 7 > n {
                            out |= 1 << d;
                        }
                    }
                    out
                } else {
                    plain
                }
            }
        }
    }

    /// Days of month `m` chosen by `W` entries (Quartz/AWS "nearest
    /// weekday"): `(targets, moved)`, where `moved` keeps only the days a `W`
    /// entry moved off its nominal day (e.g. `15W` when the 15th is a Sunday
    /// gives the 16th). Quartz 2.5.2 mishandles these days (FINDINGS.md F5).
    pub fn w_days(&self, y: i64, m: u32) -> (u32, u32) {
        if self.rule != DayRule::DomOnly {
            return (0, 0);
        }
        let n = days_in_month(y, m);
        let wd1 = weekday(days_from_civil(y, m, 1));
        let nearest = |d: u32| -> u32 {
            match (wd1 + d - 1) % 7 {
                6 if d == 1 => 3,
                6 => d - 1,
                0 if d == n => d - 2,
                0 => d + 1,
                _ => d,
            }
        };
        let (mut all, mut moved) = (0, 0);
        let mut add = |d: u32| {
            all |= 1 << nearest(d);
            if nearest(d) != d {
                moved |= 1 << nearest(d);
            }
        };
        for d in 1..=n {
            if self.dom_near >> d & 1 == 1 {
                add(d);
            }
        }
        for k in 0..31 {
            if self.dom_near_last >> k & 1 == 1 && n > k {
                add(n - k);
            }
        }
        (all, moved)
    }

    /// Does this wall-clock time match (seconds included)?
    pub fn matches(&self, c: &Civil) -> bool {
        self.year_ok(c.year)
            && self.mon >> c.month & 1 == 1
            && self.day_mask(c.year, c.month) >> c.day & 1 == 1
            && self.hour >> c.hour & 1 == 1
            && self.min >> c.minute & 1 == 1
            && self.sec >> c.second & 1 == 1
    }
}
