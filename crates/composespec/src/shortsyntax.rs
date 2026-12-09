//! The short syntaxes compose-go expands itself: volumes (`format.ParseVolume`) and ports
//! (`types.ParsePortConfig` over go-connections `nat.ParsePortSpecs`), returned as the
//! maps compose-go's `encode` (mapstructure, `yaml` tags, `omitempty`) makes of them.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::gostd;
use crate::value::{Map, Value};

/// `types.ServiceVolumeConfig` as `ParseVolume` fills it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Volume {
    pub typ: String,
    pub source: String,
    pub target: String,
    pub read_only: bool,
    /// `(selinux, propagation, create_host_path)`
    pub bind: Option<(String, String, bool)>,
    /// `nocopy`
    pub volume: Option<bool>,
}

const END: char = '\0';

/// `format.ParseVolume(spec)`; the error text is compose-go's.
pub fn parse_volume(spec: &str) -> Result<Volume, String> {
    let mut v = Volume::default();
    match spec.len() {
        0 => return Err(String::from("invalid empty volume spec")),
        1 | 2 => {
            v.target = String::from(spec);
            v.typ = String::from("volume");
            return Ok(v);
        }
        _ => {}
    }
    let bytes = spec.as_bytes();
    let mut buffer: Vec<char> = Vec::new();
    let mut in_var = 0usize;
    let chars = spec.char_indices().chain(core::iter::once((spec.len(), END)));
    for (i, c) in chars {
        if c == '$' && i + 1 < spec.len() && bytes[i + 1] == b'{' {
            in_var += 1;
            buffer.push(c);
            continue;
        }
        if c == '}' && in_var > 0 {
            in_var -= 1;
            buffer.push(c);
            continue;
        }
        if is_windows_drive(&buffer, c) {
            buffer.push(c);
        } else if (c == ':' || c == END) && in_var == 0 {
            if let Err(e) = populate_field(c, &buffer, &mut v) {
                populate_type(&mut v);
                return Err(format!("invalid spec: {spec}: {e}"));
            }
            buffer.clear();
        } else {
            buffer.push(c);
        }
    }
    populate_type(&mut v);
    Ok(v)
}

fn is_windows_drive(buffer: &[char], c: char) -> bool {
    c == ':' && buffer.len() == 1 && buffer[0].is_alphabetic()
}

fn populate_field(c: char, buffer: &[char], v: &mut Volume) -> Result<(), &'static str> {
    let s: String = buffer.iter().collect();
    if buffer.is_empty() {
        return Err("empty section between colons");
    }
    if v.source.is_empty() && c == END {
        v.target = s;
        return Ok(());
    }
    if v.source.is_empty() {
        v.source = s;
        return Ok(());
    }
    if v.target.is_empty() {
        v.target = s;
        return Ok(());
    }
    if c == ':' {
        return Err("too many colons");
    }
    for option in s.split(',') {
        match option {
            "ro" => v.read_only = true,
            "rw" => v.read_only = false,
            "nocopy" => v.volume = Some(true),
            "rprivate" | "private" | "rshared" | "shared" | "rslave" | "slave" => {
                v.bind.get_or_insert_with(|| (String::new(), String::new(), false)).1 = String::from(option);
            }
            "z" | "Z" => {
                v.bind.get_or_insert_with(|| (String::new(), String::new(), false)).0 = String::from(option);
            }
            _ => {}
        }
    }
    Ok(())
}

fn populate_type(v: &mut Volume) {
    if is_file_path(&v.source) {
        v.typ = String::from("bind");
        v.bind.get_or_insert_with(|| (String::new(), String::new(), false)).2 = true;
    } else {
        v.typ = String::from("volume");
        if v.volume.is_none() {
            v.volume = Some(false);
        }
    }
}

fn is_file_path(source: &str) -> bool {
    let Some(first) = source.chars().next() else { return false };
    if matches!(first, '.' | '/' | '~') {
        return true;
    }
    if source.starts_with("\\\\") {
        return true;
    }
    let next = first.len_utf8();
    if source.len() <= next {
        return false;
    }
    // isWindowsDrive([]rune{first}, rune(source[nextIndex])): the byte after the first rune
    source.as_bytes()[next] == b':' && first.is_alphabetic()
}

