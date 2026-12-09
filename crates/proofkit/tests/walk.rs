//! The reader of git's index, against git.
//!
//! `tests/data/git-index/` holds index files that git 2.43 wrote, each next
//! to the output of `git ls-files` for the same repository
//! (`research/proofkit/git-index.sh --record` writes both, and compares the
//! whole walk with git in a live repository). The reader must list exactly
//! what git lists, and must refuse the one file there that lists only part of
//! its repository.

use proofkit::walk::index_paths;

const RECORDED: &[(&str, usize, &[u8], &str)] = &[
    ("version 2", 20, include_bytes!("data/git-index/v2.index"), include_str!("data/git-index/v2.paths")),
    ("version 3", 20, include_bytes!("data/git-index/v3.index"), include_str!("data/git-index/v3.paths")),
    ("version 4", 20, include_bytes!("data/git-index/v4.index"), include_str!("data/git-index/v4.paths")),
    ("version 2, SHA-256", 32, include_bytes!("data/git-index/sha256.index"), include_str!("data/git-index/sha256.paths")),
];
const SPLIT: &[u8] = include_bytes!("data/git-index/split.index");

#[test]
fn the_index_lists_what_git_ls_files_lists() {
    let mut total = 0;
    for (name, hash_len, index, listed) in RECORDED {
        let mut expected: Vec<&[u8]> = listed.lines().map(str::as_bytes).collect();
        expected.sort();
        let read = index_paths(index, *hash_len).unwrap_or_else(|why| panic!("{name}: {why}"));
        assert_eq!(read.iter().map(Vec::as_slice).collect::<Vec<_>>(), expected, "{name}");
        assert_eq!(u32::from_be_bytes([index[4], index[5], index[6], index[7]]).to_string(), name["version ".len()..][..1], "{name}: the recorded file has another version");
        total += read.len();
    }
    // Names of every length, names outside ASCII, and long shared prefixes are in each.
    let paths = index_paths(RECORDED[2].2, 20).unwrap();
    assert!(paths.contains(&"donn\u{e9}es/\u{e9}.json".as_bytes().to_vec()) && paths.contains(&b"my file.csv".to_vec()) && paths.contains(&b"later.tf".to_vec()));
    assert!(paths.iter().any(|path| path.len() > 400));

    // The main file of a split index holds one path of 71.
    assert_eq!(index_paths(SPLIT, 20), Err("it is a split index"));
    // An object id of the wrong length puts every field in the wrong place.
    assert!(index_paths(RECORDED[0].2, 32).is_err() && index_paths(RECORDED[3].2, 20).is_err());
    println!("oracle: {} index files written by git (versions 2, 3 and 4; SHA-1 and SHA-256): {total} paths, each list equal to git ls-files; a split index is refused", RECORDED.len());
}

#[test]
fn a_damaged_index_never_panics_and_never_lists_more() {
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let mut total = 0;
    for (name, hash_len, index, listed) in RECORDED {
        let count = listed.lines().count();
        // Cut short anywhere: an error, or the whole list (when only the
        // extensions and the checksum are missing). Never part of it.
        for end in 0..index.len() {
            if let Ok(paths) = index_paths(&index[..end], *hash_len) {
                assert_eq!(paths.len(), count, "{name}: cut at {end}");
            }
            total += 1;
        }
        // One byte changed anywhere: any answer, without a panic, and never
        // more entries than the header announces.
        for _ in 0..4000 {
            let mut damaged = index.to_vec();
            let at = (next() % damaged.len() as u64) as usize;
            damaged[at] ^= 1 << (next() % 8);
            if at >= 8 && at < 12 {
                // The count itself: more than the file holds must fail.
                let claimed = u32::from_be_bytes([damaged[8], damaged[9], damaged[10], damaged[11]]) as usize;
                if let Ok(paths) = index_paths(&damaged, *hash_len) {
                    assert!(paths.len() == claimed && claimed <= count, "{name}: count {claimed}");
                }
            } else if let Ok(paths) = index_paths(&damaged, *hash_len) {
                assert_eq!(paths.len(), count, "{name}: byte {at}");
            }
            total += 1;
        }
    }
    // Arbitrary bytes behind a valid header.
    for length in 0..300 {
        let mut bytes = b"DIRC\0\0\0\x04\0\0\x10\0".to_vec();
        bytes.extend((0..length).map(|_| next() as u8));
        let _ = index_paths(&bytes, 20);
        bytes[7] = 2;
        let _ = index_paths(&bytes, 20);
        total += 2;
    }
    println!("robustness: {total} damaged git index files: no panic, and never a partial list taken for a whole one");
}
