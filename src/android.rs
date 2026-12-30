//! Read Android resource chunks and DEX tables in memory. Every file-provided offset is checked.
use crate::archive::{clean, Kind, Tree};
use anyhow::{bail, ensure, Context, Result};
use std::collections::HashMap;
struct Buf<'a>(&'a [u8]);
impl<'a> Buf<'a> {
    fn get(&self, at: usize, len: usize) -> Result<&'a [u8]> {
        self.0
            .get(at..at + len)
            .context("Unexpected end of Android data")
    }
    fn byte(&self, p: usize) -> Result<usize> {
        Ok(self.get(p, 1)?[0] as usize)
    }
    fn w(&self, p: usize) -> Result<usize> {
        Ok(u16::from_le_bytes(self.get(p, 2)?.try_into()?) as usize)
    }
    fn d(&self, p: usize) -> Result<usize> {
        Ok(u32::from_le_bytes(self.get(p, 4)?.try_into()?) as usize)
    }
    fn leb(&self, pos: &mut usize) -> Result<usize> {
        let mut n = 0;
        for i in 0..5 {
            let b = self.byte(*pos)?;
            *pos += 1;
            n |= (b & 127) << (7 * i);
            if b < 128 {
                return Ok(n);
            }
        }
        bail!("Invalid ULEB128")
    }
    fn ax_len(&self, pos: &mut usize, utf: bool) -> Result<usize> {
        let (step, flag) = if utf { (1, 128) } else { (2, 32768) };
        let read = |p| if utf { self.byte(p) } else { self.w(p) };
        let n = read(*pos)?;
        *pos += step;
        if n < flag {
            return Ok(n);
        }
        let lo = read(*pos)?;
        *pos += step;
        Ok(((n - flag) << (8 * step)) | lo)
    }
    fn pool(&self, off: usize, base: usize, end: usize) -> Result<Vec<String>> {
        let n = self.d(off + 8)?;
        let utf = self.d(off + 16)? & 256 != 0;
        let start = off + self.d(off + 20)?;
        ensure!(n <= 120000 && base + n * 4 <= end && start <= end);
        let mut total = 0;
        (0..n)
            .map(|i| {
                let mut p = start + self.d(base + i * 4)?;
                let chars = self.ax_len(&mut p, utf)?;
                let len = if utf {
                    self.ax_len(&mut p, true)?
                } else {
                    chars * 2
                };
                total += len;
                ensure!(p + len <= end && total <= 8 << 20);
                let raw = self.get(p, len)?;
                Ok(if utf {
                    clean(&String::from_utf8_lossy(raw))
                } else {
                    clean(&encoding_rs::UTF_16LE.decode(raw).0)
                })
            })
            .collect()
    }
}
#[derive(Default)]
pub struct Manifest {
    pub package: String,
    pub version: String,
    pub code: String,
    pub sdk: String,
    pub target: String,
    pub lines: Vec<String>,
}
impl Manifest {
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let b = Buf(bytes);
        let mut m = Self::default();
        if b.w(0)? != 3 {
            let text = std::str::from_utf8(bytes)?;
            ensure!(text.contains("<manifest"));
            let get = |key: &str| -> String {
                text.split_once(&format!("{key}=\""))
                    .and_then(|(_, s)| s.split('"').next())
                    .unwrap_or("")
                    .chars()
                    .take(256)
                    .collect()
            };
            return Ok(Self {
                package: get("package"),
                version: get("versionName"),
                code: get("versionCode"),
                sdk: get("minSdkVersion"),
                target: get("targetSdkVersion"),
                lines: text.lines().take(15000).map(str::to_owned).collect(),
            });
        }
        let length = b.d(4)?;
        let mut pos = b.w(2)?;
        ensure!(length <= bytes.len() && pos >= 8);
        let mut pool = vec![];
        let mut ns: HashMap<usize, String> = HashMap::new();
        let mut depth = 0usize;
        let mut total = 0;
        let mut decls = vec![];
        while pos + 8 <= length {
            let kind = b.w(pos)?;
            let base = pos + b.w(pos + 2)?;
            let end = pos + b.d(pos + 4)?;
            ensure!(base >= pos + 8 && end >= base && end <= length);
            if kind == 1 {
                pool = b.pool(pos, base, end)?;
                pos = end;
                continue;
            }
            let s = |id: usize| pool.get(id).map(String::as_str).unwrap_or("");
            let label = |id| s(id).chars().take(256).collect::<String>();
            match kind {
                0x100 if base + 8 <= end => {
                    let id = b.d(base + 4)?;
                    let key = label(b.d(base)?);
                    decls.push(format!("xmlns:{key}=\"{}\"", label(id)));
                    ns.insert(id, key);
                    ensure!(decls.len() < 256);
                }
                0x101 if base + 8 <= end => {
                    ns.remove(&b.d(base + 4)?);
                }
                0x102 => {
                    ensure!(base + 20 <= end && depth < 100);
                    let tag = label(b.d(base + 4)?);
                    let start = base + b.w(base + 8)?;
                    let step = b.w(base + 10)?;
                    let count = b.w(base + 12)?;
                    ensure!(
                        step >= 20 && start + count * step <= end && m.lines.len() + count <= 60000
                    );
                    let mut fields = std::mem::take(&mut decls);
                    for i in 0..count {
                        let p = start + i * step;
                        let name = label(b.d(p + 4)?);
                        let raw = b.d(p + 8)?;
                        let v = b.d(p + 16)?;
                        let val = if raw != 0xffffffff {
                            s(raw).to_owned()
                        } else {
                            match b.byte(p + 15)? {
                                1 => format!("@0x{v:08x}"),
                                2 => format!("?0x{v:08x}"),
                                3 => s(v).to_owned(),
                                4 => f32::from_bits(v as u32).to_string(),
                                16 => (v as i32).to_string(),
                                17 => format!("0x{v:x}"),
                                18 => (v != 0).to_string(),
                                28..=31 => format!("#{v:08x}"),
                                _ => v.to_string(),
                            }
                        };
                        total += val.len() + name.len() + 1;
                        ensure!(total <= 4 << 20);
                        match (tag.as_str(), name.as_str()) {
                            ("manifest", "package") => m.package = val.clone(),
                            ("manifest", "versionName") => m.version = val.clone(),
                            ("manifest", "versionCode") => m.code = val.clone(),
                            ("uses-sdk", "minSdkVersion") => m.sdk = val.clone(),
                            ("uses-sdk", "targetSdkVersion") => m.target = val.clone(),
                            _ => {}
                        }
                        let prefix = ns
                            .get(&b.d(p)?)
                            .map(|x| format!("{x}:"))
                            .unwrap_or_default();
                        fields.push(format!(
                            "{prefix}{name}=\"{}\"",
                            val.replace('&', "&amp;")
                                .replace('"', "&quot;")
                                .replace('<', "&lt;")
                                .replace('>', "&gt;")
                        ));
                    }
                    let indent = "  ".repeat(depth);
                    let sep = if fields.len() > 2 {
                        format!("\n{indent}  ")
                    } else {
                        " ".into()
                    };
                    let body = if fields.is_empty() {
                        String::new()
                    } else {
                        format!("{sep}{}", fields.join(&sep))
                    };
                    m.lines
                        .extend(format!("{indent}<{tag}{body}>").lines().map(str::to_owned));
                    depth += 1;
                }
                0x103 if base + 8 <= end => {
                    depth = depth.saturating_sub(1);
                    m.lines.push(format!(
                        "{}</{}>",
                        "  ".repeat(depth),
                        label(b.d(base + 4)?)
                    ))
                }
                _ => {}
            }
            ensure!(m.lines.len() <= 60000);
            pos = end;
        }
        ensure!(!m.lines.is_empty());
        Ok(m)
    }
}

