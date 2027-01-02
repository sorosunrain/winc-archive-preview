//! The Winc canvas is a top-down RGBA buffer. All layout uses logical pixels.
use ab_glyph::{Font, FontVec, VariableFont};
use std::{collections::HashMap, fs};
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform,
};

// Named UI inks switch with the host. Archive image pixels bypass this palette.
#[derive(Clone, Copy)]
pub struct Ink(u32, u32);
impl Ink {
    fn rgb(self, dark: bool) -> u32 {
        if dark {
            self.0
        } else {
            self.1
        }
    }
}

pub const BG: Ink = Ink(0x202226, 0xFFFFFF);
pub const HEAD: Ink = Ink(0x25282D, 0xF7F9FC);
pub const COL: Ink = Ink(0x2B2E34, 0xEFF2F7);
pub const RULE: Ink = Ink(0x393D45, 0xD5DBE5);
pub const FG: Ink = Ink(0xE3E6EC, 0x202833);
pub const MUTED: Ink = Ink(0xABB2BE, 0x49596C);
pub const DIM: Ink = Ink(0x8E96A3, 0x59667A);
pub const BLUE: Ink = Ink(0x82B3FF, 0x1255AC);
pub const GREEN: Ink = Ink(0x70D6A4, 0x096B49);
pub const GOLD: Ink = Ink(0xE9B970, 0x895300);
pub const PURPLE: Ink = Ink(0xC399ED, 0x7243A3);
pub const SELECT: Ink = Ink(0x2C466E, 0xDBEAFF);
pub const SELECT_TEXT: Ink = Ink(0xF0F5FF, 0x11396A);
pub const ACCENT: Ink = Ink(0x609FFA, 0x2466C6);
pub const BUTTON: Ink = Ink(0x303339, 0xFFFFFF);
pub const BUTTON_EDGE: Ink = Ink(0x484D55, 0xC7D0DC);
pub const ACTIVE_EDGE: Ink = Ink(0x426493, 0x98BAE8);
pub const ACTIVE: Ink = Ink(0x2C405D, 0xE3EFFF);
pub const APK_BADGE: Ink = Ink(0x2E403D, 0xD9F3E9);
pub const ZIP_BADGE: Ink = Ink(0x403B32, 0xFFF0D6);
pub const METHOD_BADGE: Ink = Ink(0x443653, 0xF0E7FF);
pub const THUMB: Ink = Ink(0x626B77, 0x8B98AB);
pub const ACTIVE_TRACK: Ink = Ink(0x405B80, 0xBED4F1);
pub const TRACK: Ink = Ink(0x30343A, 0xE5EAF1);
pub const METER: Ink = Ink(0xF08042, 0xC05D1C);
pub const INCREASE: Ink = Ink(0xF69D84, 0xB53F25);
pub const HEX: Ink = Ink(0xB6C5D8, 0x304A66);

