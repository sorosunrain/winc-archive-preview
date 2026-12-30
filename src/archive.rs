use anyhow::{ensure, Result};
use flate2::{write::GzEncoder, Compression};
use std::{
    collections::HashMap,
    fs::File,
    io::{self, BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};
use zip::ZipArchive;

pub const MB: u64 = 1 << 20;
pub fn human(n: u64) -> String {
    if n < 1024 {
        return format!("{n} B");
    }
    let mut value = n as f64;
    for unit in ["KB", "MB", "GB", "TB", "PB", "EB"] {
        value /= 1024.;
        if value < 1024. {
            return format!("{value:.1} {unit}");
        }
    }
    String::new()
}
pub fn clean(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}') {
                '�'
            } else {
                c
            }
        })
        .collect()
}

pub struct Entry {
    pub name: String,
    pub raw: u64,
    pub packed: u64,
    pub download: u64,
    pub locked: bool,
    pub dir: bool,
    pub compression: String,
    pub crc: u32,
}
impl Entry {
    pub fn ext(&self) -> String {
        self.name
            .rsplit_once('.')
            .map_or(String::new(), |(_, ext)| {
                ext.chars()
                    .take(12)
                    .collect::<String>()
                    .to_ascii_lowercase()
            })
    }
}
pub struct Archive {
    pub path: PathBuf,
    pub len: u64,
    pub apk: bool,
    pub transfer: u64,
    pub files: Vec<Entry>,
    pub challenge: Option<usize>,
    stamp: Option<SystemTime>,
    zip: ZipArchive<BufReader<File>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    Locked,
    Large,
    Invalid,
    Changed,
}
fn gzip(mut input: impl Read) -> io::Result<u64> {
    #[derive(Default)]
    struct Counter(u64);
    impl Write for Counter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0 += buf.len() as u64;
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut gzip = GzEncoder::new(Counter::default(), Compression::best());
    io::copy(&mut input, &mut gzip)?;
    gzip.try_finish()?;
    Ok(gzip.get_ref().0)
}

// Check counts before letting the library allocate its full index, including ZIP64.
fn directory_limit(f: &mut File, len: u64) -> Result<()> {
    let size = len.min(65557);
    f.seek(SeekFrom::End(-(size as i64)))?;
    let mut b = vec![0; size as usize];
    f.read_exact(&mut b)?;
    let i = b
        .windows(4)
        .enumerate()
        .rev()
        .find_map(|(i, magic)| {
            if magic != b"PK\x05\x06" || i + 22 > b.len() {
                return None;
            }
            (i + 22 + u16::from_le_bytes([b[i + 20], b[i + 21]]) as usize == b.len()).then_some(i)
        })
        .ok_or_else(|| anyhow::anyhow!("Missing central directory"))?;
    let mut count = u16::from_le_bytes(b[i + 10..i + 12].try_into()?) as u64;
    let mut bytes = u32::from_le_bytes(b[i + 12..i + 16].try_into()?) as u64;
    let end = len - size + i as u64;
    if end >= 20 {
        f.seek(SeekFrom::Start(end - 20))?;
        let mut loc = [0; 20];
        f.read_exact(&mut loc)?;
        if &loc[..4] == b"PK\x06\x07" {
            let offset = u64::from_le_bytes(loc[8..16].try_into()?);
            f.seek(SeekFrom::Start(offset))?;
            let mut rec = [0; 56];
            f.read_exact(&mut rec)?;
            ensure!(&rec[..4] == b"PK\x06\x06");
            count = u64::from_le_bytes(rec[32..40].try_into()?);
            bytes = u64::from_le_bytes(rec[40..48].try_into()?);
        }
    }
    ensure!(
        count <= 120000 && bytes <= 48 * MB && bytes <= len && bytes >= count * 46,
        "Directory limits"
    );
    f.rewind()?;
    Ok(())
}

