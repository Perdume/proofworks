//! The short syntaxes compose-go expands itself: volumes (`format.ParseVolume`) and ports
//! (`types.ParsePortConfig` over go-connections `nat.ParsePortSpecs`), returned as the
//! maps compose-go's `encode` (mapstructure, `yaml` tags, `omitempty`) makes of them.

use alloc::format;
use alloc::string::{String, ToString};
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

/// nat `ParsePortRange`.
fn parse_port_range(ports: &str) -> Result<(u64, u64), String> {
    if ports.is_empty() {
        return Err(String::from("Empty string specified for ports."));
    }
    if !ports.contains('-') {
        let start = gostd::parse_uint(ports, 10, 16).map_err(|e| e.to_string())?;
        return Ok((start, start));
    }
    let parts: Vec<&str> = ports.split('-').collect();
    let start = gostd::parse_uint(parts[0], 10, 16).map_err(|e| e.to_string())?;
    let end = gostd::parse_uint(parts[1], 10, 16).map_err(|e| e.to_string())?;
    if end < start {
        return Err(format!("Invalid range specified for the Port: {ports}"));
    }
    Ok((start, end))
}

fn split_proto_port(raw: &str) -> (String, String) {
    let parts: Vec<&str> = raw.split('/').collect();
    if raw.is_empty() || parts[0].is_empty() {
        return (String::new(), String::new());
    }
    if parts.len() == 1 {
        return (String::from("tcp"), String::from(raw));
    }
    if parts[1].is_empty() {
        return (String::from("tcp"), String::from(parts[0]));
    }
    (String::from(parts[1]), String::from(parts[0]))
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

/// `types.ParsePortConfig(value)`: the port mappings, ordered by their `port/proto` key as a
/// string (Go sorts the keys of the exposed-port set).
pub fn parse_ports(raw: &str) -> Result<Vec<Port>, String> {
    let (raw_ip, mut host_port, container) = split_parts(raw);
    let (proto, container) = split_proto_port(&container);
    let (ip, _) = gostd::split_host_port(&format!("{raw_ip}:")).map_err(|e| format!("Invalid ip address {raw_ip}: {e}"))?;
    if !ip.is_empty() && !gostd::is_ip(&ip) {
        return Err(format!("Invalid ip address: {ip}"));
    }
    if container.is_empty() {
        return Err(format!("No port specified: {raw}<empty>"));
    }
    let (start, end) = parse_port_range(&container).map_err(|_| format!("Invalid containerPort: {container}"))?;
    let (mut hstart, mut hend) = (0u64, 0u64);
    if !host_port.is_empty() {
        let r = parse_port_range(&host_port).map_err(|_| format!("Invalid hostPort: {host_port}"))?;
        hstart = r.0;
        hend = r.1;
    }
    if !host_port.is_empty() && (end - start) != (hend.wrapping_sub(hstart)) && end != start {
        return Err(format!("Invalid ranges specified for container and host Ports: {container} and {host_port}"));
    }
    let lproto = proto.to_lowercase();
    if !matches!(lproto.as_str(), "tcp" | "udp" | "sctp") {
        return Err(format!("Invalid proto: {proto}"));
    }
    let mut out: Vec<(String, Port)> = Vec::new();
    let mut i = 0u64;
    while i <= end - start {
        let cport = start + i;
        if !host_port.is_empty() {
            host_port = (hstart + i).to_string();
        }
        if start == end && hstart != hend {
            host_port = format!("{host_port}-{hend}");
        }
        let key = format!("{cport}/{lproto}");
        out.push((
            key,
            Port { host_ip: ip.clone(), protocol: lproto.clone(), target: cport as u32, published: host_port.clone(), mode: String::from("ingress") },
        ));
        i += 1;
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
        assert!(parse_ports("::1:80:80").is_err());
        assert_eq!(parse_ports("[::1]:80:80").unwrap()[0].host_ip, "::1");
    }
}
