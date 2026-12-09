fn main() {
    // cases.json -> split by a simple JSON string reader (base, patch, expected per case)
    let raw = std::fs::read_to_string("/tmp/probe_r2/patch/cases.json").unwrap();
    let mut strs = Vec::new(); let mut cur = String::new(); let mut inq = false; let mut it = raw.chars();
    while let Some(c) = it.next() { if !inq { if c == '"' { inq = true } continue } match c { '"' => { inq = false; strs.push(std::mem::take(&mut cur)) } '\\' => match it.next().unwrap() { 'n' => cur.push('\n'), 't' => cur.push('\t'), 'u' => { let h: String = (0..4).map(|_| it.next().unwrap()).collect(); cur.push(char::from_u32(u32::from_str_radix(&h, 16).unwrap()).unwrap()) } x => cur.push(x) }, c => cur.push(c) } }
    // strs: key,value pairs: "base",v,"patch",v,"expected",v
    let mut out = Vec::new();
    for ch in strs.chunks(6) { let (base, patch) = (&ch[1], &ch[3]);
        let r = diffy::Patch::from_str(patch).ok().and_then(|p| diffy::apply(base, &p).ok());
        out.push(match r { Some(s) => format!("{:?}", s), None => "null".into() }); }
    std::fs::write("/tmp/probe_r2/patch/o_rs.json", format!("{{\"rust diffy\": [{}]}}", out.join(","))).unwrap();
}