pub struct Dex {
    pub tree: Tree,
    pub classes: usize,
    pub methods: usize,
}
impl Dex {
    pub fn parse(bytes: &[u8], map: &HashMap<String, String>) -> Result<Self> {
        let b = Buf(bytes);
        ensure!(bytes.starts_with(b"dex\n") && bytes.len() >= 112 && b.d(40)? == 0x12345678);
        let table = |p, width, limit| -> Result<(usize, usize)> {
            let n = b.d(p)?;
            let base = b.d(p + 4)?;
            ensure!(n <= limit);
            b.get(base, n * width)?;
            Ok((n, base))
        };
        let (strings, so) = table(56, 4, 1_500_000)?;
        let (types, to) = table(64, 4, 65536)?;
        let (nm, mo) = table(88, 8, 65536)?;
        let (nc, co) = table(96, 32, 65536)?;
        let mut budget = 0;
        let mut read_name = |idx: usize| -> Result<String> {
            ensure!(idx < strings);
            let mut p = b.d(so + 4 * idx)?;
            b.leb(&mut p)?;
            let raw = &bytes[p..bytes.len().min(p + 4096)];
            let name = raw.split(|c| *c == 0).next().unwrap_or_default();
            budget += name.len();
            ensure!(budget <= 16 << 20);
            Ok(clean(&String::from_utf8_lossy(name)))
        };
        let mut t = Tree::new(true);
        let mut owners = vec![0usize; types];
        // Resolve each owner once. Referenced external classes have a method_id but no class_def.
        for (n, offset, step) in [(nc, co, 32), (nm, mo, 8)] {
            for i in 0..n {
                let id = if step == 32 {
                    b.d(offset + i * step)?
                } else {
                    b.w(offset + i * step)?
                };
                ensure!(id < types);
                if owners[id] != 0 {
                    continue;
                }
                let desc = read_name(b.d(to + 4 * id)?)?;
                let dotted = desc
                    .strip_prefix('L')
                    .and_then(|v| v.strip_suffix(';'))
                    .unwrap_or(&desc)
                    .replace('/', ".");
                let mut parts = map.get(&dotted).unwrap_or(&dotted).split('.');
                let last = parts.next_back().context("Empty type")?;
                let mut parent = 0;
                for part in parts {
                    ensure!(t.nodes[parent].depth < 80);
                    parent = t.descend(parent, part)?
                }
                let owner = t.add(parent, last, Kind::Class);
                owners[id] = owner;
                t.nodes[owner].external = true;
            }
        }
        let mut methods = Vec::with_capacity(nm);
        for i in 0..nm {
            let p = mo + 8 * i;
            let name = read_name(b.d(p + 4)?)?;
            let node = t.add(owners[b.w(p)?], &name, Kind::Method);
            let r = &mut t.nodes[node];
            r.external = true;
            r.refs = 1;
            r.size = 8;
            methods.push(node);
        }
        let mut total = 0;
        for i in 0..nc {
            let at = co + i * 32;
            let cls = owners[b.d(at)?];
            t.nodes[cls].external = false;
            t.nodes[cls].size = 32;
            let mut p = b.d(at + 24)?;
            if p == 0 {
                continue;
            }
            let start = p;
            let fields = b.leb(&mut p)? + b.leb(&mut p)?;
            let direct = b.leb(&mut p)?;
            let virtuals = b.leb(&mut p)?;
            total += fields + direct + virtuals;
            ensure!(total <= 2_000_000 && direct + virtuals <= nm);
            for _ in 0..fields {
                b.leb(&mut p)?;
                b.leb(&mut p)?;
            }
            for count in [direct, virtuals] {
                let mut index = 0;
                for _ in 0..count {
                    index += b.leb(&mut p)?;
                    b.leb(&mut p)?;
                    let code = b.leb(&mut p)?;
                    let row = &mut t.nodes[*methods.get(index).context("Invalid method id")?];
                    ensure!(row.parent == cls && row.defined == 0);
                    row.defined = 1;
                    row.external = false;
                    if code != 0 {
                        let len = 16 + 2 * b.d(code + 12)?;
                        b.get(code, len)?;
                        row.size += len as u64
                    }
                }
            }
            t.nodes[cls].size += (p - start) as u64;
        }
        for i in (1..t.nodes.len()).rev() {
            let (left, right) = t.nodes.split_at_mut(i);
            let row = &mut right[0];
            if row.kind == Kind::Folder {
                row.external = row.defined == 0
            }
            let parent = &mut left[row.parent];
            parent.defined += row.defined;
            parent.refs += row.refs;
            parent.size += row.size;
        }
        t.order();
        let mut id = 0;
        for _ in 0..2 {
            let Some(&next) = t.nodes[id].children.first() else {
                break;
            };
            t.nodes[next].open = true;
            id = next;
        }
        t.rebuild("");
        Ok(Self {
            tree: t,
            classes: nc,
            methods: nm,
        })
    }
}