impl Archive {
    pub fn open(path: &Path, estimate: bool) -> Result<Self> {
        ensure!(path.is_absolute() && path.is_file(), "Local files only");
        let mut file = File::open(path)?;
        let meta = file.metadata()?;
        let len = meta.len();
        let stamp = meta.modified().ok();
        directory_limit(&mut file, len)?;
        let apk = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("apk"));
        let mut transfer = 0;
        if apk && estimate && len <= 24 * MB {
            transfer = gzip((&mut file).take(len))?;
            file.rewind()?;
        }
        let zip = ZipArchive::new(BufReader::new(file))?;
        ensure!(zip.len() <= 120000);
        let mut files = Vec::with_capacity(zip.len());
        let mut sum = 0u64;
        for i in 0..zip.len() {
            let f = zip.by_index_data(i)?;
            ensure!(f.name_raw().len() <= 8192);
            let raw = f.name_raw();
            let text = if let Ok(s) = std::str::from_utf8(raw) {
                s.to_owned()
            } else if let Some(gb) =
                encoding_rs::GB18030.decode_without_bom_handling_and_without_replacement(raw)
            {
                gb.into_owned()
            } else {
                f.name()?.into_owned()
            };
            let name = clean(&text.replace('\\', "/"));
            let packed = f.compressed_size();
            sum = sum
                .checked_add(packed)
                .ok_or_else(|| anyhow::anyhow!("Invalid sizes"))?;
            ensure!(sum <= len && f.size() <= 1 << 48 && name.split('/').count() <= 82);
            let compression = match f.compression() {
                zip::CompressionMethod::Stored => "Stored".into(),
                zip::CompressionMethod::Deflated => "Deflate".into(),
                other => format!("{other:?}"),
            };
            files.push(Entry {
                name,
                raw: f.size(),
                packed,
                download: packed,
                locked: f.encrypted(),
                dir: f.is_dir(),
                compression,
                crc: f.crc32(),
            });
        }
        let challenge = files
            .iter()
            .enumerate()
            .filter(|(_, f)| f.locked && !f.dir)
            .min_by_key(|(_, f)| f.raw)
            .map(|(i, _)| i);
        let mut this = Self {
            path: path.to_owned(),
            len,
            apk,
            transfer,
            files,
            challenge,
            stamp,
            zip,
        };
        if apk && estimate {
            this.estimate()
        }
        Ok(this)
    }
    // Decompress only the chosen file. No member names are used as filesystem paths.
    pub fn read(&mut self, i: usize, key: Option<&str>, limit: u64) -> Result<Vec<u8>, Problem> {
        let f = self.files.get(i).ok_or(Problem::Invalid)?;
        if f.raw > limit || f.packed > 72 * MB {
            return Err(Problem::Large);
        }
        if !self
            .path
            .metadata()
            .is_ok_and(|m| m.len() == self.len && m.modified().ok() == self.stamp)
        {
            return Err(Problem::Changed);
        }
        let problem = if f.locked {
            Problem::Locked
        } else {
            Problem::Invalid
        };
        let entry = if f.locked {
            let password = key.ok_or(Problem::Locked)?;
            self.zip.by_index_decrypt(i, password.as_bytes())
        } else {
            self.zip.by_index(i)
        }
        .map_err(|_| problem)?;
        let mut bytes = Vec::with_capacity(f.raw.min(2 * MB) as usize);
        entry
            .take(f.raw + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| problem)?;
        if bytes.len() as u64 != f.raw {
            return Err(problem);
        }
        Ok(bytes)
    }
    fn estimate(&mut self) {
        let mut budget = 16 * MB;
        let mut total = 0;
        for i in 0..self.files.len() {
            let f = &self.files[i];
            if f.dir || f.packed == 0 {
                continue;
            }
            let mut size = f.packed + 18;
            let cost = f.packed.max(f.raw);
            if !f.locked && i < 2500 && cost <= budget.min(8 * MB) {
                budget -= cost;
                if let Ok(bytes) = self.read(i, None, 8 * MB) {
                    size = gzip(bytes.as_slice()).unwrap_or(size);
                }
            }
            self.files[i].download = size;
            total += size;
        }
        if self.transfer == 0 {
            self.transfer = total
        }
    }
    pub fn filename(&self) -> String {
        clean(&self.path.file_name().unwrap_or_default().to_string_lossy())
    }
}

