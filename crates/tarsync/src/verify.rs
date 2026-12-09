//! The block-at-a-time verifier: one state machine for slices and streams.

use crate::header::{is_zero, looks_like_header, Block, Format, Header, BLOCK};
use crate::pax::{self, Pax};
use crate::rules::{Ambiguity, Field, Rule};
use crate::{Kind, Member, Policy};
use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

/// Largest accepted `x`/`g`/`L`/`K` data. Go and node-tar stop at 1 MiB.
pub const MAX_META: u64 = 64 * 1024;
/// Sizes up to this fit the 11-digit octal size field.
const OCTAL_SIZE_MAX: u64 = 0o77777777777;
/// GNU tar's uid_t and gid_t are 32 bits wide.
const OWNER_MAX: u64 = u32::MAX as u64;
/// What GNU tar's `check_compressed_archive` looks for at the start of a
/// first block that is not a ustar or GNU header (memcmp lengths included).
const COMPRESSION_MAGIC: &[&[u8]] = &[
    b"\x1f\x9d",
    b"\x1f\x8b",
    b"BZh",
    b"LZIP",
    b"\xffLZMA\0",
    b"\x5d\0\0",
    b"\x89LZO",
    b"\xfd7zXZ\0",
    b"\x28\xb5\x2f\xfd",
];

#[derive(Debug)]
enum State {
    Header,
    /// collecting the data of an extension header
    Meta { typeflag: u8, size: u64, hdr_off: u64 },
    /// member data bytes still to come
    Data { left: u64 },
    /// saw one zero block at `off`
    Zero1 { off: u64 },
    /// saw the end marker
    End,
}

#[derive(Debug, Default)]
struct Pending {
    start: Option<u64>,
    pax: Option<Pax>,
    long_name: Option<Vec<u8>>,
    long_link: Option<Vec<u8>>,
}

impl Pending {
    fn is_empty(&self) -> bool {
        self.start.is_none()
    }
}

/// What one block turned out to be.
#[derive(Debug)]
pub enum Event {
    /// Nothing to report (extension header, its data, or end-marker zeros).
    Nothing,
    /// A member header: data, if any, follows in the next blocks.
    Member(Member),
    /// The first `n` bytes of this block are data of the current member.
    Data(usize),
    /// The second zero block of the end marker.
    End,
}

/// Incremental verifier. Feed it consecutive 512-byte blocks with
/// [`Verifier::feed`], then call [`Verifier::finish`].
#[derive(Debug)]
pub struct Verifier {
    policy: Policy,
    off: u64,
    state: State,
    pending: Pending,
    /// offset of the first `g` header since the last member
    global: Option<u64>,
    meta: Vec<u8>,
    paths: BTreeSet<String>,
    files: BTreeSet<String>,
    symlinks: BTreeSet<String>,
}

impl Verifier {
    pub fn new(policy: Policy) -> Self {
        Verifier {
            policy,
            off: 0,
            state: State::Header,
            pending: Pending::default(),
            global: None,
            meta: Vec::new(),
            paths: BTreeSet::new(),
            files: BTreeSet::new(),
            symlinks: BTreeSet::new(),
        }
    }

    /// Byte offset of the next block to feed.
    pub fn offset(&self) -> u64 {
        self.off
    }

    /// Member data bytes still expected, if the verifier is inside member data.
    pub fn data_left(&self) -> Option<u64> {
        match self.state {
            State::Data { left } => Some(left),
            _ => None,
        }
    }

    /// True once the end marker has been seen.
    pub fn at_end(&self) -> bool {
        matches!(self.state, State::End)
    }

    /// Skip the rest of the current member's data without looking at it
    /// (member data never affects the verdict). The caller must make sure
    /// those blocks exist.
    pub fn skip_data(&mut self) {
        if let State::Data { left } = self.state {
            self.off += left.div_ceil(BLOCK as u64) * BLOCK as u64;
            self.state = State::Header;
        }
    }

