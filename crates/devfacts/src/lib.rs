//! STAND-IN skeleton for the schedule bundle (B3) until the devfacts
//! skeleton (B2) is on main; replaced by B2's lib.rs on rebase.
#![forbid(unsafe_code)]

pub mod tools;

pub fn server() -> mcpserve::Server {
    let mut s = mcpserve::Server::new("devfacts", env!("CARGO_PKG_VERSION"));
    for t in tools::all() {
        s = s.tool(t);
    }
    s
}