impl Volume {
    /// compose-go `encode(volume)`: the mapstructure view of the struct (empty fields left
    /// out, `bind`/`volume` as nested maps, `create_host_path` as a `types.OptOut`).
    pub fn encode(&self) -> Map {
        let mut m = Map::new();
        let put = |m: &mut Map, k: &str, s: &str| {
            if !s.is_empty() {
                m.insert(String::from(k), Value::str(s));
            }
        };
        put(&mut m, "type", &self.typ);
        put(&mut m, "source", &self.source);
        put(&mut m, "target", &self.target);
        if self.read_only {
            m.insert(String::from("read_only"), Value::Bool(true));
        }
        if let Some((selinux, propagation, create)) = &self.bind {
            let mut b = Map::new();
            put(&mut b, "selinux", selinux);
            put(&mut b, "propagation", propagation);
            if *create {
                b.insert(String::from("create_host_path"), Value::OptOut(true));
            }
            m.insert(String::from("bind"), Value::Map(b));
        }
        if let Some(nocopy) = self.volume {
            let mut b = Map::new();
            if nocopy {
                b.insert(String::from("nocopy"), Value::Bool(true));
            }
            m.insert(String::from("volume"), Value::Map(b));
        }
        m
    }
}

// ---------------------------------------------------------------------------------------
// ports

/// One `types.ServicePortConfig` from the short syntax.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    pub host_ip: String,
    pub protocol: String,
    pub target: u32,
    pub published: String,
    pub mode: String,
}

impl Port {
    pub fn encode(&self) -> Map {
        let mut m = Map::new();
        m.insert(String::from("mode"), Value::str(&self.mode));
        if !self.host_ip.is_empty() {
            m.insert(String::from("host_ip"), Value::str(&self.host_ip));
        }
        if self.target != 0 {
            m.insert(String::from("target"), Value::U32(self.target));
        }
        if !self.published.is_empty() {
            m.insert(String::from("published"), Value::str(&self.published));
        }
        if !self.protocol.is_empty() {
            m.insert(String::from("protocol"), Value::str(&self.protocol));
        }
        m
    }
}

// go-connections v0.8.2 `nat` (the version docker compose v5.8.1 builds with).

/// nat `parsePortNumber`.
fn parse_port_number(raw: &str) -> Result<i64, ()> {
    if raw.is_empty() {
        return Err(());
    }
    let port = gostd::parse_int(raw, 10, 64).map_err(|_| ())?;
    if !(0..=65535).contains(&port) {
        return Err(());
    }
    Ok(port)
}

/// nat `parsePortRange`.
fn parse_port_range(ports: &str) -> Result<(i64, i64), ()> {
    if ports.is_empty() {
        return Err(());
    }
    let (start, end, ok) = match ports.split_once('-') {
        Some((a, b)) => (a, b, true),
        None => (ports, "", false),
    };
    let start_port = parse_port_number(start)?;
    if !ok || start == end {
        return Ok((start_port, start_port));
    }
    let end_port = parse_port_number(end)?;
    if end_port < start_port {
        return Err(());
    }
    Ok((start_port, end_port))
}

/// nat `SplitProtoPort`.
fn split_proto_port(raw: &str) -> (String, String) {
    let (port, proto) = raw.split_once('/').unwrap_or((raw, ""));
    if port.is_empty() {
        return (String::new(), String::new());
    }
    let proto = if proto.is_empty() { "tcp" } else { proto };
    (String::from(proto), String::from(port))
}

fn split_parts(raw: &str) -> (String, String, String) {
    let parts: Vec<&str> = raw.split(':').collect();
    let n = parts.len();
    let container = String::from(parts[n - 1]);
    match n {
        1 => (String::new(), String::new(), container),
        2 => (String::new(), String::from(parts[0]), container),
        3 => (String::from(parts[0]), String::from(parts[1]), container),
        _ => (parts[..n - 2].join(":"), String::from(parts[n - 2]), container),
    }
}

