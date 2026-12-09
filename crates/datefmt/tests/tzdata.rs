//! The built-in POSIX rules against the system tz database: every built-in
//! zone must give the same offset and abbreviation as its TZif file
//! every 15 minutes from 2024 to 2037. Run by `make verify-full` (ignored by
//! default: it needs /usr/share/zoneinfo and reflects the installed tzdata).

use datefmt::Zone;

#[test]
#[ignore]
fn builtin_matches_system_tzdata() {
    let dir = std::env::var("TZDIR").unwrap_or_else(|_| "/usr/share/zoneinfo".into());
    let ids = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/zones.txt")).unwrap();
    let (from, to) = (1_704_067_200i64, 2_145_916_800i64); // 2024-01-01 .. 2038-01-01
    let (mut zones, mut points) = (0, 0u64);
    for id in ids.lines().filter(|l| !l.is_empty()) {
        let Ok(b) = std::fs::read(format!("{dir}/{id}")) else { continue };
        let Ok(sys) = Zone::tzif(id, &b) else { continue };
        let Ok(ours) = Zone::builtin(id) else { continue };
        zones += 1;
        let mut t = from;
        while t < to {
            // Not the DST flag: Europe/Dublin's negative DST is encoded either
            // way depending on how the tzdata package was built; renderers
            // derive summer time from the offsets.
            let (a, b) = (ours.state_at(t), sys.state_at(t));
            assert_eq!((a.offset, &a.abbr), (b.offset, &b.abbr), "{id} at {t}");
            t += 900;
            points += 1;
        }
    }
    println!("tzdata: {zones} built-in zones match the system tz database at {points} instants");
    assert!(zones >= 40, "only {zones} zones found under {dir}");
}
