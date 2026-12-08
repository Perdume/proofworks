//! Streaming reader over `std::io::Read` that verifies as it goes.

use crate::header::BLOCK;
use crate::{Ambiguity, Event, Member, Policy, Verifier};
use std::io::{self, Read};

/// Reads members from a tar stream while applying every tarsync rule.
///
/// Members come out as soon as their header is verified, but a problem later
/// in the archive is only found when the reader gets there. To keep "what the
/// scanner saw is what gets extracted", either verify the whole archive
/// before acting on it ([`crate::verify`] or a first pass with this reader),
/// or stage the extraction and commit it only after [`Reader::next_member`]
/// returned `Ok(None)`.
///
/// Rule violations are `io::ErrorKind::InvalidData` errors wrapping an
/// [`Ambiguity`].
pub struct Reader<R> {
    inner: R,
    v: Verifier,
    block: [u8; BLOCK],
    pos: usize,
    avail: usize,
    done: bool,
}

fn bad(a: Ambiguity) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, a)
}

impl<R: Read> Reader<R> {
    /// A reader with [`Policy::STRICT`].
    pub fn new(inner: R) -> Self {
        Self::with_policy(inner, Policy::STRICT)
    }

    pub fn with_policy(inner: R, policy: Policy) -> Self {
        Reader { inner, v: Verifier::new(policy), block: [0; BLOCK], pos: 0, avail: 0, done: false }
    }

    /// Fill `self.block`; returns how many bytes were read (< 512 only at EOF).
    fn fill(&mut self) -> io::Result<usize> {
        let mut n = 0;
        while n < BLOCK {
            match self.inner.read(&mut self.block[n..]) {
                Ok(0) => break,
                Ok(k) => n += k,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(n)
    }

    /// Read and feed one block. `Ok(None)` at a verified end of input.
    fn step(&mut self) -> io::Result<Option<Event>> {
        let n = self.fill()?;
        if n < BLOCK {
            let zero = self.block[..n].iter().all(|&c| c == 0);
            self.v.finish(n, zero).map_err(bad)?;
            self.done = true;
            return Ok(None);
        }
        self.v.feed(&self.block).map(Some).map_err(bad)
    }

    /// The next member. Skips whatever data of the previous member was not
    /// read. `Ok(None)` once the end marker and the zero padding after it
    /// have been verified up to EOF.
    pub fn next_member(&mut self) -> io::Result<Option<Member>> {
        self.pos = self.avail;
        loop {
            if self.done {
                return Ok(None);
            }
            match self.step()? {
                None => return Ok(None),
                Some(Event::Member(m)) => {
                    self.pos = 0;
                    self.avail = 0;
                    return Ok(Some(m));
                }
                Some(_) => {}
            }
        }
    }

    /// Read data of the current member. Returns 0 at the end of its data.
    pub fn read_data(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.pos == self.avail {
            if self.done || self.v.data_left().is_none() {
                return Ok(0);
            }
            match self.step()? {
                Some(Event::Data(n)) => {
                    self.pos = 0;
                    self.avail = n;
                }
                _ => return Ok(0),
            }
        }
        let k = buf.len().min(self.avail - self.pos);
        buf[..k].copy_from_slice(&self.block[self.pos..self.pos + k]);
        self.pos += k;
        Ok(k)
    }

    /// Verify the rest of the archive, discarding member data.
    pub fn finish(mut self) -> io::Result<R> {
        while self.next_member()?.is_some() {}
        Ok(self.inner)
    }
}

impl<R: Read> Read for Reader<R> {
    /// Reads the current member's data (see [`Reader::read_data`]).
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.read_data(buf)
    }
}
