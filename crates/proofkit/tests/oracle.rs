//! Readings that proofkit derives itself, checked against the real reader.
//!
//! `tests/data/whatwg-host.tsv` records what Node's URL parser makes of 4,000
//! host strings (`research/proofkit/whatwg-host.mjs` writes it). Whenever
//! `check ip` shows a "WHATWG URL parser" row, the row must say what Node says:
//! the same address, the same host name, or a refusal. The two places where
//! Node 22 is behind the current text of the standards are named in the row
//! itself, and checked here as what the row says about them.

use core::net::IpAddr;
use proofkit::check::check;

const CORPUS: &str = include_str!("data/whatwg-host.tsv");

/// Node's hostname as an address: IPv4 dotted, IPv6 in brackets.
fn address(hostname: &str) -> Option<IpAddr> {
    hostname.strip_prefix('[').and_then(|h| h.strip_suffix(']')).unwrap_or(hostname).parse().ok()
}

#[test]
fn the_url_parser_row_is_what_node_reads() {
    let (mut rows, mut addresses, mut names, mut stale_names, mut refusals) = (0, 0, 0, 0, 0);
    for line in CORPUS.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [host, plain, bracketed] = fields[..] else { panic!("malformed corpus line {line:?}") };
        let report = check("ip", host.as_bytes()).expect("ip takes any bytes");
        let Some(row) = report.readings.iter().find(|r| r.reader.starts_with("WHATWG")) else { continue };
        // An IPv6 address stands in a URL in brackets; everything else as it is.
        let node = if host.contains(':') { bracketed } else { plain };
        // Node 22 predates the 2026 rule that an ASCII domain is only
        // lowercased: it still validates xn-- labels. The row says so, and
        // Node must then refuse exactly those names.
        let (result, stale) = match row.result.split_once("; parsers that still validate xn-- labels") {
            Some((result, _)) => (result, true),
            None => (row.result.as_str(), false),
        };
        match result {
            _ if stale => {
                assert!(result.starts_with("a host name"), "{host:?}: {result:?}");
                assert_eq!(node, "ERR", "{host:?}: the row says Node 22 rejects it");
                stale_names += 1;
            }
            "a host name" => {
                assert_eq!(node, host.to_ascii_lowercase(), "{host:?}");
                names += 1;
            }
            result if result.starts_with("a host name (") => {
                assert_eq!(format!("a host name ({node})"), result, "{host:?}");
                names += 1;
            }
            result if result.starts_with("reads ") => {
                let reads: IpAddr = result["reads ".len()..].parse().expect("an address");
                assert_eq!(address(node), Some(reads), "{host:?}: Node says {node:?}");
                addresses += 1;
            }
            // A rule UTS #46 gained after Node 22's parser was written: the
            // row only promises that nobody reads an address here.
            result if result.ends_with("; older parsers may accept it") => {
                assert_eq!(address(node), None, "{host:?}: Node reads the address {node:?}");
                refusals += 1;
            }
            result => {
                assert!(result.starts_with("rejects ("), "{host:?}: unexpected row {result:?}");
                assert_eq!(node, "ERR", "{host:?}: proofkit rejects, Node reads {node:?}");
                refusals += 1;
            }
        }
        rows += 1;
    }
    assert!(addresses > 300 && names > 300 && refusals > 300 && stale_names > 10, "the corpus no longer exercises the row: {addresses} addresses, {names} names, {stale_names} xn-- names, {refusals} refusals");
    println!("oracle: {rows} host strings: the WHATWG row equals Node's URL parser ({addresses} addresses, {names} names, {stale_names} names only Node 22 refuses, {refusals} refusals)");
}