    /// Feed the next block.
    pub fn feed(&mut self, b: &Block) -> Result<Event, Ambiguity> {
        let off = self.off;
        self.off += BLOCK as u64;
        match self.state {
            State::End => {
                if looks_like_header(b) { Err(Ambiguity::at(Rule::DataAfterEnd, off)) } else { Ok(Event::Nothing) }
            }
            State::Zero1 { off: z } => {
                if is_zero(b) {
                    self.state = State::End;
                    Ok(Event::End)
                } else {
                    Err(Ambiguity::at(Rule::LoneZeroBlock, z))
                }
            }
            State::Data { left } => {
                let n = left.min(BLOCK as u64);
                let left = left - n;
                self.state = if left == 0 { State::Header } else { State::Data { left } };
                Ok(Event::Data(n as usize))
            }
            State::Meta { typeflag, size, hdr_off } => {
                let need = (size - self.meta.len() as u64).min(BLOCK as u64) as usize;
                self.meta.extend_from_slice(&b[..need]);
                if self.meta.len() as u64 == size {
                    self.state = State::Header;
                    let data = core::mem::take(&mut self.meta);
                    self.end_meta(typeflag, &data, hdr_off)?;
                }
                Ok(Event::Nothing)
            }
            State::Header => {
                if is_zero(b) {
                    if let Some(start) = self.pending.start.or(self.global) {
                        return Err(Ambiguity::at(Rule::MetaDangling, start));
                    }
                    self.state = State::Zero1 { off };
                    return Ok(Event::Nothing);
                }
                let h = Header::parse(b, off)?;
                if off == 0 && h.format == Format::V7 && COMPRESSION_MAGIC.iter().any(|m| b.starts_with(m)) {
                    return Err(Ambiguity::at(Rule::CompressionMagic, off));
                }
                match h.typeflag {
                    b'x' | b'g' | b'L' | b'K' => {
                        self.begin_meta(&h, off)?;
                        Ok(Event::Nothing)
                    }
                    _ => {
                        let m = self.member(&h, off)?;
                        if m.size > 0 {
                            self.state = State::Data { left: m.size };
                        }
                        Ok(Event::Member(m))
                    }
                }
            }
        }
    }

    /// Call at end of input. `partial` is the number of bytes after the last
    /// whole block, `partial_zero` whether they are all zero.
    pub fn finish(&self, partial: usize, _partial_zero: bool) -> Result<(), Ambiguity> {
        let off = self.off;
        match self.state {
            State::End => Ok(()),
            State::Data { .. } | State::Meta { .. } => Err(Ambiguity::at(Rule::TruncatedData, off)),
            _ if partial != 0 => Err(Ambiguity::at(Rule::PartialBlock, off)),
            State::Header if !self.pending.is_empty() => {
                Err(Ambiguity::at(Rule::MetaDangling, self.pending.start.unwrap_or(off)))
            }
            _ => Err(Ambiguity::at(Rule::MissingEndMarker, off)),
        }
    }

    fn begin_meta(&mut self, h: &Header<'_>, off: u64) -> Result<(), Ambiguity> {
        let p = &self.pending;
        let t = h.typeflag;
        match t {
            b'g' if !p.is_empty() => return Err(Ambiguity::at(Rule::GlobalInsideMeta, off)),
            b'x' if p.pax.is_some() => return Err(Ambiguity::at(Rule::MetaRepeated, off)),
            b'x' if p.long_name.is_some() || p.long_link.is_some() => return Err(Ambiguity::at(Rule::MetaMixed, off)),
            b'L' if p.long_name.is_some() => return Err(Ambiguity::at(Rule::MetaRepeated, off)),
            b'K' if p.long_link.is_some() => return Err(Ambiguity::at(Rule::MetaRepeated, off)),
            b'L' | b'K' if p.pax.is_some() => return Err(Ambiguity::at(Rule::MetaMixed, off)),
            _ => {}
        }
        if t != b'g' && !matches!(h.format, Format::Posix | Format::Gnu) {
            return Err(Ambiguity::field(Rule::ExtensionMagic, off, Field::Magic));
        }
        // node-tar 7 drops any header with an empty name, and an L/K header
        // with a link name, as invalid, so the name or path it carries is lost.
        if h.name.is_empty() {
            return Err(Ambiguity::field(Rule::EmptyName, off, Field::Name));
        }
        if matches!(t, b'L' | b'K') && !h.linkname.is_empty() {
            return Err(Ambiguity::field(Rule::LinkOnNonLink, off, Field::Linkname));
        }
        if h.size > MAX_META {
            return Err(Ambiguity::field(Rule::MetaTooLarge, off, Field::Size));
        }
        if t == b'g' {
            self.global.get_or_insert(off);
        } else {
            self.pending.start.get_or_insert(off);
        }
        if h.size == 0 {
            return self.end_meta(t, &[], off);
        }
        self.meta.clear();
        self.state = State::Meta { typeflag: t, size: h.size, hdr_off: off };
        Ok(())
    }