/// `types.ParsePortConfig(value)` over nat `ParsePortSpec`: the port mappings, ordered by
/// their `port/proto` key as a string (Go sorts the keys of the exposed-port set).
pub fn parse_ports(raw: &str) -> Result<Vec<Port>, String> {
    let (mut ip, host_port, container) = split_parts(raw);
    let (proto, container) = split_proto_port(&container);
    if container.is_empty() {
        return Err(format!("no port specified: {raw}<empty>"));
    }
    let proto = gostd::to_lower(&proto);
    if !matches!(proto.as_str(), "tcp" | "udp" | "sctp") {
        return Err(format!("invalid proto: {proto}"));
    }
    if ip.starts_with('[') {
        let (h, _) = gostd::split_host_port(&format!("{ip}:")).map_err(|e| format!("invalid IP address {ip}: {e}"))?;
        ip = h;
    }
    if !ip.is_empty() && !gostd::is_ip(&ip) {
        return Err(format!("invalid IP address: {ip}"));
    }
    let (start, end) = parse_port_range(&container).map_err(|_| format!("invalid containerPort: {container}"))?;
    let (mut hstart, mut hend) = (0i64, 0i64);
    if !host_port.is_empty() {
        (hstart, hend) = parse_port_range(&host_port).map_err(|_| format!("invalid hostPort: {host_port}"))?;
        if end - start != hend - hstart && end != start {
            return Err(format!("invalid ranges specified for container and host Ports: {container} and {host_port}"));
        }
    }
    let count = end - start + 1;
    let mut out: Vec<(String, Port)> = Vec::new();
    for i in 0..count {
        let mut published = String::new();
        if !host_port.is_empty() {
            published = format!("{}", hstart + i);
            if count == 1 && hstart != hend {
                published = format!("{published}-{hend}");
            }
        }
        let cport = start + i;
        out.push((
            format!("{cport}/{proto}"),
            Port { host_ip: ip.clone(), protocol: proto.clone(), target: cport as u32, published, mode: String::from("ingress") },
        ));
    }
    // ParsePortSpecs groups bindings by port; within one spec every port is distinct
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out.into_iter().map(|(_, p)| p).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volumes() {
        let v = parse_volume("./data:/data:ro,z").unwrap();
        assert_eq!(v.typ, "bind");
        assert!(v.read_only);
        assert_eq!(v.bind, Some((String::from("z"), String::new(), true)));
        let v = parse_volume("c:\\x:/y").unwrap();
        assert_eq!(v.source, "c:\\x");
        // the oracle splits at the colon that starts a target: source `a:b`, target `c:d`
        let v = parse_volume("a:b:c:d").unwrap();
        assert_eq!((v.source.as_str(), v.target.as_str()), ("a:b", "c:d"));
        let v = parse_volume("db:/var/lib/db:nocopy").unwrap();
        assert_eq!(v.volume, Some(true));
    }

    #[test]
    fn ports() {
        let p = parse_ports("127.0.0.1:8080-8081:80-81/UDP").unwrap();
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].published, "8080");
        assert_eq!(p[1].target, 81);
        let p = parse_ports("99-101").unwrap();
        assert_eq!(p.iter().map(|p| p.target).collect::<Vec<_>>(), [100, 101, 99]);
        let p = parse_ports("8000-8010:80").unwrap();
        assert_eq!(p[0].published, "8000-8010");
        // go-connections v0.8.2 only strips brackets; a bare IPv6 host parses
        assert_eq!(parse_ports("::1:80:80").unwrap()[0].host_ip, "::1");
        assert_eq!(parse_ports("+80").unwrap()[0].target, 80);
        assert_eq!(parse_ports("80/TCP/x").unwrap_err(), "invalid proto: tcp/x");
        assert_eq!(parse_ports("[::1]:80:80").unwrap()[0].host_ip, "::1");
    }
}
