//! `cargo run -p secretmask --example expand < template > text`: turn a
//! `{{kind:n}}` template into look-alike secrets (see `secretmask::samples`).
use std::io::{Read, Write};

fn main() {
    let mut t = String::new();
    std::io::stdin()
        .read_to_string(&mut t)
        .expect("UTF-8 template on standard input");
    std::io::stdout()
        .write_all(secretmask::samples::expand(&t).as_bytes())
        .expect("write");
}
