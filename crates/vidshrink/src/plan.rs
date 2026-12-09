//! Encoder settings for a size goal ("n MB 이하") or a quality step.
//!
//! Everything here is arithmetic on what [`crate::inspect`] reports, so the
//! page can re-plan on every click and the command line prints the same plan.

/// One megabyte as the page counts it: 1,000,000 bytes, so a "10 MB" result
/// also fits a site that means 10 × 1,048,576.
pub const MB: u64 = 1_000_000;
/// A size goal aims this far under the limit: encoder rate control drifts by
/// a percent or two (the browser gate measured ±1 % in Chromium).
pub const SIZE_MARGIN: f64 = 0.96;
/// Size goal with the resolution left to the plan: the largest step whose
/// bitrate gives at least this many bits per pixel per frame.
pub const AUTO_BPP: f64 = 0.045;
/// Below this many bits per pixel per frame H.264 turns to blocks: the plan
/// refuses and says how small the file can get.
pub const FLOOR_BPP: f64 = 0.012;
/// Resolution steps offered below the original, by the short side.
pub const STEPS: [u32; 3] = [1080, 720, 480];
/// Quality goal with the resolution left to the plan: at most this short side.
pub const QUALITY_AUTO_MAX: u32 = 1080;
/// Key frame at least this often (microseconds), so players can seek.
pub const KEYINT_US: u64 = 2_000_000;

/// What the user asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Goal {
    /// The whole file at most this many bytes.
    Size(u64),
    /// A quality step.
    Quality(Quality),
}

/// Quality steps, as bits per pixel per frame of H.264.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    /// 0.10 bpp: hard to tell from the phone's own file.
    High,
    /// 0.065 bpp: fine on a phone or laptop screen.
    Medium,
    /// 0.04 bpp: small, soft in busy scenes.
    Low,
}

impl Quality {
    /// Bits per pixel per frame.
    pub fn bpp(self) -> f64 {
        match self {
            Quality::High => 0.10,
            Quality::Medium => 0.065,
            Quality::Low => 0.04,
        }
    }
    /// `high`, `medium`, `low`.
    pub fn name(self) -> &'static str {
        match self {
            Quality::High => "high",
            Quality::Medium => "medium",
            Quality::Low => "low",
        }
    }
    /// From `high`, `medium`, `low`.
    pub fn parse(s: &str) -> Option<Quality> {
        match s {
            "high" => Some(Quality::High),
            "medium" => Some(Quality::Medium),
            "low" => Some(Quality::Low),
            _ => None,
        }
    }
}

/// The resolution asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Res {
    /// Let the plan choose (size goal: the largest step with enough bits;
    /// quality goal: at most 1080).
    Auto,
    /// Keep the original size.
    Original,
    /// This short side (1080, 720, 480), never above the original.
    Short(u32),
}

impl Res {
    /// From `auto`, `original` or a number.
    pub fn parse(s: &str) -> Option<Res> {
        match s {
            "auto" => Some(Res::Auto),
            "original" => Some(Res::Original),
            n => n.parse::<u32>().ok().filter(|&v| (16..=8192).contains(&v)).map(Res::Short),
        }
    }
}

/// The facts about the source video the plan needs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceFacts {
    /// Coded width of the video (before rotation).
    pub width: u32,
    /// Coded height of the video.
    pub height: u32,
    /// Average frames per second of the shown frames.
    pub fps: f64,
    /// Shown video duration in microseconds.
    pub duration_us: u64,
    /// Bytes of video samples.
    pub video_bytes: u64,
    /// Bytes of the audio track that would be copied.
    pub audio_bytes: u64,
    /// Number of audio samples (each costs index bytes).
    pub audio_samples: u64,
    /// Number of video frames.
    pub frames: u64,
    /// Size of the original file.
    pub file_size: u64,
}

/// Is the plan worth running?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Encode with these settings.
    Ok,
    /// The original already fits the size goal: nothing to do.
    AlreadySmall,
    /// The goal is below what the video can get to at this resolution
    /// without falling apart; `min_bytes` is the smallest sensible goal.
    TooSmall {
        /// Smallest goal (bytes) worth trying at the planned resolution.
        min_bytes: u64,
    },
    /// The quality step would barely shrink the file (estimate ≥ 90 % of it).
    LowGain,
}

impl Verdict {
    /// `ok`, `already_small`, `too_small`, `low_gain`.
    pub fn code(self) -> &'static str {
        match self {
            Verdict::Ok => "ok",
            Verdict::AlreadySmall => "already_small",
            Verdict::TooSmall { .. } => "too_small",
            Verdict::LowGain => "low_gain",
        }
    }
}

