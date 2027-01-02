use crate::{
    android::{Dex, Manifest},
    archive::*,
    tr,
};
use image::{ImageReader, Limits, RgbaImage};
use std::{collections::HashMap, fmt::Write, io::Cursor};

#[derive(Default)]
pub struct Detail {
    pub summary: String,
    pub lines: Vec<String>,
    pub kind: String,
    pub dex: Option<Dex>,
    pub image: Option<RgbaImage>,
    pub message: String,
    pub problem: Option<Problem>,
    pub max_width: usize,
}
pub fn compression(f: &Entry) -> &str {
    if f.compression == "Stored" {
        tr("未压缩", "Stored")
    } else {
        &f.compression
    }
}

impl Detail {
    pub fn needs_password(&self) -> bool {
        self.problem == Some(Problem::Locked)
    }

    pub fn load(
        a: &mut Archive,
        t: &Tree,
        i: usize,
        password: Option<&str>,
        mapping: &HashMap<String, String>,
    ) -> Self {
        let mut d = Self::default();
        let row = &t.nodes[i];
        let Some(id) = row.index else {
            if row.kind == Kind::Folder {
                d.summary = format!(
                    "{} {}    ·    {}",
                    row.count,
                    tr("个文件", "files"),
                    human(row.size)
                );
                for &k in row.children.iter().take(4000) {
                    let n = &t.nodes[k];
                    d.lines.push(format!(
                        "{:<14}{}{}",
                        human(n.packed),
                        n.name,
                        if n.kind == Kind::Folder { "/" } else { "" }
                    ));
                }
                if d.lines.is_empty() {
                    d.message = tr("空文件夹", "Empty folder").into()
                }
            } else {
                d.message = tr("此文件仅存在于旧版中。", "Only in previous version.").into()
            }
            d.measure();
            return d;
        };
        let ext = a.files[id].ext();
        let data = a.read(id, password, if ext == "dex" { 72 * MB } else { 32 * MB });
        let f = &a.files[id];
        d.summary = format!("{}    ·    {}", human(f.raw), compression(f));
        match data {
            Err(e) => {
                d.problem = Some(e);
                d.message = match e {
                    Problem::Locked if password.is_none() => tr("加密文件", "Encrypted file"),
                    Problem::Locked => tr(
                        "密码不正确或文件已损坏",
                        "Incorrect password or damaged entry",
                    ),
                    Problem::Changed => tr(
                        "压缩包已变化，请重新加载。",
                        "Archive changed. Please reload.",
                    ),
                    Problem::Invalid => tr(
                        "无法读取此条目，文件已损坏或压缩方式不受支持。",
                        "Corrupt entry or unsupported compression method.",
                    ),
                    Problem::Large => {
                        tr("文件过大，已保留大小信息。", "File too large to preview.")
                    }
                }
                .into();
            }
            Ok(bytes) if bytes.is_empty() => d.message = tr("空文件", "Empty file").into(),
            Ok(bytes) => d.decode(&ext, &bytes, mapping, f.crc),
        }
        d.measure();
        d
    }
    fn measure(&mut self) {
        self.max_width = self
            .lines
            .iter()
            .map(|s| {
                s.chars()
                    .map(|c| {
                        if c == '\t' {
                            4
                        } else if c.is_ascii() {
                            1
                        } else {
                            2
                        }
                    })
                    .sum()
            })
            .max()
            .unwrap_or(0)
    }
    fn decode(&mut self, ext: &str, bytes: &[u8], map: &HashMap<String, String>, crc: u32) {
        if ext == "dex" {
            if let Ok(dex) = Dex::parse(bytes, map) {
                self.summary = if tr("中", "en") == "中" {
                    format!(
                        "{} 个类    ·    {} 个已定义方法    ·    {} 个引用方法",
                        dex.classes, dex.tree.nodes[0].defined, dex.methods
                    )
                } else {
                    format!(
                        "{} classes    ·    {} defined methods    ·    {} references",
                        dex.classes, dex.tree.nodes[0].defined, dex.methods
                    )
                };
                self.dex = Some(dex);
                return;
            }
        }
        if ext == "xml" && bytes.starts_with(&[3, 0]) {
            if let Ok(m) = Manifest::decode(bytes) {
                self.kind = "XML".into();
                self.lines = m.lines;
                return;
            }
        }
        if matches!(
            ext,
            "png" | "apng" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "ico"
        ) {
            if let Ok(mut reader) = ImageReader::new(Cursor::new(bytes)).with_guessed_format() {
                let mut limits = Limits::default();
                limits.max_alloc = Some(128 * MB);
                limits.max_image_width = Some(24576);
                limits.max_image_height = Some(24576);
                reader.limits(limits);
                if let Ok(img) = reader.decode() {
                    self.summary = format!(
                        "{} × {} px    ·    {}",
                        img.width(),
                        img.height(),
                        human(bytes.len() as u64)
                    );
                    self.image = Some(if img.width().max(img.height()) > 2048 {
                        img.thumbnail(2048, 2048).to_rgba8()
                    } else {
                        img.to_rgba8()
                    });
                    return;
                }
            }
        }
        let sample = &bytes[..bytes.len().min(512 * 1024)];
        let unicode = sample.starts_with(&[0xff, 0xfe]) || sample.starts_with(&[0xfe, 0xff]);
        if unicode || !sample.iter().take(8192).any(|&x| x == 0) {
            let text = if unicode {
                Some(encoding_rs::UTF_16LE.decode(sample).0.into_owned())
            } else if let Ok(s) = std::str::from_utf8(sample) {
                Some(s.to_owned())
            } else if sample.len() < bytes.len() {
                Some(String::from_utf8_lossy(sample).into_owned())
            } else {
                encoding_rs::GB18030
                    .decode_without_bom_handling_and_without_replacement(sample)
                    .map(|s| s.into_owned())
            };
            // JSON follows the same bounded text path. Re-serialization would
            // lose duplicate keys, source order and numeric spelling.
            if let Some(text) = text {
                self.kind = ext.to_ascii_uppercase();
                let mut truncated = sample.len() < bytes.len();
                for line in text.lines().take(15001) {
                    if self.lines.len() == 15000 {
                        truncated = true;
                        break;
                    }
                    let mut s: String = line.chars().take(4096).collect();
                    if s.len() < line.len() {
                        s.push('…');
                        truncated = true
                    }
                    self.lines.push(s);
                }
                if truncated {
                    self.summary
                        .push_str(tr("    ·    节选", "    ·    Truncated"))
                }
                return;
            }
        }
        self.kind = "HEX".into();
        for (i, chunk) in bytes[..bytes.len().min(65536)].chunks(16).enumerate() {
            let mut line = format!("{:08X}   ", i * 16);
            for c in chunk {
                let _ = write!(line, "{c:02X} ");
            }
            line.push_str(&" ".repeat(2 + (16 - chunk.len()) * 3));
            for &c in chunk {
                line.push(if c.is_ascii_graphic() || c == 32 {
                    c as char
                } else {
                    '·'
                })
            }
            self.lines.push(line)
        }
        let _ = write!(self.summary, "    ·    CRC32 {crc:08X}");
        if bytes.len() > 65536 {
            self.summary
                .push_str(tr("    ·    前 64 KB", "    ·    First 64 KB"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_preserves_duplicate_keys_order_whitespace_and_literals() {
        let source =
            "{\n\t\"z\": 123456789012345678901234567890, \"a\":1.00e+08,\n  \"z\": \"\\u0061\"\n}";
        let mut detail = Detail::default();
        detail.decode("json", source.as_bytes(), &HashMap::new(), 0);
        assert_eq!(detail.kind, "JSON");
        assert_eq!(detail.lines.join("\n"), source);
    }
}
