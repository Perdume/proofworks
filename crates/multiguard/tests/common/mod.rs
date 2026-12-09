#![allow(dead_code)]
pub mod cases;
pub mod view;

/// The real producer corpus: (producer:form, content type, body).
pub fn real() -> Vec<(String, Vec<u8>, Vec<u8>)> {
    include_str!("../../corpus/real/producers.tsv")
        .lines()
        .map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            (format!("{}:{}", c[0], c[1]), unhex(c[2]), unhex(c[3]))
        })
        .collect()
}

pub fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

/// Record letter of each target (research/multiguard/record.py).
pub fn letter(t: multiguard::Target) -> char {
    use multiguard::Target::*;
    match t {
        GoReader => 'g',
        GoForm => 'G',
        Starlette => 's',
        Werkzeug => 'w',
        Django => 'd',
        Busboy => 'b',
        Formidable => 'f',
        Undici => 'u',
        Multer => 'm',
        Rack => 'r',
        Php => 'p',
    }
}

/// One record entry: the case id and each target's view digest ("E" = refused).
pub struct Entry {
    pub set: char,
    pub index: usize,
    pub id: String,
    pub digests: [String; 11],
}

impl Entry {
    pub fn get(&self, t: multiguard::Target) -> &str {
        &self.digests[t as usize]
    }
    /// The parsers do not all read the body the same way.
    pub fn split(&self) -> bool {
        use multiguard::Target;
        let errs = Target::ALL.iter().filter(|t| self.get(**t) == "E").count();
        if errs > 0 && errs < 11 {
            return true;
        }
        let distinct = |ordered: bool| {
            let mut v: Vec<&str> = Target::ALL.iter().filter(|t| t.ordered() == ordered).map(|t| self.get(*t)).collect();
            v.sort();
            v.dedup();
            v.len()
        };
        distinct(true) > 1 || distinct(false) > 1
    }
}

pub fn record() -> Vec<Entry> {
    let mut out = Vec::new();
    let (mut set, mut index) = ('?', 0usize);
    for line in include_str!("../data/oracle-record.tsv").lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if let Some(h) = line.strip_prefix('@') {
            let mut f = h.split(' ');
            set = f.next().unwrap().chars().next().unwrap();
            index = f.next().unwrap().parse().unwrap();
            continue;
        }
        let (id, groups) = line.split_once('\t').unwrap();
        let mut digests: [String; 11] = Default::default();
        for g in groups.split(' ') {
            let (d, who) = g.split_once('=').unwrap();
            for c in who.chars() {
                let t = multiguard::Target::ALL.iter().find(|t| letter(**t) == c).unwrap();
                digests[*t as usize] = d.to_string();
            }
        }
        out.push(Entry { set, index, id: id.to_string(), digests });
        index += 1;
    }
    out
}