/// Settings for one encode.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// Encoded width (even), in the stored orientation.
    pub width: u32,
    /// Encoded height (even).
    pub height: u32,
    /// Short side of the encoded picture.
    pub short: u32,
    /// Target video bitrate, bits per second.
    pub bitrate: u64,
    /// The bitrate was held down to just under the original video's.
    pub capped: bool,
    /// Key frame interval in microseconds.
    pub keyint_us: u64,
    /// H.264 codec strings to try, best first (High, Main, Baseline at the
    /// level the size and rate need).
    pub codecs: Vec<String>,
    /// Expected size of the result in bytes.
    pub estimate: u64,
    /// Container bytes the estimate allows for (index and headers).
    pub overhead: u64,
    /// Short sides the user can pick: the original first, then the steps below it.
    pub steps: Vec<u32>,
    /// Whether and why not to run it.
    pub verdict: Verdict,
}

/// Bytes of `ftyp`, `moov` and `mdat` header the muxer writes, from above:
/// fixed boxes, then per video frame a size, a time and a composition entry,
/// per audio sample a size, per chunk (about one a second per track) an offset
/// and a chunk-map entry.
pub fn overhead(frames: u64, audio_samples: u64, duration_us: u64) -> u64 {
    let chunks = 2 * (duration_us / 1_000_000 + 2);
    2048u64
        .saturating_add(frames.saturating_mul(20))
        .saturating_add(audio_samples.saturating_mul(4))
        .saturating_add(chunks.saturating_mul(16))
}

fn even(x: f64) -> u32 {
    let v = (x / 2.0).round() * 2.0;
    if v < 2.0 { 2 } else { v as u32 }
}

/// The encoded size for short side `short` (never larger than the source).
pub fn dims(width: u32, height: u32, short: u32) -> (u32, u32) {
    let s = width.min(height);
    if short >= s || s == 0 {
        return (even(width as f64), even(height as f64));
    }
    let k = short as f64 / s as f64;
    if width <= height {
        (even(short as f64), even(height as f64 * k))
    } else {
        (even(width as f64 * k), even(short as f64))
    }
}

/// Short sides on offer: the original's, then each step below it.
pub fn steps(width: u32, height: u32) -> Vec<u32> {
    let s = width.min(height);
    let mut v = vec![s];
    v.extend(STEPS.iter().copied().filter(|&x| x < s));
    v
}

// (level_idc, max frame size in macroblocks, max macroblocks per second, max
// bitrate in kbit/s for Baseline and Main; High allows 1.25 times that).
const LEVELS: [(u8, u64, u64, u64); 12] = [
    (30, 1620, 40_500, 10_000),
    (31, 3600, 108_000, 14_000),
    (32, 5120, 216_000, 20_000),
    (40, 8192, 245_760, 20_000),
    (41, 8192, 245_760, 50_000),
    (42, 8704, 522_240, 50_000),
    (50, 22_080, 589_824, 135_000),
    (51, 36_864, 983_040, 240_000),
    (52, 36_864, 2_073_600, 240_000),
    (60, 139_264, 4_177_920, 240_000),
    (61, 139_264, 8_355_840, 480_000),
    (62, 139_264, 16_711_680, 800_000),
];

/// The lowest H.264 level (`level_idc`) for this size, rate and bitrate.
pub fn level(width: u32, height: u32, fps: f64, bitrate: u64) -> u8 {
    let fs = (width as u64).div_ceil(16) * (height as u64).div_ceil(16);
    let mbps = fs * fps.ceil().max(1.0) as u64;
    LEVELS
        .iter()
        .find(|&&(_, maxfs, maxmbps, maxbr)| fs <= maxfs && mbps <= maxmbps && bitrate <= maxbr * 1000)
        .map_or(62, |l| l.0)
}

/// WebCodecs codec strings for H.264 at `level`: High, Main, Baseline.
pub fn codecs(level: u8) -> Vec<String> {
    ["6400", "4d00", "4200"].iter().map(|p| format!("avc1.{p}{level:02x}")).collect()
}

fn clamp_fps(f: f64) -> f64 {
    if f.is_finite() && f > 0.0 { f.clamp(1.0, 240.0) } else { 30.0 }
}