    fn end_meta(&mut self, t: u8, data: &[u8], off: u64) -> Result<(), Ambiguity> {
        match t {
            b'x' => self.pending.pax = Some(pax::parse(data, false, off)?),
            b'g' => {
                pax::parse(data, true, off)?;
            }
            _ => {
                // GNU L/K: the name, then exactly one NUL.
                let ok = data.last() == Some(&0) && !data[..data.len() - 1].contains(&0);
                if !ok {
                    return Err(Ambiguity::at(Rule::LongNameFormat, off));
                }
                let v = data[..data.len() - 1].to_vec();
                if t == b'L' { self.pending.long_name = Some(v) } else { self.pending.long_link = Some(v) }
            }
        }
        Ok(())
    }

    fn member(&mut self, h: &Header<'_>, off: u64) -> Result<Member, Ambiguity> {
        let p = core::mem::take(&mut self.pending);
        self.global = None;
        let start = p.start.unwrap_or(off);
        let pax = p.pax.unwrap_or_default();
        let at = |r| Ambiguity::at(r, off);

        let kind = match h.typeflag {
            b'0' | 0 => Kind::File,
            b'1' => Kind::Hardlink,
            b'2' => Kind::Symlink,
            b'3' => Kind::CharDevice,
            b'4' => Kind::BlockDevice,
            b'5' => Kind::Directory,
            b'6' => Kind::Fifo,
            _ => return Err(Ambiguity::field(Rule::UnsupportedType, off, Field::Typeflag)),
        };

        // Name: pax path, else GNU long name, else prefix/name.
        if !h.prefix.is_empty() && h.name.is_empty() {
            return Err(Ambiguity::field(Rule::EmptyName, off, Field::Name));
        }
        let path_bytes: Vec<u8> = if let Some(p) = pax.path {
            p.into_bytes()
        } else if let Some(n) = p.long_name {
            n
        } else if !h.prefix.is_empty() {
            let mut v = h.prefix.to_vec();
            v.push(b'/');
            v.extend_from_slice(h.name);
            v
        } else {
            h.name.to_vec()
        };
        if path_bytes.is_empty() {
            return Err(at(Rule::EmptyName));
        }
        let path = String::from_utf8(path_bytes).map_err(|_| at(Rule::NotUtf8))?;

        let link_bytes: Vec<u8> = if let Some(l) = pax.linkpath {
            l.into_bytes()
        } else if let Some(l) = p.long_link {
            l
        } else {
            h.linkname.to_vec()
        };
        let link = String::from_utf8(link_bytes).map_err(|_| at(Rule::NotUtf8))?;

        let size = match pax.size {
            None => h.size,
            Some(s) if s == h.size || (h.size == 0 && s > OCTAL_SIZE_MAX) => s,
            Some(_) => return Err(at(Rule::PaxSizeMismatch)),
        };

        let is_link = matches!(kind, Kind::Hardlink | Kind::Symlink);
        if kind != Kind::Directory && (path.ends_with('/') || h.name.last() == Some(&b'/')) {
            return Err(at(Rule::TrailingSlash));
        }
        if kind != Kind::File && size != 0 {
            return Err(Ambiguity::field(Rule::SizeOnNonFile, off, Field::Size));
        }
        if is_link && link.is_empty() {
            return Err(at(Rule::EmptyLinkTarget));
        }
        // node-tar 7 checks a link's target from the header field alone (it
        // decodes the field after applying pax and K), drops the member if the
        // field is empty and hands its pending path and target to the next one.
        if is_link && h.linkname.is_empty() {
            return Err(Ambiguity::field(Rule::EmptyLinkTarget, off, Field::Linkname));
        }
        if !is_link && !link.is_empty() {
            return Err(at(Rule::LinkOnNonLink));
        }
        if matches!(kind, Kind::CharDevice | Kind::BlockDevice)
            && (h.devmajor | h.devminor) != 0
            && h.format != Format::Posix
        {
            return Err(Ambiguity::field(Rule::DeviceNumbers, off, Field::DevMajor));
        }
        let type_bits = h.mode & !0o7777;
        if type_bits != 0 && type_bits != kind.mode_bits() {
            return Err(Ambiguity::field(Rule::ModeTypeBits, off, Field::Mode));
        }
        // GNU tar range-checks the header fields even under a pax override.
        if h.uid > OWNER_MAX {
            return Err(Ambiguity::field(Rule::OwnerRange, off, Field::Uid));
        }
        if h.gid > OWNER_MAX {
            return Err(Ambiguity::field(Rule::OwnerRange, off, Field::Gid));
        }
        if pax.uid.is_some_and(|v| v > OWNER_MAX) || pax.gid.is_some_and(|v| v > OWNER_MAX) {
            return Err(at(Rule::OwnerRange));
        }

        self.check_policy(kind, &path, &link, off)?;

        Ok(Member {
            kind,
            path,
            link,
            size,
            mode: (h.mode & 0o7777) as u32,
            uid: pax.uid.unwrap_or(h.uid),
            gid: pax.gid.unwrap_or(h.gid),
            mtime: pax.mtime.unwrap_or(h.mtime),
            uname: pax.uname.unwrap_or_else(|| String::from_utf8_lossy(h.uname).into_owned()),
            gname: pax.gname.unwrap_or_else(|| String::from_utf8_lossy(h.gname).into_owned()),
            devmajor: h.devmajor,
            devminor: h.devminor,
            header_offset: start,
            data_offset: off + BLOCK as u64,
        })
    }