#[derive(Default, PartialEq, Eq, Clone, Copy)]
pub enum Kind {
    #[default]
    Folder,
    File,
    Class,
    Method,
}
#[derive(Default)]
pub struct Node {
    pub name: String,
    pub parent: usize,
    pub depth: usize,
    pub children: Vec<usize>,
    pub open: bool,
    pub kind: Kind,
    pub index: Option<usize>,
    pub count: usize,
    pub packed: u64,
    pub size: u64,
    pub download: u64,
    pub old: u64,
    pub previous: bool,
    pub defined: u64,
    pub refs: u64,
    pub external: bool,
}
impl Node {
    pub fn delta(&self) -> i64 {
        self.packed as i64 - self.old as i64
    }
}
pub struct Tree {
    pub nodes: Vec<Node>,
    pub visible: Vec<usize>,
    pub sort: u8,
    pub ascending: bool,
    pub dex: bool,
    folders: HashMap<(usize, String), usize>,
}
impl Tree {
    pub fn new(dex: bool) -> Self {
        let root = Node {
            name: "/".to_owned(),
            open: true,
            ..Default::default()
        };
        Self {
            nodes: vec![root],
            visible: Vec::new(),
            sort: if dex { 5 } else { 1 },
            ascending: false,
            dex,
            folders: HashMap::new(),
        }
    }
    pub fn add(&mut self, parent: usize, name: &str, kind: Kind) -> usize {
        let i = self.nodes.len();
        let depth = self.nodes[parent].depth + 1;
        self.nodes[parent].children.push(i);
        self.nodes.push(Node {
            name: name.to_owned(),
            parent,
            kind,
            depth,
            ..Default::default()
        });
        i
    }
    pub fn descend(&mut self, parent: usize, name: &str) -> Result<usize> {
        let key = (parent, name.to_owned());
        if let Some(&idx) = self.folders.get(&key) {
            return Ok(idx);
        }
        ensure!(self.nodes.len() < 280000);
        let idx = self.add(parent, name, Kind::Folder);
        self.folders.insert(key, idx);
        Ok(idx)
    }
    pub fn path(&self, mut i: usize) -> String {
        if i == 0 {
            return "/".into();
        }
        let mut parts = Vec::with_capacity(self.nodes[i].depth);
        while i != 0 {
            let row = &self.nodes[i];
            parts.push(row.name.as_str());
            i = row.parent
        }
        parts.reverse();
        parts.join("/")
    }
    pub fn build(a: &Archive, old: Option<&Archive>) -> Result<(Self, usize)> {
        let mut t = Self::new(false);
        let mut positions = HashMap::new();
        let mut best = usize::MAX;
        let mut selected = 0;
        for (previous, archive) in [(false, Some(a)), (true, old)] {
            let Some(archive) = archive else { continue };
            for (idx, f) in archive.files.iter().enumerate() {
                let mut path = f.name.split('/').filter(|s| !s.is_empty());
                let Some(filename) = path.next_back() else {
                    continue;
                };
                let mut parent = 0;
                for part in path {
                    parent = t.descend(parent, part)?
                }
                if f.dir {
                    t.descend(parent, filename)?;
                    continue;
                }
                let leaf = if previous {
                    positions
                        .get(&f.name)
                        .copied()
                        .unwrap_or_else(|| t.add(parent, filename, Kind::File))
                } else {
                    let i = t.add(parent, filename, Kind::File);
                    if old.is_some() {
                        positions.insert(&f.name, i);
                    }
                    t.nodes[i].index = Some(idx);
                    let rank = if a.apk && f.name == "classes.dex" {
                        0
                    } else if !a.apk
                        && matches!(
                            f.ext().as_str(),
                            "md" | "txt"
                                | "json"
                                | "png"
                                | "jpg"
                                | "jpeg"
                                | "xml"
                                | "csv"
                                | "js"
                                | "rs"
                                | "webp"
                                | "ts"
                                | "py"
                        )
                    {
                        1
                    } else {
                        2
                    };
                    if rank < best {
                        best = rank;
                        selected = i
                    }
                    i
                };
                let mut i = leaf;
                loop {
                    let row = &mut t.nodes[i];
                    if previous {
                        row.old += f.packed;
                        row.previous = true
                    } else {
                        row.count += 1;
                        row.size = row.size.saturating_add(f.raw);
                        row.packed += f.packed;
                        row.download += f.download
                    }
                    if i == 0 {
                        break;
                    }
                    i = row.parent;
                }
            }
        }
        t.reveal(selected);
        t.order();
        t.rebuild("");
        Ok((t, selected))
    }
    pub fn reveal(&mut self, mut i: usize) {
        while i != 0 {
            i = self.nodes[i].parent;
            self.nodes[i].open = true
        }
    }
    pub fn order(&mut self) {
        self.folders.clear();
        let metric = |r: &Node| -> i64 {
            match self.sort {
                1 => r.packed as i64,
                2 => r.download as i64,
                3 => r.size as i64,
                4 => r.delta(),
                5 => r.defined as i64,
                6 => r.refs as i64,
                _ => 0,
            }
        };
        for i in 0..self.nodes.len() {
            if self.nodes[i].children.len() < 2 {
                continue;
            }
            let mut kids = std::mem::take(&mut self.nodes[i].children);
            kids.sort_by(|&l, &r| {
                let (a, b) = (&self.nodes[l], &self.nodes[r]);
                let mut cmp = metric(a).cmp(&metric(b));
                if self.sort == 0 {
                    cmp = a.name.cmp(&b.name)
                }
                if !self.ascending {
                    cmp = cmp.reverse()
                }
                cmp.then_with(|| b.refs.cmp(&a.refs))
                    .then_with(|| a.name.cmp(&b.name))
            });
            self.nodes[i].children = kids;
        }
    }
    pub fn rebuild(&mut self, filter: &str) {
        self.visible.clear();
        let query = filter.to_lowercase();
        let mut stack = vec![0];
        while let Some(i) = stack.pop() {
            let r = &self.nodes[i];
            if query.is_empty() {
                if i != 0 || !self.dex {
                    self.visible.push(i)
                }
            } else if r.kind == Kind::File && self.path(i).to_lowercase().contains(&query) {
                self.visible.push(i)
            }
            if r.open || !query.is_empty() {
                stack.extend(r.children.iter().rev().copied())
            }
        }
    }
    pub fn resort(&mut self, key: u8, filter: &str) {
        self.ascending = if self.sort == key {
            !self.ascending
        } else {
            key == 0
        };
        self.sort = key;
        self.order();
        self.rebuild(filter)
    }
}