/// Plan one encode. `scale` multiplies the bitrate (1.0; a retry after an
/// oversized result passes how much smaller it has to be).
pub fn plan(src: &SourceFacts, goal: Goal, res: Res, mute: bool, scale: f64) -> Plan {
    let fps = clamp_fps(src.fps);
    let dur_s = (src.duration_us.max(1) as f64) / 1e6;
    let audio = if mute { 0 } else { src.audio_bytes };
    let audio_samples = if mute { 0 } else { src.audio_samples };
    let over = overhead(src.frames, audio_samples, src.duration_us);
    let steps = steps(src.width, src.height);
    let smallest = *steps.last().unwrap_or(&src.width.min(src.height));
    let orig_rate = src.video_bytes as f64 * 8.0 / dur_s;
    let scale = if scale.is_finite() && scale > 0.0 { scale.min(1.0) } else { 1.0 };
    let pixels = |short: u32| {
        let (w, h) = dims(src.width, src.height, short);
        w as f64 * h as f64 * fps
    };
    let pick_short = |r: Res, quality: bool, rate: f64| -> u32 {
        match r {
            Res::Original => steps[0],
            Res::Short(s) => s.min(steps[0]),
            Res::Auto if quality => steps.iter().copied().find(|&s| s <= QUALITY_AUTO_MAX).unwrap_or(smallest),
            Res::Auto => steps.iter().copied().find(|&s| rate / pixels(s) >= AUTO_BPP).unwrap_or(smallest),
        }
    };
    let (short, mut rate, verdict) = match goal {
        Goal::Size(target) => {
            let limit = target as f64 * SIZE_MARGIN;
            let budget = limit - audio as f64 - over as f64;
            let rate = (budget.max(0.0) * 8.0 / dur_s) * scale;
            let short = pick_short(res, false, rate);
            let floor = FLOOR_BPP * pixels(short);
            let verdict = if src.file_size <= target {
                Verdict::AlreadySmall
            } else if rate < floor {
                let min = (audio as f64 + over as f64 + floor * dur_s / 8.0) / SIZE_MARGIN;
                Verdict::TooSmall { min_bytes: min.ceil() as u64 }
            } else {
                Verdict::Ok
            };
            (short, rate.max(floor), verdict)
        }
        Goal::Quality(q) => {
            let short = pick_short(res, true, 0.0);
            (short, q.bpp() * pixels(short) * scale, Verdict::Ok)
        }
    };
    let cap = orig_rate * 0.95;
    let capped = rate > cap && cap > 0.0;
    if capped {
        rate = cap;
    }
    let bitrate = (rate.round() as u64).max(50_000);
    let (width, height) = dims(src.width, src.height, short);
    let estimate = (bitrate as f64 * dur_s / 8.0).round() as u64 + audio + over;
    let verdict = match verdict {
        Verdict::Ok if matches!(goal, Goal::Quality(_)) && estimate as f64 >= 0.9 * src.file_size as f64 => {
            Verdict::LowGain
        }
        v => v,
    };
    Plan {
        width,
        height,
        short: width.min(height),
        bitrate,
        capped,
        keyint_us: KEYINT_US,
        codecs: codecs(level(width, height, fps, bitrate)),
        estimate,
        overhead: over,
        steps,
        verdict,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phone(file_mb: u64) -> SourceFacts {
        SourceFacts {
            width: 1920,
            height: 1080,
            fps: 30.0,
            duration_us: 30_000_000,
            video_bytes: file_mb * MB - 480_000,
            audio_bytes: 480_000,
            audio_samples: 1407,
            frames: 900,
            file_size: file_mb * MB,
        }
    }

    #[test]
    fn dims_keep_aspect_and_orientation() {
        assert_eq!(dims(1920, 1080, 720), (1280, 720));
        assert_eq!(dims(1080, 1920, 720), (720, 1280));
        assert_eq!(dims(1440, 1080, 720), (960, 720));
        assert_eq!(dims(1920, 1080, 1080), (1920, 1080));
        assert_eq!(dims(1920, 1080, 2160), (1920, 1080));
        assert_eq!(dims(853, 480, 480), (854, 480)); // odd source width made even
        assert_eq!(dims(3840, 2160, 480), (854, 480));
        assert_eq!(steps(1920, 1080), vec![1080, 720, 480]);
        assert_eq!(steps(3840, 2160), vec![2160, 1080, 720, 480]);
        assert_eq!(steps(640, 360), vec![360]);
    }

    #[test]
    fn levels() {
        assert_eq!(level(1280, 720, 30.0, 2_000_000), 31);
        assert_eq!(level(1920, 1080, 30.0, 4_000_000), 40);
        assert_eq!(level(1920, 1080, 60.0, 8_000_000), 42);
        assert_eq!(level(3840, 2160, 30.0, 20_000_000), 51);
        assert_eq!(level(854, 480, 30.0, 800_000), 31); // 48,600 macroblocks/s > 40,500
        assert_eq!(level(720, 480, 30.0, 800_000), 30);
        assert_eq!(codecs(40), vec!["avc1.640028", "avc1.4d0028", "avc1.420028"]);
    }

    #[test]
    fn size_goal_picks_resolution_and_budget() {
        let p = plan(&phone(50), Goal::Size(10 * MB), Res::Auto, false, 1.0);
        assert_eq!(p.verdict, Verdict::Ok);
        assert_eq!((p.width, p.height), (1280, 720)); // 1080p would get 0.04 bpp
        let budget = 10.0 * MB as f64 * SIZE_MARGIN - 480_000.0 - p.overhead as f64;
        assert!((p.bitrate as f64 - budget * 8.0 / 30.0).abs() < 2.0);
        assert!(p.estimate <= 10 * MB * 97 / 100, "{}", p.estimate);
        assert_eq!(p.codecs[0], "avc1.64001f");
        // a looser goal keeps 1080p
        assert_eq!(plan(&phone(50), Goal::Size(25 * MB), Res::Auto, false, 1.0).height, 1080);
        // removing the sound gives the video its bytes
        let m = plan(&phone(50), Goal::Size(10 * MB), Res::Auto, true, 1.0);
        assert!(m.bitrate > p.bitrate + 480_000 * 8 / 30 - 10);
        // a retry asks for less
        let r = plan(&phone(50), Goal::Size(10 * MB), Res::Auto, false, 0.9);
        assert!((r.bitrate as f64 / p.bitrate as f64 - 0.9).abs() < 1e-3);
    }

    #[test]
    fn size_goal_verdicts() {
        assert_eq!(plan(&phone(8), Goal::Size(10 * MB), Res::Auto, false, 1.0).verdict, Verdict::AlreadySmall);
        let p = plan(&phone(50), Goal::Size(MB / 2), Res::Auto, false, 1.0);
        let Verdict::TooSmall { min_bytes } = p.verdict else { panic!("{:?}", p.verdict) };
        assert_eq!(p.height, 480);
        // the suggested minimum itself plans fine at 480p
        let q = plan(&phone(50), Goal::Size(min_bytes), Res::Auto, false, 1.0);
        assert_eq!(q.verdict, Verdict::Ok, "{min_bytes}");
        // asking for 1080p at a small size is refused with a larger minimum
        let f = plan(&phone(50), Goal::Size(3 * MB), Res::Short(1080), false, 1.0);
        assert!(matches!(f.verdict, Verdict::TooSmall { min_bytes } if min_bytes > 3 * MB));
    }

    #[test]
    fn quality_goal() {
        let p = plan(&phone(60), Goal::Quality(Quality::Medium), Res::Auto, false, 1.0);
        assert_eq!((p.width, p.height), (1920, 1080));
        assert_eq!(p.bitrate, (0.065f64 * 1920.0 * 1080.0 * 30.0).round() as u64);
        assert_eq!(p.verdict, Verdict::Ok);
        // 4K is brought to 1080p unless asked
        let mut k = phone(200);
        (k.width, k.height) = (3840, 2160);
        assert_eq!(plan(&k, Goal::Quality(Quality::High), Res::Auto, false, 1.0).height, 1080);
        assert_eq!(plan(&k, Goal::Quality(Quality::High), Res::Original, false, 1.0).height, 2160);
        // never above the original's bitrate; a lean original barely shrinks
        let lean = phone(5);
        let p = plan(&lean, Goal::Quality(Quality::High), Res::Original, false, 1.0);
        assert!(p.capped && p.verdict == Verdict::LowGain);
    }

    #[test]
    fn hostile_numbers_do_not_panic() {
        let z = SourceFacts {
            width: 0,
            height: 0,
            fps: f64::NAN,
            duration_us: 0,
            video_bytes: 0,
            audio_bytes: u64::MAX / 4,
            audio_samples: u64::MAX / 64,
            frames: u64::MAX / 64,
            file_size: 0,
        };
        for g in [Goal::Size(0), Goal::Size(u64::MAX), Goal::Quality(Quality::Low)] {
            for r in [Res::Auto, Res::Original, Res::Short(480)] {
                let p = plan(&z, g, r, false, f64::INFINITY);
                assert!(p.width >= 2 && p.height >= 2 && p.bitrate >= 50_000);
            }
        }
    }
}
