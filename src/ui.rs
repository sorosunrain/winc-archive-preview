use crate::{
    archive::*,
    detail::compression,
    page::{Action, Hit, Page},
    paint::*,
    tr,
};
use serde_json::Value;
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};
const ROW: f32 = 26.;
const BAR: f32 = 30.;
const TOOLS: f32 = 42.;

#[derive(Clone, Copy)]
struct Layout {
    w: f32,
    h: f32,
    head: f32,
    top: f32,
    split: f32,
    bottom: f32,
    upper_room: f32,
    lower_room: f32,
    max_top: f32,
    max_lower: f32,
}
impl Layout {
    fn new(p: &Page, w: f32, h: f32) -> Self {
        let head = if h < 310. {
            48.
        } else if w < 540. {
            68.
        } else {
            76.
        };
        let top = head + BAR;
        let is_dex = p.detail.dex.is_some();
        let min_height = if is_dex { 118. } else { 88. };
        let split = if h < 245. {
            (h - 62.).max(top + 12.)
        } else {
            (h * p.fraction).round().max(top + 60.).min(h - min_height)
        };
        let bottom = split + TOOLS + if is_dex { BAR } else { 0. };
        let upper_room = (split - top - 1.).max(1.);
        let lower_room = (h - bottom).max(1.);
        let content = p
            .detail
            .dex
            .as_ref()
            .map_or(p.detail.lines.len() as f32 * 21. + 18., |d| {
                d.tree.visible.len() as f32 * ROW
            });
        let max_top = (p.tree.visible.len() as f32 * ROW - upper_room).max(0.);
        Self {
            w,
            h,
            head,
            top,
            split,
            bottom,
            upper_room,
            lower_room,
            max_top,
            max_lower: (content - lower_room).max(0.),
        }
    }
}
fn delta(diff: i64) -> String {
    if diff == 0 {
        "—".into()
    } else {
        format!(
            "{}{}",
            if diff > 0 { "+" } else { "−" },
            human(diff.unsigned_abs())
        )
    }
}
struct Column {
    key: u8,
    x: f32,
    w: f32,
    name: &'static str,
}
struct Screen<'p, 'r, 'a> {
    p: &'p Page,
    c: &'r mut PaintBox<'a>,
    l: Layout,
    hits: Vec<Hit>,
}
impl Screen<'_, '_, '_> {
    fn hit(&mut self, x: f32, y: f32, w: f32, h: f32, a: Action) {
        self.hits.push((x, y, w, h, a))
    }
    #[allow(
        clippy::too_many_arguments,
        reason = "Immediate-mode primitive with explicit geometry and style"
    )]
    fn button(&mut self, a: Action, icon: &str, title: &str, x: f32, y: f32, w: f32, active: bool) {
        let tint = if active { BLUE } else { FG };
        if !title.is_empty() || active {
            self.c.round(
                x,
                y - 14.,
                w,
                28.,
                6.,
                if active { 0x426493 } else { 0x484D55 },
            );
            self.c.round(
                x + 1.,
                y - 13.,
                w - 2.,
                26.,
                5.,
                if active { 0x2C405D } else { 0x303339 },
            );
        }
        self.c.icon(
            icon,
            x + if title.is_empty() { w / 2. } else { 17. },
            y,
            tint,
        );
        if !title.is_empty() {
            self.c.text(title, x + 28., y, w - 33., tint, 12., 0, 0.);
        }
        self.hit(x, y - 16., w, 32., a)
    }
    fn banner(&mut self) {
        let (w, h) = (self.l.w, self.l.head);
        let page = self.p;
        let a = &page.archive;
        self.c.rect(0., 0., w, h, HEAD);
        let large = w >= 490. && h > 50.;
        let x = if large { 70. } else { 14. };
        let cy = if h < 50. {
            h / 2.
        } else if w < 540. {
            20.
        } else {
            26.
        };
        if large {
            let y = h / 2.;
            self.c.round(
                17.,
                y - 19.,
                38.,
                38.,
                10.,
                if a.apk { 0x2E403D } else { 0x403B32 },
            );
            if a.apk {
                for s in [-1., 1.] {
                    self.c.stroke(
                        &[(36. + 6. * s, y - 4.), (36. + 9. * s, y - 10.)],
                        GREEN,
                        1.6,
                    )
                }
                self.c.dot(36., y + 6., 12., GREEN);
                self.c.rect(24., y + 6., 24., 12., 0x2E403D);
                self.c.dot(31., y, 1.25, HEAD);
                self.c.dot(41., y, 1.25, HEAD);
            } else {
                self.c.icon("zip", 36., y, GOLD)
            }
        }
        let y = if w < 540. { cy } else { h / 2. };
        let mut end = w - 12.;
        if w >= 320. {
            end -= 30.;
            self.button(Action::Reload, "reload", "", end, y, 30., false)
        }
        if w >= 245. {
            end -= 33.;
            let q = !page.filter.is_empty();
            self.button(
                Action::Find,
                if q { "close" } else { "search" },
                "",
                end,
                y,
                30.,
                q,
            )
        }
        if w >= 365. {
            let old = page.previous.is_some();
            let title = if w < 690. {
                ""
            } else if old {
                tr("退出对比", "End comparison")
            } else {
                tr("对比旧版", "Compare")
            };
            let size = if title.is_empty() {
                30.
            } else if title == "End comparison" {
                143.
            } else {
                100.
            };
            end -= size + 8.;
            self.button(
                Action::Compare,
                if old { "close" } else { "compare" },
                title,
                end,
                y,
                size,
                old,
            )
        }
        if a.challenge.is_some() && w >= 245. {
            end -= 35.;
            self.button(
                Action::Password,
                if page.locked() { "lock" } else { "unlocked" },
                "",
                end,
                y,
                30.,
                true,
            )
        }
        end -= 10.;
        let m = &page.manifest;
        let name = if m.package.is_empty() {
            a.filename()
        } else {
            m.package.clone()
        };
        let len = self.c.text(
            &name,
            x,
            cy,
            end - x,
            FG,
            if large { 16. } else { 14. },
            1,
            0.,
        );
        if !m.version.is_empty() || !m.code.is_empty() {
            let version = format!("v{}  ({})", m.version, m.code);
            self.c.text(
                &version,
                x + len + 12.,
                cy + 0.5,
                end - x - len - 12.,
                MUTED,
                12.,
                0,
                0.,
            );
        }
        if h <= 50. {
            return;
        }
        let bound = if w < 540. { w - 14. } else { end };
        let mut left = x;
        let mut metric = |label: &str, value: &str| {
            if left + 52. > bound {
                return;
            }
            if left != x {
                self.c.rect(left - 11., cy + 19., 1., 11., 0x474C55)
            }
            left += self
                .c
                .text(label, left, cy + 24., bound - left, DIM, 12., 0, 0.)
                + 5.;
            left += self
                .c
                .text(value, left, cy + 24., bound - left, FG, 12., 0, 0.)
                + 22.;
        };
        if !page.filter.is_empty() {
            metric(
                tr("筛选", "Filter"),
                &page.filter.chars().take(26).collect::<String>(),
            );
            metric(tr("匹配", "Matches"), &page.tree.visible.len().to_string());
        } else if let Some(old) = &page.previous {
            metric(
                tr("对比", "Compared to"),
                &old.filename().chars().take(33).collect::<String>(),
            );
            metric(
                tr("包体变化", "Change"),
                &delta(a.len as i64 - old.len as i64),
            )
        } else {
            metric(if a.apk { "APK" } else { "ZIP" }, &human(a.len));
            if a.apk {
                metric(tr("预计下载", "Est. download"), &human(a.transfer))
            } else {
                metric(tr("解压后", "Unpacked"), &human(page.tree.nodes[0].size))
            }
            metric(tr("文件", "Files"), &page.tree.nodes[0].count.to_string());
            if !m.sdk.is_empty() && w > 685. {
                metric(
                    "SDK",
                    &if m.target.is_empty() {
                        m.sdk.clone()
                    } else {
                        format!("{} → {}", m.sdk, m.target)
                    },
                )
            }
        }
    }
    fn columns(&self, dex: bool) -> Vec<Column> {
        let w = self.l.w;
        let mut end = w;
        let mut result = vec![];
        let mut add = |key, name, width| {
            end -= width;
            result.push(Column {
                key,
                x: end,
                w: width,
                name,
            })
        };
        let apk = self.p.archive.apk;
        if dex {
            if w >= 640. {
                add(3, tr("估算大小", "Est. size"), (w * 0.16).min(168.))
            }
            if w >= 420. {
                add(
                    6,
                    tr("引用方法", "Referenced methods"),
                    (w * 0.213).clamp(112., 248.),
                )
            }
            if w >= 275. {
                add(
                    5,
                    tr("已定义方法", "Defined methods"),
                    (w * 0.213).clamp(104., 248.),
                )
            }
        } else {
            let cmp = self.p.previous.is_some();
            if cmp && w > 375. {
                add(
                    4,
                    tr("大小变化", "Size change"),
                    (w * 0.125).clamp(96., 142.),
                )
            } else if w >= 780. {
                add(8, tr("压缩方式", "Compression"), (w * 0.151).min(174.))
            }
            if w >= 530. {
                add(
                    7,
                    if apk {
                        tr("下载占比", "% of download")
                    } else {
                        tr("压缩后占比", "% of archive")
                    },
                    (w * 0.254).min(376.),
                )
            }
            if w >= 625. || (w > 505. && !cmp) {
                add(
                    if apk { 2 } else { 3 },
                    if apk {
                        tr("下载大小", "Download size")
                    } else {
                        tr("原始大小", "Original size")
                    },
                    (w * 0.145).clamp(100., 180.),
                )
            }
            if w >= 228. {
                add(
                    1,
                    if apk {
                        tr("大小", "Size")
                    } else {
                        tr("压缩大小", "Packed size")
                    },
                    (w * 0.118).clamp(84., 150.),
                )
            }
        }
        result.push(Column {
            key: 0,
            x: 0.,
            w: end,
            name: if dex {
                tr("类", "Class")
            } else {
                tr("文件", "File")
            },
        });
        result
    }
    fn table_header(&mut self, tree: &Tree, cols: &[Column], y: f32) {
        self.c.rect(0., y, self.l.w, BAR, COL);
        self.c.rect(0., y, self.l.w, 1., RULE);
        self.c.rect(0., y + BAR - 1., self.l.w, 1., 0x17191D);
        for col in cols {
            let (x, w, k) = (col.x, col.w, col.key);
            let active = k == tree.sort;
            let left = k == 0 || k == 7;
            let pad = if k == 0 { 16. } else { 12. };
            if x > 0. {
                self.c.rect(x, y + 8., 1., BAR - 16., 0x454952)
            }
            let tw = self.c.text(
                col.name,
                x + pad,
                y + 15.,
                w - pad - if active { 28. } else { 12. },
                if active { FG } else { MUTED },
                12.,
                0,
                if left { 0. } else { 1. },
            );
            if active {
                let ax = if left { x + pad + tw + 9. } else { x + w - 16. };
                let a = if tree.ascending { -1. } else { 1. };
                self.c.stroke(
                    &[
                        (ax - 3., y + 15. - a),
                        (ax, y + 15. + 2. * a),
                        (ax + 3., y + 15. - a),
                    ],
                    BLUE,
                    1.4,
                )
            }
            if k != 8 {
                let key = if k == 7 {
                    if self.p.archive.apk {
                        2
                    } else {
                        1
                    }
                } else {
                    k
                };
                self.hit(
                    x,
                    y,
                    w,
                    BAR,
                    if tree.dex {
                        Action::DexSort(key)
                    } else {
                        Action::Sort(key)
                    },
                )
            }
        }
    }
    fn entry_icon(&mut self, n: &Node, x: f32, y: f32) {
        if n.kind == Kind::Folder {
            self.c.icon(
                if n.open { "open" } else { "folder" },
                x,
                y,
                if n.depth == 0 { MUTED } else { GOLD },
            )
        } else {
            let ext = n
                .name
                .rsplit('.')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase();
            let (icon, tint) = match ext.as_str() {
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "ico" | "bmp" => ("image", GREEN),
                "xml" => ("xml", GREEN),
                _ => (ext.as_str(), MUTED),
            };
            self.c.icon(icon, x, y, tint);
        }
    }
    fn scroll_bar(&mut self, lower: bool, start: f32, room: f32, distance: f32, off: f32) {
        if distance <= 0. || room <= 22. {
            return;
        }
        let thumb = (room * room / (room + distance)).max(20.);
        let y = start + off / distance * (room - thumb);
        self.c.round(self.l.w - 6., y, 4., thumb, 2., 0x626B77);
        self.hit(
            self.l.w - 12.,
            y,
            12.,
            thumb,
            if lower {
                Action::BottomScroll
            } else {
                Action::TopScroll
            },
        )
    }
    fn table(&mut self, tree: &Tree) {
        let l = self.l;
        let dex = tree.dex;
        let (off, start, room, range) = if dex {
            (self.p.lower, l.bottom, l.lower_room, l.max_lower)
        } else {
            (self.p.top, l.top, l.upper_room, l.max_top)
        };
        let cols = self.columns(dex);
        let items = &tree.visible;
        if items.is_empty() {
            let label = if self.p.filter.is_empty() {
                tr("没有文件", "No files")
            } else {
                tr("没有匹配的文件", "No matches")
            };
            self.c
                .text(label, 12., start + 35., l.w - 24., MUTED, 13., 0, 0.5);
        }
        for (i, &id) in items
            .iter()
            .enumerate()
            .skip((off / ROW) as usize)
            .take((room / ROW) as usize + 2)
        {
            let n = &tree.nodes[id];
            let y = start + ROW * i as f32 - off;
            if y >= start + room {
                break;
            }
            let mid = y + ROW / 2.;
            let active = if dex {
                self.p.class == Some(id)
            } else {
                self.p.selected == id
            };
            if active {
                self.c.rect(0., y, l.w, ROW, SELECT);
                self.c.rect(0., y, 3., ROW, 0x609FFA)
            }
            self.hit(
                0.,
                y.max(start),
                l.w,
                (y + ROW).min(start + room) - y.max(start),
                if dex {
                    Action::Dex(id)
                } else {
                    Action::Pick(id)
                },
            );
            let fg = if active {
                0xF0F5FF
            } else if n.external || (!dex && n.count == 0) {
                MUTED
            } else {
                FG
            };
            for col in &cols {
                let (k, x, w) = (col.key, col.x, col.w);
                if k == 0 {
                    let filtered = !dex && !self.p.filter.is_empty();
                    let level = if filtered {
                        0
                    } else {
                        n.depth.saturating_sub(dex as usize)
                    };
                    let mut px = 18. + (17. * level as f32).min((w - 90.).max(0.));
                    if !n.children.is_empty() {
                        let points = if n.open {
                            [(px - 3.5, mid - 1.5), (px, mid + 2.), (px + 3.5, mid - 1.5)]
                        } else {
                            [(px - 1.5, mid - 3.5), (px + 2., mid), (px - 1.5, mid + 3.5)]
                        };
                        self.c.stroke(&points, MUTED, 1.45)
                    }
                    px += 20.;
                    if dex {
                        if n.kind == Kind::Folder {
                            self.c.icon("folder", px, mid, MUTED)
                        } else {
                            let method = n.kind == Kind::Method;
                            self.c
                                .dot(px, mid, 7., if method { 0x443653 } else { 0x313F58 });
                            self.c.text(
                                if method { "m" } else { "C" },
                                px - 7.,
                                mid,
                                14.,
                                if method { PURPLE } else { BLUE },
                                10.,
                                1,
                                0.5,
                            );
                        }
                    } else {
                        self.entry_icon(n, px, mid)
                    }
                    px += 15.;
                    if !dex && n.index.is_some_and(|i| self.p.archive.files[i].locked) {
                        self.c.icon("lock", px + 5., mid, GOLD);
                        px += 16.;
                    }
                    let name = if filtered {
                        tree.path(id)
                    } else if n.kind == Kind::Method {
                        format!("{}()", n.name)
                    } else {
                        n.name.clone()
                    };
                    self.c.text(&name, px, mid, w - px - 10., fg, 13., 0, 0.);
                    continue;
                }
                if k == 7 {
                    let share = n.download as f64 / tree.nodes[0].download.max(1) as f64;
                    let label = if share == 1. {
                        "100%".into()
                    } else if share > 0. && share < 0.0005 {
                        "<0.1%".into()
                    } else {
                        format!("{:.1}%", share * 100.)
                    };
                    self.c.text(
                        &label,
                        x + 3.,
                        mid,
                        53.,
                        if active { fg } else { MUTED },
                        12.,
                        0,
                        1.,
                    );
                    let width = w - 81.;
                    self.c.round(
                        x + 67.,
                        mid - 4.,
                        width,
                        8.,
                        3.,
                        if active { 0x405B80 } else { 0x30343A },
                    );
                    if share > 0. {
                        self.c.round(
                            x + 67.,
                            mid - 4.,
                            (width * share as f32).max(2.),
                            8.,
                            3.,
                            if active { 0xFF9656 } else { 0xF08042 },
                        )
                    }
                    continue;
                }
                let mut tint = fg;
                let label = match k {
                    1 => human(n.packed),
                    2 => human(n.download),
                    3 => human(n.size),
                    4 => {
                        tint = match n.delta().signum() {
                            1 => 0xF69D84,
                            -1 => GREEN,
                            _ => DIM,
                        };
                        if n.kind == Kind::File && !n.previous {
                            tr("新增", "Added").to_owned()
                        } else if n.kind == Kind::File && n.index.is_none() {
                            tr("已移除", "Removed").to_owned()
                        } else {
                            delta(n.delta())
                        }
                    }
                    5 if n.defined == 0 => "—".into(),
                    5 => n.defined.to_string(),
                    6 => n.refs.to_string(),
                    8 => {
                        if !active {
                            tint = MUTED
                        }
                        n.index
                            .map(|i| compression(&self.p.archive.files[i]).to_owned())
                            .unwrap_or_default()
                    }
                    _ => continue,
                };
                self.c.text(&label, x + 6., mid, w - 19., tint, 13., 0, 1.);
            }
        }
        self.scroll_bar(dex, start, room, range, off);
        self.table_header(tree, &cols, start - BAR)
    }

    fn content(&mut self) {
        let l = self.l;
        let d = &self.p.detail;
        let mid = l.bottom + l.lower_room / 2.;
        if !d.message.is_empty() {
            let cy = if d.retry { mid - 18. } else { mid };
            if d.retry && l.lower_room >= 135. {
                self.c.icon("lock", l.w / 2., cy - 27., GOLD)
            }
            self.c
                .text(&d.message, 10., cy, l.w - 20., MUTED, 13., 0, 0.5);
            if d.retry {
                let label = tr("输入密码", "Enter password");
                let width = if label == "输入密码" { 100. } else { 133. };
                self.button(
                    Action::Password,
                    "lock",
                    label,
                    (l.w - width) / 2.,
                    cy + 35.,
                    width,
                    true,
                );
            }
        } else if let Some(img) = &d.image {
            let (iw, ih) = (img.width(), img.height());
            let z = self.c.scale;
            let k = ((l.w - 36.) * z / iw as f32)
                .min((l.lower_room - 32.) * z / ih as f32)
                .min(z);
            if k <= 0. {
                return;
            }
            let (width, height) = (iw as f32 * k, ih as f32 * k);
            let (x, y) = ((l.w * z - width) * 0.5, mid * z - height / 2.);
            if let Some(mut src) = Pixmap::new(iw, ih) {
                for (p, s) in src.pixels_mut().iter_mut().zip(img.pixels()) {
                    *p = tiny_skia::ColorU8::from_rgba(s[0], s[1], s[2], s[3]).premultiply();
                }
                let paint = PixmapPaint {
                    quality: FilterQuality::Bilinear,
                    ..Default::default()
                };
                self.c.pix.draw_pixmap(
                    0,
                    0,
                    src.as_ref(),
                    &paint,
                    Transform::from_row(k, 0., 0., k, x, y),
                    None,
                );
            }
        } else {
            let gutter = if d.kind == "HEX" {
                0.
            } else if d.lines.len() > 999 {
                54.
            } else {
                44.
            };
            if gutter > 0. {
                self.c.rect(gutter, l.bottom, 1., l.lower_room, 0x303339)
            }
            let from = ((self.p.lower / 21.) as usize).saturating_sub(1);
            let left = gutter + 14.;
            for (i, line) in d
                .lines
                .iter()
                .enumerate()
                .skip(from)
                .take((l.lower_room / 21.) as usize + 4)
            {
                let y = l.bottom + 19. + i as f32 * 21. - self.p.lower;
                if gutter > 0. {
                    self.c
                        .text(&(i + 1).to_string(), 2., y, gutter - 13., DIM, 11., 2, 1.);
                }
                self.c
                    .clip_text(left - 2., l.bottom, l.w - left - 4., l.lower_room);
                let x = left - self.p.horizontal;
                if d.kind == "JSON" || d.kind == "XML" {
                    let sep = if d.kind == "JSON" { ':' } else { '=' };
                    if let Some(pos) = line.find(sep) {
                        let w = self
                            .c
                            .text(&line[..pos + 1], x, y, 42000., BLUE, 12.5, 2, 0.);
                        self.c
                            .text(&line[pos + 1..], x + w, y, 42000., GREEN, 12.5, 2, 0.);
                    } else {
                        self.c.text(line, x, y, 42000., GOLD, 12.5, 2, 0.);
                    }
                } else {
                    self.c.text(
                        line,
                        x,
                        y,
                        42000.,
                        if d.kind == "HEX" { 0xB6C5D8 } else { FG },
                        12.5,
                        2,
                        0.,
                    );
                }
                self.c.reset();
            }
            self.scroll_bar(true, l.bottom, l.lower_room, l.max_lower, self.p.lower)
        }
    }
    fn lower(&mut self) {
        let l = self.l;
        let page = self.p;
        let y = l.split + TOOLS / 2.;
        self.c.rect(0., l.split, l.w, l.h - l.split, BG);
        if let Some(d) = &page.detail.dex {
            self.table(&d.tree)
        } else {
            self.content()
        }
        self.c.rect(0., l.split, l.w, TOOLS, HEAD);
        let mut end = l.w - 14.;
        if page.detail.dex.is_some() && l.w > 468. {
            let mapped = !page.mapping.is_empty();
            let width = if l.w < 800. {
                32.
            } else if tr("z", "e") == "z" {
                136.
            } else {
                169.
            };
            let label = if width == 32. {
                ""
            } else if mapped {
                tr("移除类名映射", "Clear class map")
            } else {
                tr("载入 ProGuard", "Load ProGuard map")
            };
            end -= width;
            self.button(Action::Mapping, "map", label, end, y, width, mapped);
            end -= 14.;
        }
        let n = &page.tree.nodes[page.selected];
        self.entry_icon(n, 22., y);
        let name = if page.detail.dex.is_none() && l.w > 650. {
            page.tree.path(page.selected)
        } else {
            n.name.clone()
        };
        let width = self
            .c
            .text(&name, 39., y, (l.w * 0.47).min(end - 38.), FG, 13., 1, 0.);
        let x = 39. + width + 16.;
        if x + 18. < end && !page.detail.summary.is_empty() {
            self.c.rect(x - 2., y - 6., 1., 12., 0x474B52);
            let short;
            let summary = if let Some(d) = page.detail.dex.as_ref().filter(|_| end - x < 346.) {
                short = format!(
                    "{} {}  ·  {} {}  ·  {} {}",
                    d.classes,
                    tr("类", "classes"),
                    d.tree.nodes[0].defined,
                    tr("定义", "def"),
                    d.methods,
                    tr("引用", "ref")
                );
                &short
            } else {
                &page.detail.summary
            };
            self.c
                .text(summary, x + 12., y, end - x - 12., MUTED, 12., 0, 0.);
        }
        self.c.rect(0., l.split - 1., l.w, 1., 0x101114);
        self.c.rect(0., l.split, l.w, 1., RULE);
        self.c
            .round((l.w - 36.) / 2., l.split - 2., 36., 4., 2., 0x575E69);
        self.hit(0., l.split - 5., l.w, 10., Action::Split);
        if !page.status.is_empty() && l.w > 95. {
            let size = (l.w - 20.).min(356.);
            let left = (l.w - size) / 2.;
            self.c.round(left, l.h - 45., size, 34., 7., 0x4E4850);
            self.c
                .round(left + 1., l.h - 44., size - 2., 32., 6., 0x322F33);
            self.c.text(
                &page.status,
                left + 14.,
                l.h - 28.,
                size - 42.,
                GOLD,
                12.,
                0,
                0.,
            );
            self.c.icon("close", left + size - 16., l.h - 28., MUTED);
            self.hit(left, l.h - 45., size, 34., Action::Hide);
        }
    }
}