struct Mask {
    x: i32,
    y: i32,
    w: usize,
    alpha: Vec<u8>,
    adv: f32,
}
pub struct Fonts {
    faces: Vec<FontVec>,
    glyphs: HashMap<(char, i32, u8), Mask>,
}
fn font(files: &[&str]) -> Option<FontVec> {
    files
        .iter()
        .find_map(|p| FontVec::try_from_vec(fs::read(p).ok()?).ok())
}
impl Fonts {
    pub fn load() -> anyhow::Result<Self> {
        let normal = [
            "/System/Library/Fonts/SFNS.ttf",
            "C:/Windows/Fonts/segoeui.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/liberation2/LiberationSans-Regular.ttf",
        ];
        let code = [
            "/System/Library/Fonts/SFNSMono.ttf",
            "/System/Library/Fonts/Menlo.ttc",
            "C:/Windows/Fonts/consola.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        ];
        let cjk = [
            "/System/Library/Fonts/Hiragino Sans GB.ttc",
            "/System/Library/Fonts/STHeiti Light.ttc",
            "C:/Windows/Fonts/msyh.ttc",
            "C:/Windows/Fonts/simsun.ttc",
            "C:/Windows/Fonts/YuGothM.ttc",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
        ];
        let mut faces = Vec::new();
        for (candidates, weight) in [
            (&normal[..], 430.),
            (&normal[..], 610.),
            (&code[..], 410.),
            (&cjk[..], 430.),
        ] {
            if let Some(mut f) = font(candidates).or_else(|| font(&normal)) {
                f.set_variation(b"wght", weight);
                faces.push(f);
            }
        }
        anyhow::ensure!(faces.len() == 4, "Missing font");
        Ok(Self {
            faces,
            glyphs: HashMap::new(),
        })
    }
    fn glyph(&mut self, ch: char, size: f32, style: u8) -> &Mask {
        let quant = (size * 4.).round() as i32;
        let faces = &self.faces;
        self.glyphs.entry((ch, quant, style)).or_insert_with(|| {
            let mut f = &faces[style as usize];
            if f.glyph_id(ch).0 == 0 {
                f = &faces[3]
            }
            let em = f.units_per_em().unwrap_or(1000.);
            let unit = quant as f32 / (4. * em);
            let id = f.glyph_id(ch);
            let adv = f.h_advance_unscaled(id) * unit;
            let glyph = id.with_scale(f.height_unscaled() * unit);
            if let Some(outline) = f.outline_glyph(glyph) {
                let bounds = outline.px_bounds();
                let (w, h) = (bounds.width() as usize, bounds.height() as usize);
                if w * h > 0 && w * h < 1000000 {
                    let mut mask = vec![0; w * h];
                    outline.draw(|x, y, a| {
                        mask[x as usize + y as usize * w] = (255. * a.min(1.)) as u8
                    });
                    return Mask {
                        x: bounds.min.x as i32,
                        y: bounds.min.y as i32,
                        w,
                        alpha: mask,
                        adv,
                    };
                }
            }
            Mask {
                x: 0,
                y: 0,
                w: 1,
                alpha: vec![],
                adv,
            }
        })
    }
}

pub struct PaintBox<'a> {
    pub w: f32,
    pub h: f32,
    pub pix: Pixmap,
    pub scale: f32,
    dark: bool,
    fonts: &'a mut Fonts,
    clip: [i32; 4],
}
fn paint(tint: u32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8((tint >> 16) as u8, (tint >> 8) as u8, tint as u8, 255);
    p.anti_alias = true;
    p
}
impl<'a> PaintBox<'a> {
    pub fn new(w: u32, h: u32, z: f32, dark: bool, fonts: &'a mut Fonts) -> Option<Self> {
        if fonts.glyphs.len() > 5000 {
            fonts.glyphs.clear()
        }
        let mut pix = Pixmap::new(w, h)?;
        let [_, r, g, b] = BG.rgb(dark).to_be_bytes();
        pix.fill(Color::from_rgba8(r, g, b, 255));
        Some(Self {
            w: w as f32 / z,
            h: h as f32 / z,
            pix,
            scale: z,
            dark,
            fonts,
            clip: [0, 0, w as i32, h as i32],
        })
    }
    fn transform(&self) -> Transform {
        Transform::from_scale(self.scale, self.scale)
    }
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Ink) {
        if let Some(r) = Rect::from_xywh(x, y, w, h) {
            // Axis-aligned rules can land between pixels at fractional widths.
            // Snap them to the grid instead of rasterizing an antialiased hairline.
            let mut solid = paint(c.rgb(self.dark));
            solid.anti_alias = false;
            self.pix.fill_rect(r, &solid, self.transform(), None)
        }
    }
    pub fn round(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Ink) {
        if w <= 0. || h <= 0. {
            return;
        }
        let r = r.min(w / 2.).min(h / 2.);
        let mut b = PathBuilder::new();
        b.move_to(x + r, y);
        b.line_to(x + w - r, y);
        b.quad_to(x + w, y, x + w, y + r);
        b.line_to(x + w, y + h - r);
        b.quad_to(x + w, y + h, x + w - r, y + h);
        b.line_to(x + r, y + h);
        b.quad_to(x, y + h, x, y + h - r);
        b.line_to(x, y + r);
        b.quad_to(x, y, x + r, y);
        b.close();
        if let Some(path) = b.finish() {
            self.pix.fill_path(
                &path,
                &paint(c.rgb(self.dark)),
                FillRule::Winding,
                self.transform(),
                None,
            )
        }
    }
    pub fn dot(&mut self, x: f32, y: f32, r: f32, c: Ink) {
        if let Some(path) = PathBuilder::from_circle(x, y, r) {
            self.pix.fill_path(
                &path,
                &paint(c.rgb(self.dark)),
                FillRule::Winding,
                self.transform(),
                None,
            )
        }
    }
    pub fn stroke(&mut self, points: &[(f32, f32)], c: Ink, width: f32) {
        let mut b = PathBuilder::new();
        b.move_to(points[0].0, points[0].1);
        for &(x, y) in &points[1..] {
            b.line_to(x, y)
        }
        let pen = Stroke {
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        if let Some(path) = b.finish() {
            self.pix.stroke_path(
                &path,
                &paint(c.rgb(self.dark)),
                &pen,
                self.transform(),
                None,
            )
        }
    }
    pub fn clip_text(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let z = self.scale;
        self.clip = [
            (x * z).max(0.) as i32,
            (y * z).max(0.) as i32,
            ((x + w) * z).min(self.pix.width() as f32) as i32,
            ((y + h) * z).min(self.pix.height() as f32) as i32,
        ]
    }
    pub fn reset(&mut self) {
        self.clip = [0, 0, self.pix.width() as i32, self.pix.height() as i32]
    }
    #[allow(
        clippy::too_many_arguments,
        reason = "Immediate-mode primitive with explicit geometry and style"
    )]
    pub fn text(
        &mut self,
        s: &str,
        x: f32,
        y: f32,
        width: f32,
        color: Ink,
        pt: f32,
        style: u8,
        align: f32,
    ) -> f32 {
        if width <= 2. || s.is_empty() {
            return 0.;
        }
        let z = self.scale;
        let size = pt * z;
        let max = width * z;
        let mut chars = Vec::new();
        let mut len = 0.;
        let base = (y * z + size * 0.35).round() as i32;
        for ch in s.chars().take(4096) {
            let adv = self.fonts.glyph(ch, size, style).adv;
            if len + adv > max {
                let ell = self.fonts.glyph('…', size, style).adv;
                while len + ell > max && !chars.is_empty() {
                    let (_, a) = chars.pop().unwrap();
                    len -= a
                }
                if ell <= max {
                    chars.push(('…', ell));
                    len += ell
                }
                break;
            }
            chars.push((ch, adv));
            len += adv;
        }
        let mut start = x * z + (max - len).max(0.) * align;
        let width = self.pix.width() as usize;
        let buf = self.pix.data_mut();
        let color = color.rgb(self.dark);
        let rgb = [(color >> 16) & 255, (color >> 8) & 255, color & 255];
        let [x0, y0, x1, y1] = self.clip;
        for (ch, adv) in chars {
            let mask = self.fonts.glyph(ch, size, style);
            let x = start.round() as i32 + mask.x;
            let y = base + mask.y;
            start += adv;
            let a = (x0 - x).max(0) as usize;
            let b = (x1 - x).max(0).min(mask.w as i32) as usize;
            if a >= b {
                continue;
            }
            for (j, line) in mask.alpha.chunks_exact(mask.w).enumerate() {
                let yy = y + j as i32;
                if yy < y0 || yy >= y1 {
                    continue;
                }
                let mut dest = ((yy as usize) * width + (x + a as i32) as usize) * 4;
                for &coverage in &line[a..b] {
                    let opacity = coverage as u32;
                    for k in 0..3 {
                        buf[dest + k] =
                            ((buf[dest + k] as u32 * (255 - opacity) + rgb[k] * opacity + 127)
                                / 255) as u8
                    }
                    dest += 4;
                }
            }
        }
        len / z
    }
    pub fn icon(&mut self, kind: &str, x: f32, y: f32, tint: Ink) {
        let path = |s: &mut Self, p: &[(f32, f32)]| {
            let points: Vec<_> = p.iter().map(|(a, b)| (x + a, y + b)).collect();
            s.stroke(&points, tint, 1.35);
        };
        match kind {
            "folder" | "open" => {
                if kind == "open" {
                    self.round(x - 7., y - 4., 14., 9., 1.5, tint)
                }
                path(
                    self,
                    &[
                        (-7., 4.),
                        (-7., -5.),
                        (-2., -5.),
                        (0., -3.5),
                        (7., -3.5),
                        (7., 5.),
                        (-7., 5.),
                        (-7., 4.),
                    ],
                );
                path(self, &[(-6., -1.), (6., -1.)]);
            }
            "search" => {
                self.dot(x - 1., y - 1., 5.6, tint);
                self.dot(x - 1., y - 1., 4.1, HEAD);
                path(self, &[(2.5, 2.5), (6., 6.)])
            }
            "compare" => {
                path(
                    self,
                    &[(-4., 2.), (-6., 2.), (-6., -6.), (2., -6.), (2., -4.)],
                );
                path(
                    self,
                    &[(-2., -2.), (6., -2.), (6., 6.), (-2., 6.), (-2., -2.)],
                )
            }
            "reload" => {
                let pts: Vec<_> = (0..23)
                    .map(|i| {
                        let theta = (i as f32 * 14. - 26.).to_radians();
                        (theta.cos() * 5.4, theta.sin() * 5.4)
                    })
                    .collect();
                path(self, &pts);
                path(self, &[(0., -8.), (1., -5.), (-2., -3.)])
            }
            "close" => {
                path(self, &[(-4., -4.), (4., 4.)]);
                path(self, &[(-4., 4.), (4., -4.)])
            }
            "lock" | "unlocked" => {
                self.round(x - 4.5, y - 1., 9., 7., 1.4, tint);
                let extra = if kind == "lock" { -2. } else { -4. };
                path(
                    self,
                    &[
                        (-2.7, 0.),
                        (-2.7, -4.),
                        (-1.5, -5.8),
                        (1.5, -5.8),
                        (2.7, -4.),
                        (2.7, extra),
                    ],
                );
                self.dot(x, y + 2., 0.9, HEAD)
            }
            "dex" => {
                self.round(x - 5., y - 5., 10., 10., 2., BLUE);
                self.round(x - 3.7, y - 3.7, 7.4, 7.4, 1., HEAD);
                self.rect(x - 2., y - 2., 4., 4., BLUE);
                for a in [-3., 0., 3.] {
                    for b in [-1., 1.] {
                        path(self, &[(b * 5., a), (b * 6.5, a)]);
                        path(self, &[(a, b * 5.), (a, b * 6.5)])
                    }
                }
            }
            "xml" => {
                path(self, &[(-4., -3.), (-7., 0.), (-4., 3.)]);
                path(self, &[(4., -3.), (7., 0.), (4., 3.)]);
                path(self, &[(1.5, -5.), (-1.5, 5.)])
            }
            "json" | "rs" | "js" | "ts" | "py" | "swift" | "kt" => {
                self.text("{}", x - 10., y, 20., PURPLE, 13., 2, 0.5);
            }
            "image" => {
                path(
                    self,
                    &[(-7., -5.), (7., -5.), (7., 5.), (-7., 5.), (-7., -5.)],
                );
                path(self, &[(-6., 4.), (-2., 0.), (0., 2.), (3., -1.), (6., 3.)]);
                self.dot(x - 3., y - 2.5, 1., tint)
            }
            "map" => {
                path(self, &[(-6., -4.), (6., -4.)]);
                path(self, &[(-6., 0.), (1., 0.)]);
                path(self, &[(-6., 4.), (-1., 4.)]);
                path(self, &[(1., 3.), (3., 5.), (7., 0.)])
            }
            "zip" | "apk" => {
                self.round(x - 7., y - 9., 14., 18., 2., GOLD);
                self.round(x - 5.6, y - 7.6, 11.2, 15.2, 1., HEAD);
                for i in 0..5 {
                    self.rect(
                        x - 2. + (i % 2) as f32 * 2.,
                        y - 7. + i as f32 * 1.8,
                        2.,
                        1.5,
                        GOLD,
                    )
                }
                self.round(x - 1.7, y + 2.5, 3.4, 3., 1., GOLD)
            }
            _ => {
                path(
                    self,
                    &[
                        (-5., -6.),
                        (1., -6.),
                        (5., -2.),
                        (5., 6.),
                        (-5., 6.),
                        (-5., -6.),
                    ],
                );
                path(self, &[(-2.5, 0.), (2., 0.)]);
                path(self, &[(-2.5, 3.), (2., 3.)])
            }
        }
    }
}