    fn check_policy(&mut self, kind: Kind, path: &str, link: &str, off: u64) -> Result<(), Ambiguity> {
        let pol = self.policy;
        let at = |r| Ambiguity::at(r, off);
        // Always on: GNU tar rewrites or refuses these when extracting.
        let hard = if kind == Kind::Hardlink { link } else { "" };
        if path.starts_with('/') || hard.starts_with('/') {
            return Err(at(Rule::AbsolutePath));
        }
        if path.split('/').chain(hard.split('/')).any(|c| c == "..") {
            return Err(at(Rule::ParentComponent));
        }
        if pol.portable && (path.contains('\\') || link.contains('\\')) {
            return Err(at(Rule::Backslash));
        }
        if !(pol.duplicates || pol.links) {
            return Ok(());
        }
        let norm = normalize(path);
        if norm.is_empty() {
            return Ok(()); // the archive root, "." or "./"
        }
        if pol.links {
            let mut end = 0;
            while let Some(i) = norm[end..].find('/') {
                end += i;
                if self.symlinks.contains(&norm[..end]) {
                    return Err(at(Rule::ThroughSymlink));
                }
                end += 1;
            }
            if kind == Kind::Hardlink && !self.files.contains(&normalize(link)) {
                return Err(at(Rule::HardlinkTarget));
            }
        }
        if pol.duplicates && self.paths.contains(&norm) {
            return Err(at(Rule::DuplicatePath));
        }
        if pol.links {
            match kind {
                Kind::File => {
                    self.files.insert(norm.clone());
                }
                Kind::Symlink => {
                    self.symlinks.insert(norm.clone());
                }
                _ => {}
            }
        }
        if pol.duplicates {
            self.paths.insert(norm);
        }
        Ok(())
    }
}

/// Drop empty and `.` components and trailing slashes.
pub fn normalize(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for c in path.split('/').filter(|c| !c.is_empty() && *c != ".") {
        if !out.is_empty() {
            out.push('/');
        }
        out.push_str(c);
    }
    out
}
