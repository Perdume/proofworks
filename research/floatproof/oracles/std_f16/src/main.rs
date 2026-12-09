#![feature(f16)]
//! Every f16 bit pattern: std's `{}`, `{:?}`, `{:e}`, `{:E}` and a few
//! width/sign/precision variants against floatproof::types::F16, byte for byte.
use floatproof::types::F16;

fn main() {
    let (mut checked, mut bad) = (0u64, 0u64);
    for bits in 0..=u16::MAX {
        let n = f16::from_bits(bits);
        let o = F16(bits);
        let pairs = [
            (format!("{n}"), format!("{o}")),
            (format!("{n:?}"), format!("{o:?}")),
            (format!("{n:e}"), format!("{o:e}")),
            (format!("{n:E}"), format!("{o:E}")),
            (format!("{n:+}"), format!("{o:+}")),
            (format!("{n:>12}"), format!("{o:>12}")),
            (format!("{n:<+12?}"), format!("{o:<+12?}")),
            (format!("{n:012}"), format!("{o:012}")),
            (format!("{n:.3}"), format!("{o:.3}")),
            (format!("{n:.2e}"), format!("{o:.2e}")),
            (format!("{n:.1?}"), format!("{o:.1?}")),
        ];
        for (i, (a, b)) in pairs.iter().enumerate() {
            checked += 1;
            if a != b {
                bad += 1;
                if bad <= 20 {
                    println!("  DIFF bits={bits:#06x} style#{i}: std {a:?} floatproof {b:?}");
                }
            }
        }
    }
    println!("std f16 oracle: {checked} renderings of 65536 bit patterns, {bad} differences");
    if bad != 0 {
        std::process::exit(1);
    }
}