fn keyboard(p: &mut Page, key: &str, l: Layout) {
    use Action::*;
    match key {
        "/" | "f" => return p.action(Find),
        "r" => return p.action(Reload),
        "Enter" if p.detail.retry => return p.action(Password),
        _ => {}
    }
    let dex = p.focus_lower && p.detail.dex.is_some();
    let (t, selected, height, off) = if let Some(d) = p.detail.dex.as_ref().filter(|_| dex) {
        (&d.tree, p.class.unwrap_or(0), l.lower_room, p.lower)
    } else {
        (&p.tree, p.selected, l.upper_room, p.top)
    };
    if t.visible.is_empty() {
        return;
    }
    let mut i = t.visible.iter().position(|&id| id == selected).unwrap_or(0);
    let n = &t.nodes[t.visible[i]];
    let pick = if dex {
        Dex(t.visible[i])
    } else {
        Pick(t.visible[i])
    };
    match key {
        "ArrowDown" => i += 1,
        "ArrowUp" => i = i.saturating_sub(1),
        "Home" => i = 0,
        "End" => i = t.visible.len() - 1,
        "PageDown" => i += ((height / ROW) as usize).saturating_sub(1).max(1),
        "PageUp" => i = i.saturating_sub(((height / ROW) as usize).saturating_sub(1).max(1)),
        "ArrowRight" if !n.children.is_empty() => {
            if !n.open {
                return p.action(pick);
            }
            i += 1
        }
        "ArrowLeft" => {
            if n.open && !n.children.is_empty() {
                return p.action(pick);
            }
            if let Some(idx) = t.visible.iter().position(|&id| id == n.parent) {
                i = idx
            }
        }
        "Enter" | "Space" | " " => return p.action(pick),
        _ => return,
    }
    i = i.min(t.visible.len() - 1);
    let dest = t.visible[i];
    let new_off = off.max((i + 1) as f32 * ROW - height).min(i as f32 * ROW);
    if dex {
        p.class = Some(dest);
        p.lower = new_off
    } else {
        p.top = new_off;
        p.select(dest)
    }
}
fn handle(p: &mut Page, event: &Value, l: Layout) {
    use Action::*;
    let num = |s: &str| event[s].as_f64().unwrap_or(0.).clamp(-100000., 100000.) as f32;
    let (x, y) = (num("x"), num("y"));
    match event["type"].as_str().unwrap_or_default() {
        "key" => keyboard(p, event["key"].as_str().unwrap_or(""), l),
        "wheel" if y < l.split => p.top = (p.top + num("dy")).clamp(0., l.max_top),
        "wheel" => {
            let shift = event["modifiers"]
                .as_array()
                .is_some_and(|m| m.iter().any(|s| s == "shift"));
            if !shift {
                p.lower = (p.lower + num("dy")).clamp(0., l.max_lower)
            }
            let dx = if shift && num("dx") == 0. {
                num("dy")
            } else {
                num("dx")
            };
            p.horizontal = (p.horizontal + dx)
                .clamp(0., (p.detail.max_width as f32 * 7.7 - l.w + 85.).max(0.));
        }
        "down" if event["button"] == "left" => {
            if let Some(&(_, _, _, _, a)) = p
                .hits
                .iter()
                .rev()
                .find(|&&(a, b, w, h, _)| x >= a && x < a + w && y >= b && y < b + h)
            {
                match a {
                    Split => p.drag = Some((a, y, l.split)),
                    TopScroll => p.drag = Some((a, y, p.top)),
                    BottomScroll => p.drag = Some((a, y, p.lower)),
                    _ => p.action(a),
                }
            }
        }
        "move" | "up" => {
            if let Some((action, start, initial)) = p.drag {
                let move_thumb = |room: f32, distance: f32| {
                    (initial
                        + (y - start) * distance
                            / (room - (room * room / (room + distance)).max(20.)).max(1.))
                    .clamp(0., distance)
                };
                match action {
                    Split => p.fraction = ((initial + y - start) / l.h).clamp(0.18, 0.9),
                    TopScroll => p.top = move_thumb(l.upper_room, l.max_top),
                    BottomScroll => p.lower = move_thumb(l.lower_room, l.max_lower),
                    _ => {}
                }
            }
            if event["type"] == "up" {
                p.drag = None
            }
        }
        "cancel" => p.drag = None,
        _ => {}
    }
}
pub fn render(p: &mut Page, c: &mut PaintBox<'_>, events: &[Value]) {
    for event in events.iter().take(260) {
        handle(p, event, Layout::new(p, c.w, c.h))
    }
    let l = Layout::new(p, c.w, c.h);
    p.top = p.top.clamp(0., l.max_top);
    p.lower = p.lower.clamp(0., l.max_lower);
    let mut s = Screen {
        p,
        c,
        l,
        hits: Vec::new(),
    };
    s.table(&p.tree);
    s.banner();
    s.lower();
    p.hits = s.hits;
}
