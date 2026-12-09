//! Check digits and dates against an independent Python implementation
//! (research/kpii/checkdigits.py; `make verify-full` re-derives the file).
#[test]
fn checkdigits() {
    let mut n = 0;
    for l in include_str!("data/checkdigits.tsv").lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = l.split('\t').collect();
        let d: Vec<u8> = f[1].bytes().map(|c| c - b'0').collect();
        let want = f[2] == "1";
        let got = match f[0] {
            "rrn" | "frn" => kpii::rrn_check_ok(d.as_slice().try_into().unwrap(), f[0] == "frn"),
            "luhn16" | "luhn15" => kpii::luhn_ok(&d),
            "ean13" => kpii::ean13_ok(&d),
            "bizno" => kpii::bizno_ok(&d),
            "date" => {
                let v = |a: usize, b: usize| f[1][a..b].parse::<u32>().unwrap();
                kpii::valid_date(v(0, 4), v(4, 6), v(6, 8))
            }
            a => panic!("unknown {a}"),
        };
        assert_eq!(got, want, "{l}");
        n += 1;
    }
    println!("oracle: {n} check digits and dates agree with the Python reference");
}
