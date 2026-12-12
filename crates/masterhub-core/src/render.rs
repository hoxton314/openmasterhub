//! Renders key and dial faces to the baseline JPEGs the modules decode.

use std::f32::consts::{PI, TAU};
use std::path::{Path, PathBuf};
use std::time::Duration;

use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use anyhow::{Context, Result};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{AnimationDecoder, DynamicImage, Rgb, RgbImage, RgbaImage};
use masterhub_proto::Rgb as Color;

use crate::config::{Face, ImageFit};
use crate::ipc::Status;

/// Size of a keypad key image.
pub const KEY_SIZE: u32 = 72;
/// Size of the dial image.
pub const DIAL_SIZE: u32 = 240;

/// Live data for a widget, produced by the service.
#[derive(Debug, Clone, PartialEq)]
pub enum LiveData {
    /// A 0..=1 value drawn as a ring, e.g. CPU load.
    Gauge { fraction: f32, text: String, caption: String },
    /// Plain text, e.g. a clock.
    Text { text: String, caption: Option<String> },
    /// Now playing.
    Media { title: String, artist: String, art: Option<RgbaImage> },
    /// A Claude Code session: its name and the mascot in the pose of its status, on a
    /// background tinted with the status `color`. `frame` advances the working animation and
    /// flashes the attention background (odd = dim). `above`/`below`: the colour of a small
    /// arrow in the corner when more sessions are scrolled off that way. `checked`: finished
    /// and already looked at, drawn faded.
    Session { name: String, status: Status, color: Color, frame: u32, checked: bool, above: Option<Color>, below: Option<Color> },
    /// A dial card on a profile or setup switch, and the dial picker: a small `caption`
    /// ("SETUP"), the `name`, a `sub` line, inside a ring in the setup colour.
    Card { caption: String, name: String, sub: String, ring: Color },
    /// A status that is on or off, e.g. OBS recording: like `Text`, on a background of `lit`
    /// while on and in dimmed text while off.
    Lamp { text: String, caption: Option<String>, lit: Option<Color> },
}

/// A decoded image or animation from a face's `image` path.
pub enum Picture {
    Still(RgbaImage),
    Animated(Vec<(RgbaImage, Duration)>),
}

/// Load a picture fitted into the screen; GIFs with more than one frame become animations.
pub fn load_picture(path: &Path, size: u32) -> Result<Picture> {
    load_picture_as(path, size, ImageFit::Fit)
}

/// Load a picture placed as `how` (a face's `fit`).
pub fn load_picture_as(path: &Path, size: u32, how: ImageFit) -> Result<Picture> {
    let fit = |img: DynamicImage, size: u32| place(img, size, how);
    let is_gif = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif"));
    if is_gif {
        let file = std::io::BufReader::new(std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?);
        let frames = image::codecs::gif::GifDecoder::new(file)?.into_frames().collect_frames()?;
        if frames.len() > 1 {
            return Ok(Picture::Animated(
                frames
                    .into_iter()
                    .map(|f| {
                        let (num, den) = f.delay().numer_denom_ms();
                        // Browsers treat delays under 20 ms as 100 ms; do the same.
                        let ms = num.checked_div(den).filter(|&ms| ms > 20).unwrap_or(100);
                        (fit(DynamicImage::ImageRgba8(f.into_buffer()), size), Duration::from_millis(ms as u64))
                    })
                    .collect(),
            ));
        }
    }
    let img = image::open(path).with_context(|| format!("loading {}", path.display()))?;
    Ok(Picture::Still(fit(img, size)))
}

/// Scale (or crop) an image for a `size`² screen.
fn place(img: DynamicImage, size: u32, how: ImageFit) -> RgbaImage {
    match how {
        ImageFit::Fit => img.resize(size, size, FilterType::Lanczos3).to_rgba8(),
        ImageFit::Fill => img.resize_to_fill(size, size, FilterType::Lanczos3).to_rgba8(),
        ImageFit::Center => {
            let (w, h) = (img.width().min(size), img.height().min(size));
            img.crop_imm((img.width() - w) / 2, (img.height() - h) / 2, w, h).to_rgba8()
        }
    }
}

pub struct Renderer {
    font: Option<FontVec>,
}

impl Renderer {
    pub fn new(font: Option<&Path>) -> Self {
        let path = font.map(Path::to_owned).or_else(find_default_font);
        let font = path.as_deref().and_then(|p| match std::fs::read(p).ok().and_then(|d| FontVec::try_from_vec(d).ok()) {
            Some(f) => Some(f),
            None => {
                log::warn!("could not load font {}; labels disabled", p.display());
                None
            }
        });
        if path.is_none() {
            log::warn!("no font found; labels disabled (set `font` in the config)");
        }
        Self { font }
    }

    /// Render a face to RGB pixels. `picture` is the (current frame of the) face's image.
    pub fn render_rgb(&self, face: &Face, size: u32, picture: Option<&RgbaImage>, live: Option<&LiveData>) -> RgbImage {
        let bg = face.background.map(|c| c.0).unwrap_or(Color::new(0, 0, 0));
        let fg = face.text_color.map(|c| c.0).unwrap_or(Color::new(255, 255, 255));
        let mut img = RgbImage::from_pixel(size, size, Rgb([bg.r, bg.g, bg.b]));
        let s = size as f32;

        match live {
            Some(LiveData::Gauge { fraction, text, caption }) => {
                let accent = face.background.map(|_| fg).unwrap_or(gauge_color(*fraction));
                draw_ring(&mut img, *fraction, accent);
                self.text(&mut img, text, s * 0.47, s * 0.26, s * 0.62, fg);
                let caption = face.label.as_deref().unwrap_or(caption);
                self.text(&mut img, caption, s * 0.70, s * 0.12, s * 0.5, dim(fg));
            }
            Some(LiveData::Text { text, caption }) => {
                let caption = face.label.as_deref().or(caption.as_deref());
                let y = if caption.is_some() { s * 0.42 } else { s * 0.5 };
                self.text(&mut img, text, y, s * 0.34, s * 0.9, fg);
                if let Some(c) = caption {
                    self.text(&mut img, c, s * 0.75, s * 0.15, s * 0.85, dim(fg));
                }
            }
            Some(LiveData::Lamp { text, caption, lit }) => {
                let fg = match lit {
                    Some(c) => {
                        let back = mix(bg, *c, 0.85);
                        img = RgbImage::from_pixel(size, size, Rgb([back.r, back.g, back.b]));
                        Color::new(255, 255, 255)
                    }
                    None => dim(fg),
                };
                let caption = face.label.as_deref().or(caption.as_deref());
                let y = if caption.is_some() { s * 0.42 } else { s * 0.5 };
                self.text(&mut img, text, y, s * 0.3, s * 0.9, fg);
                if let Some(c) = caption {
                    self.text(&mut img, c, s * 0.75, s * 0.15, s * 0.85, dim(fg));
                }
            }
            Some(LiveData::Media { title, artist, art }) => {
                if let Some(art) = art {
                    let cover = image::imageops::resize(art, size, size, FilterType::Triangle);
                    blend_over(&mut img, &cover, 0, 0, 1.0);
                    darken_bottom(&mut img);
                }
                if size == DIAL_SIZE {
                    // Round screen: the title may wrap to two lines, and both sit higher, where
                    // the circle is wider.
                    let sizes = [s * 0.12, s * 0.108, s * 0.096];
                    self.text_block(&mut img, title, s * 0.61, &sizes, 3, Some(s * 0.67), fg);
                    self.text(&mut img, artist, s * 0.83, s * 0.09, s * 0.9, dim(fg));
                } else {
                    self.text(&mut img, title, s * 0.72, s * 0.15, s * 0.9, fg);
                    self.text(&mut img, artist, s * 0.87, s * 0.11, s * 0.9, dim(fg));
                }
            }
            Some(LiveData::Session { name, status, color, frame, checked, above, below }) => {
                let tint = match status {
                    Status::Attention if frame % 2 == 1 => 0.2,
                    Status::Attention => 0.5,
                    _ if *checked => 0.12,
                    _ => 0.4,
                };
                let fg = if *checked { dim(dim(fg)) } else { fg };
                let back = mix(bg, *color, tint);
                img = RgbImage::from_pixel(size, size, Rgb([back.r, back.g, back.b]));
                // Checked: the mascot fades into the background.
                let fade = if *checked { 0.55 } else { 0.0 };
                draw_mascot(&mut img, mascot(*status, *frame), s * 0.05, s * 0.6, back, fade);
                self.two_lines(&mut img, name, s * 0.83, s * 0.15, s * 0.92, fg);
                if let Some(c) = above {
                    draw_arrow(&mut img, true, *c);
                }
                if let Some(c) = below {
                    draw_arrow(&mut img, false, *c);
                }
            }
            Some(LiveData::Card { caption, name, sub, ring }) => {
                img = RgbImage::from_pixel(size, size, Rgb([0, 0, 0]));
                draw_circle(&mut img, *ring);
                let white = Color::new(255, 255, 255);
                self.text(&mut img, &caption.to_uppercase(), s * 0.31, s * 0.075, s * 0.6, dim(white));
                self.two_lines(&mut img, name, s * 0.5, s * 0.15, s * 0.72, white);
                self.text(&mut img, sub, s * 0.69, s * 0.065, s * 0.66, dim(white));
            }
            None => {
                let over = face.label_over_image == Some(true) && face.label.is_some();
                if let Some(pic) = picture {
                    let (x, y) = ((size.saturating_sub(pic.width())) / 2, (size.saturating_sub(pic.height())) / 2);
                    if over {
                        blend_over(&mut img, pic, x, y, 1.0);
                        darken_bottom(&mut img);
                    } else if face.label.is_some() {
                        // Shrink the picture to leave room for the label underneath.
                        let small = image::imageops::resize(pic, size * 2 / 3, size * 2 / 3, FilterType::Triangle);
                        blend_over(&mut img, &small, (size - small.width()) / 2, size / 12, 1.0);
                    } else {
                        blend_over(&mut img, pic, x, y, 1.0);
                    }
                }
                if let Some(label) = &face.label {
                    let y = if picture.is_some() { s * 0.86 } else { s * 0.5 };
                    if picture.is_some() {
                        self.text(&mut img, label, y, s * 0.2, s * 0.9, fg);
                    } else {
                        // A label alone: as large as fits in up to three lines, never tiny.
                        let sizes = [s * 0.28, s * 0.24, s * 0.21, s * 0.19];
                        self.text_block(&mut img, label, y, &sizes, 3, None, fg);
                    }
                }
            }
        }
        img
    }

    /// Render and encode as the baseline JFIF JPEG the modules expect, turned clockwise by
    /// `turn` degrees (0/90/180/270) so it reads upright on a rotated module.
    pub fn render(&self, face: &Face, size: u32, picture: Option<&RgbaImage>, live: Option<&LiveData>, turn: u16) -> Result<Vec<u8>> {
        let img = self.render_rgb(face, size, picture, live);
        let img = match turn % 360 {
            90 => image::imageops::rotate90(&img),
            180 => image::imageops::rotate180(&img),
            270 => image::imageops::rotate270(&img),
            _ => img,
        };
        let mut out = Vec::new();
        JpegEncoder::new_with_quality(&mut out, 85).encode_image(&img)?;
        Ok(out)
    }

    /// `text` kept readable: the largest of `sizes` (largest first) at which it fits in one to
    /// `max_lines` lines centred on `center_y` (on the dial, inside the circle); at the smallest
    /// size, `max_lines` lines with the last cut by `…`. Never smaller than that. `bottom`: the
    /// lowest a line may sit, so a long block grows upward instead.
    #[allow(clippy::too_many_arguments)]
    fn text_block(&self, img: &mut RgbImage, text: &str, center_y: f32, sizes: &[f32], max_lines: usize, bottom: Option<f32>, fg: Color) {
        let text = text.trim();
        if self.font.is_none() || text.is_empty() || sizes.is_empty() {
            return;
        }
        let s = img.width() as f32;
        let place = |px: f32, n: usize| {
            let step = px * 1.05;
            let span = step * (n as f32 - 1.0);
            let top = (center_y - span / 2.0).min(bottom.map_or(f32::MAX, |b| b - span));
            // The narrowest of the lines' widths, so every line fits wherever it lands.
            let limit = (0..n).map(|i| line_limit(img, top + step * i as f32, px, s * 0.9)).fold(f32::MAX, f32::min);
            (top, step, limit)
        };
        // Lines that break only between words (or after `/` or `-`), unless a word is too long
        // for any line.
        let tidy = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ").replace("/ ", "/").replace("- ", "-");
        let words = tidy(text);
        let whole_words = |lines: &[String]| tidy(&lines.join(" ")) == words;
        // Split a word only if some word is too wide for a line even at the smallest size;
        // otherwise a label too long for `max_lines` keeps whole words and ends in `…`.
        let smallest = sizes[sizes.len() - 1];
        let (_, _, narrowest) = place(smallest, 1);
        let split_words = text.split_whitespace().any(|w| self.measure(w, smallest) > narrowest);
        let mut chosen = None;
        'search: for &px in sizes {
            for n in 1..=max_lines {
                let (top, step, limit) = place(px, n);
                let lines = wrap_with(text, n, !split_words, |t| self.measure(t, px) <= limit);
                if !lines.last().is_some_and(|l| l.ends_with('…')) && (split_words || whole_words(&lines)) {
                    chosen = Some((lines, px, top, step));
                    break 'search;
                }
            }
        }
        let (lines, px, top, step) = chosen.unwrap_or_else(|| {
            let px = sizes[sizes.len() - 1];
            let (top, step, limit) = place(px, max_lines);
            (wrap_with(text, max_lines, !split_words, |t| self.measure(t, px) <= limit), px, top, step)
        });
        for (i, line) in lines.iter().enumerate() {
            self.text(img, line, top + step * i as f32, px, s * 0.9, fg);
        }
    }

    /// Width of `text` at `px`.
    fn measure(&self, text: &str, px: f32) -> f32 {
        let Some(font) = &self.font else { return 0.0 };
        let f = font.as_scaled(PxScale::from(px));
        text.chars().map(|c| f.h_advance(f.glyph_id(c))).sum()
    }

    /// Draw `text` word-wrapped into at most two lines of `px` centred around `center_y`; a
    /// single line may shrink a little first, the second line ends in `…` if cut.
    fn two_lines(&self, img: &mut RgbImage, text: &str, center_y: f32, px: f32, max_width: f32, fg: Color) {
        let text = text.trim();
        if self.font.is_none() || text.is_empty() {
            return;
        }
        // One line if it fits at 80% of `px` (on the dial: inside the circle at that height),
        // else two: wrapping beats shrinking a long title until it can't be read.
        let single = center_y - px * 0.1;
        if self.measure(text, px * 0.8) <= line_limit(img, single, px * 0.8, max_width) {
            self.text(img, text, single, px, max_width, fg);
            return;
        }
        let lines = wrap(text, 2, |t| self.measure(t, px) <= max_width);
        let step = px * 1.05;
        let top = center_y - step * (lines.len() as f32 - 1.0) / 2.0;
        for (i, line) in lines.iter().enumerate() {
            self.text(img, line, top + step * i as f32, px, max_width, fg);
        }
    }

    /// Draw `text` centred at `center_y`, starting at `px` and shrinking to fit `max_width`.
    /// The dial's screen is round: there a line also stays inside the circle at its height,
    /// shrinks no further than 80% of `px` (so it stays readable), and is cut with `…` if it
    /// still does not fit.
    fn text(&self, img: &mut RgbImage, text: &str, center_y: f32, px: f32, max_width: f32, fg: Color) {
        let Some(font) = &self.font else { return };
        let width = img.width() as f32;
        let round = is_round(img);
        let limit = |px: f32| line_limit(img, center_y, px, max_width);
        let floor = if round { (px * 0.8).max(7.0) } else { 7.0 };
        let mut px = px;
        while self.measure(text, px) > limit(px) && px > floor {
            px -= 1.0;
        }
        let cut;
        let text = if round && self.measure(text, px) > limit(px) {
            cut = wrap(text, 1, |t| self.measure(t, px) <= limit(px)).into_iter().next().unwrap_or_default();
            cut.as_str()
        } else {
            text
        };
        let measure = |px: f32| self.measure(text, px);
        let scaled = font.as_scaled(PxScale::from(px));
        let baseline = center_y + (scaled.ascent() + scaled.descent()) / 2.0;
        let mut x = (width - measure(px)) / 2.0;
        for c in text.chars() {
            let id = scaled.glyph_id(c);
            let glyph = id.with_scale_and_position(px, ab_glyph::point(x, baseline));
            x += scaled.h_advance(id);
            let Some(outline) = font.outline_glyph(glyph) else { continue };
            let b = outline.px_bounds();
            outline.draw(|gx, gy, cov| {
                let (ix, iy) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                if ix < 0 || iy < 0 || ix as u32 >= img.width() || iy as u32 >= img.height() {
                    return;
                }
                let d = img.get_pixel_mut(ix as u32, iy as u32);
                let a = cov.clamp(0.0, 1.0);
                for (ch, v) in [fg.r, fg.g, fg.b].into_iter().enumerate() {
                    d[ch] = (v as f32 * a + d[ch] as f32 * (1.0 - a)) as u8;
                }
            });
        }
    }
}

/// The dial's screen is round; keys are square.
fn is_round(img: &RgbImage) -> bool {
    img.width() == DIAL_SIZE && img.height() == DIAL_SIZE
}

/// The width a line `px` tall at `center_y` may use: `max_width`, and on the round dial no
/// wider than the circle there.
fn line_limit(img: &RgbImage, center_y: f32, px: f32, max_width: f32) -> f32 {
    if is_round(img) { max_width.min(round_width(img.width() as f32, center_y, px)) } else { max_width }
}

/// Space kept between text and the rim of the round dial screen.
const DIAL_MARGIN: f32 = 8.0;

/// The width a line `px` tall, centred at `center_y`, can use on a round screen `size` across:
/// the circle's width at the line's edge nearer the rim, less a margin each side.
fn round_width(size: f32, center_y: f32, px: f32) -> f32 {
    let r = size / 2.0;
    let dy = ((center_y - r).abs() + px / 2.0).min(r);
    (2.0 * (r * r - dy * dy).sqrt() - 2.0 * DIAL_MARGIN).max(0.0)
}

/// Split `text` into at most `max_lines` lines that `fits`, breaking at spaces (or inside a
/// word too long for a line); the last line ends in `…` when text is left over.
fn wrap(text: &str, max_lines: usize, fits: impl Fn(&str) -> bool) -> Vec<String> {
    wrap_with(text, max_lines, false, fits)
}

/// `wrap`; `whole_words`: always break after the last space, `/` or `-` that fits, however
/// short that leaves the line (a word is still split if it is longer than a line).
fn wrap_with(text: &str, max_lines: usize, whole_words: bool, fits: impl Fn(&str) -> bool) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut rest: Vec<char> = text.chars().collect();
    while !rest.is_empty() && lines.len() < max_lines {
        let last = lines.len() + 1 == max_lines;
        let all: String = rest.iter().collect();
        if fits(&all) {
            lines.push(all);
            rest.clear();
            break;
        }
        // Longest prefix that fits, with room for the ellipsis on the last line.
        let mut n = rest.len();
        while n > 1 {
            let mut cand: String = rest[..n].iter().collect();
            if last {
                cand = format!("{}…", cand.trim_end());
            }
            if fits(&cand) {
                break;
            }
            n -= 1;
        }
        // Prefer breaking after a space, `/` or `-` unless that wastes most of the line.
        if !last && let Some(sp) = rest[..n].iter().rposition(|c| matches!(c, ' ' | '/' | '-')).filter(|&sp| (whole_words || sp * 2 >= n) && n < rest.len()) {
            n = sp + 1;
        }
        let line: String = rest[..n].iter().collect::<String>().trim().to_owned();
        rest.drain(..n);
        while rest.first() == Some(&' ') {
            rest.remove(0);
        }
        lines.push(if last && !rest.is_empty() { format!("{line}…") } else { line });
    }
    lines
}

/// Claude Code mascot poses, 14×11 cells: `#` body, `o` eye.
const MASCOT_READY: [&str; 11] = [
    "..............",
    "...########...",
    "..##########..",
    "..##o####o##..",
    "..##o####o##..",
    "..##########..",
    ".############.",
    "#.##########.#",
    "#.##########.#",
    "...##....##...",
    "...##....##...",
];
/// Working, two frames: eyes down on the work, arms typing.
const MASCOT_WORKING: [[&str; 11]; 2] = [
    [
        "..............",
        "...########...",
        "..##########..",
        "..##########..",
        "..##oo##oo##..",
        "..##########..",
        "..##########..",
        "##############",
        "..##########..",
        "...##....##...",
        "...##....##...",
    ],
    [
        "..............",
        "...########...",
        "..##########..",
        "..##########..",
        "..##oo##oo##..",
        "..##########..",
        "##############",
        "..##########..",
        "..##########..",
        "...##....##...",
        "...##....##...",
    ],
];
/// Waiting for you: waving, eyes wide.
const MASCOT_ATTENTION: [&str; 11] = [
    ".............#",
    "...########..#",
    "..##########.#",
    "..##oo##oo####",
    "..##oo##oo##..",
    "..##########..",
    ".###########..",
    "#.##########..",
    "#.##########..",
    "...##....##...",
    "...##....##...",
];

fn mascot(status: Status, frame: u32) -> &'static [&'static str; 11] {
    match status {
        Status::Ready => &MASCOT_READY,
        Status::Working => &MASCOT_WORKING[frame as usize % 2],
        Status::Attention => &MASCOT_ATTENTION,
    }
}

/// Claude's terracotta, the mascot's own colour.
const MASCOT_BODY: Color = Color::new(0xd9, 0x77, 0x57);
const MASCOT_EYES: Color = Color::new(0x14, 0x14, 0x14);

/// Draw a sprite centred horizontally, `top` from the top edge and at most `height` tall,
/// mixed by `fade` (0..=1) into the background `back`.
fn draw_mascot(img: &mut RgbImage, sprite: &[&str; 11], top: f32, height: f32, back: Color, fade: f32) {
    let size = img.width();
    let cell = ((height / sprite.len() as f32) as u32).max(1);
    let w = sprite[0].len() as u32 * cell;
    let (x0, y0) = ((size.saturating_sub(w)) / 2, top as u32);
    for (row, line) in sprite.iter().enumerate() {
        for (col, ch) in line.chars().enumerate() {
            let c = match ch {
                '#' => MASCOT_BODY,
                'o' => MASCOT_EYES,
                _ => continue,
            };
            let c = mix(c, back, fade);
            for dy in 0..cell {
                for dx in 0..cell {
                    let (x, y) = (x0 + col as u32 * cell + dx, y0 + row as u32 * cell + dy);
                    if x < size && y < img.height() {
                        img.put_pixel(x, y, Rgb([c.r, c.g, c.b]));
                    }
                }
            }
        }
    }
}

/// A small triangle in the top-right corner (pointing up) or the bottom-right one (pointing
/// down), clear of the mascot and the name.
fn draw_arrow(img: &mut RgbImage, up: bool, c: Color) {
    let s = img.width() as f32;
    let (w, h) = (s * 0.18, s * 0.11);
    let right = s * 0.96;
    let (tip, base) = if up { (s * 0.05, s * 0.05 + h) } else { (s * 0.66, s * 0.66 - h) };
    let (y0, y1) = (tip.min(base) as u32, tip.max(base).ceil() as u32);
    for y in y0..y1.min(img.height()) {
        // Width grows from the tip to the base.
        let t = ((y as f32 + 0.5 - tip) / (base - tip)).clamp(0.0, 1.0);
        let half = w * t / 2.0;
        let mid = right - w / 2.0;
        for x in (mid - half).round() as u32..(mid + half).round() as u32 {
            if x < img.width() {
                img.put_pixel(x, y, Rgb([c.r, c.g, c.b]));
            }
        }
    }
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color::new(m(a.r, b.r), m(a.g, b.g), m(a.b, b.b))
}

fn dim(c: Color) -> Color {
    Color::new((c.r as u16 * 7 / 10) as u8, (c.g as u16 * 7 / 10) as u8, (c.b as u16 * 7 / 10) as u8)
}

/// Green → amber → red as the value rises.
fn gauge_color(f: f32) -> Color {
    match f {
        f if f < 0.6 => Color::new(64, 200, 120),
        f if f < 0.85 => Color::new(240, 170, 40),
        _ => Color::new(235, 70, 60),
    }
}

/// A 270° ring gauge open at the bottom, anti-aliased.
/// A full thin ring near the edge.
fn draw_circle(img: &mut RgbImage, color: Color) {
    let size = img.width() as f32;
    let c = size / 2.0;
    let outer = size * 0.48;
    let inner = outer - (size * 0.035).max(2.0);
    for y in 0..img.height() {
        for x in 0..img.width() {
            let (dx, dy) = (x as f32 + 0.5 - c, y as f32 + 0.5 - c);
            let r = (dx * dx + dy * dy).sqrt();
            let cov = ((r - inner + 0.5).clamp(0.0, 1.0)) * ((outer - r + 0.5).clamp(0.0, 1.0));
            if cov <= 0.0 {
                continue;
            }
            let d = img.get_pixel_mut(x, y);
            for (ch, v) in [color.r, color.g, color.b].into_iter().enumerate() {
                d[ch] = (v as f32 * cov + d[ch] as f32 * (1.0 - cov)) as u8;
            }
        }
    }
}

fn draw_ring(img: &mut RgbImage, fraction: f32, accent: Color) {
    let size = img.width() as f32;
    let (cx, cy) = (size / 2.0, size / 2.0);
    let outer = size * 0.46;
    let thickness = (size * 0.075).max(4.0);
    let inner = outer - thickness;
    let start = 0.75 * PI; // bottom-left, clockwise to bottom-right
    let sweep = 1.5 * PI;
    let filled = sweep * fraction.clamp(0.0, 1.0);
    let track = Color::new(60, 60, 66);
    for y in 0..img.height() {
        for x in 0..img.width() {
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let r = (dx * dx + dy * dy).sqrt();
            let cov = ((r - inner + 0.5).clamp(0.0, 1.0)) * ((outer - r + 0.5).clamp(0.0, 1.0));
            if cov <= 0.0 {
                continue;
            }
            let a = (dy.atan2(dx) - start).rem_euclid(TAU);
            if a > sweep {
                continue;
            }
            let c = if a < filled { accent } else { track };
            let d = img.get_pixel_mut(x, y);
            for (ch, v) in [c.r, c.g, c.b].into_iter().enumerate() {
                d[ch] = (v as f32 * cov + d[ch] as f32 * (1.0 - cov)) as u8;
            }
        }
    }
}

fn darken_bottom(img: &mut RgbImage) {
    let h = img.height() as f32;
    for (_, y, p) in img.enumerate_pixels_mut() {
        let t = ((y as f32 / h - 0.45) / 0.55).clamp(0.0, 1.0) * 0.8;
        for c in p.0.iter_mut() {
            *c = (*c as f32 * (1.0 - t)) as u8;
        }
    }
}

fn blend_over(dst: &mut RgbImage, src: &RgbaImage, x0: u32, y0: u32, opacity: f32) {
    for (x, y, p) in src.enumerate_pixels() {
        let (dx, dy) = (x0 + x, y0 + y);
        if dx >= dst.width() || dy >= dst.height() {
            continue;
        }
        let a = p[3] as f32 / 255.0 * opacity;
        let d = dst.get_pixel_mut(dx, dy);
        for c in 0..3 {
            d[c] = (p[c] as f32 * a + d[c] as f32 * (1.0 - a)) as u8;
        }
    }
}

#[cfg(windows)]
fn find_default_font() -> Option<PathBuf> {
    let fonts = PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
    ["segoeuib.ttf", "arialbd.ttf", "segoeui.ttf"].into_iter().map(|f| fonts.join(f)).find(|p| p.exists())
}

/// A bold sans font that ships with macOS (`ab_glyph` reads single `.ttf`, not `.ttc`).
#[cfg(target_os = "macos")]
fn find_default_font() -> Option<PathBuf> {
    [
        "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
        "/System/Library/Fonts/Supplemental/Verdana Bold.ttf",
        "/Library/Fonts/Arial Unicode.ttf",
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|p| p.exists())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn find_default_font() -> Option<PathBuf> {
    let out = std::process::Command::new("fc-match").args(["-f", "%{file}", "sans:bold"]).output().ok()?;
    let p = PathBuf::from(String::from_utf8(out.stdout).ok()?.trim());
    p.exists().then_some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_baseline_jpeg_of_right_size() {
        let r = Renderer { font: None };
        let face = Face { label: Some("x".into()), ..Default::default() };
        let jpeg = r.render(&face, KEY_SIZE, None, None, 90).unwrap();
        // JFIF header the firmware checks for.
        assert_eq!(&jpeg[..4], &[0xFF, 0xD8, 0xFF, 0xE0]);
        let decoded = image::load_from_memory(&jpeg).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (72, 72));
    }

    #[test]
    fn gauge_fills_proportionally() {
        let r = Renderer { font: None };
        let lit = |f: f32| {
            let img = r.render_rgb(
                &Face::default(),
                DIAL_SIZE,
                None,
                Some(&LiveData::Gauge { fraction: f, text: String::new(), caption: String::new() }),
            );
            img.pixels().filter(|p| p[1] > 150).count()
        };
        assert_eq!(lit(0.0), 0);
        assert!(lit(0.5) > 0 && lit(0.5) < lit(0.55) * 2);
    }

    #[test]
    fn cards_have_a_ring_and_images_fill() {
        let r = Renderer { font: None };
        let red = Color::new(255, 0, 0);
        let card = LiveData::Card { caption: "Setup".into(), name: "Stream".into(), sub: "Manual".into(), ring: red };
        let img = r.render_rgb(&Face::default(), DIAL_SIZE, None, Some(&card));
        assert_eq!(img.get_pixel(DIAL_SIZE / 2, 9).0, [255, 0, 0]);
        assert_eq!(img.get_pixel(DIAL_SIZE / 2, DIAL_SIZE / 2).0, [0, 0, 0]);
        let wide = DynamicImage::ImageRgba8(RgbaImage::from_pixel(200, 100, image::Rgba([0, 255, 0, 255])));
        let size = |how| {
            let p = place(wide.clone(), KEY_SIZE, how);
            (p.width(), p.height())
        };
        assert_eq!(size(ImageFit::Fit), (72, 36));
        assert_eq!(size(ImageFit::Fill), (72, 72));
        assert_eq!(size(ImageFit::Center), (72, 72));
    }

    #[test]
    fn round_width_follows_the_circle() {
        // Through the middle: the full width less the margins.
        assert_eq!(round_width(240.0, 120.0, 0.0), 240.0 - 2.0 * DIAL_MARGIN);
        // Lower down the circle narrows, and a taller line narrows it further.
        assert!(round_width(240.0, 209.0, 26.0) < round_width(240.0, 209.0, 0.0));
        assert!(round_width(240.0, 209.0, 0.0) < round_width(240.0, 173.0, 0.0));
        // At or past the rim nothing fits.
        assert_eq!(round_width(240.0, 240.0, 10.0), 0.0);
    }

    #[test]
    fn dial_text_stays_inside_the_circle() {
        let r = Renderer::new(None);
        if r.font.is_none() {
            return; // no system font to draw with (e.g. a bare CI image)
        }
        let face = Face::default(); // black background, white text
        let live = LiveData::Media {
            title: "An extremely long song title that cannot possibly fit".into(),
            artist: "Some Artist With A Very Long Name Indeed".into(),
            art: None,
        };
        let img = r.render_rgb(&face, DIAL_SIZE, None, Some(&live));
        let c = DIAL_SIZE as f32 / 2.0;
        for (x, y, p) in img.enumerate_pixels() {
            if p.0.iter().any(|&v| v > 40) {
                let d = ((x as f32 + 0.5 - c).powi(2) + (y as f32 + 0.5 - c).powi(2)).sqrt();
                assert!(d <= c - 2.0, "text pixel at ({x}, {y}) is outside the round screen");
            }
        }
    }

    /// Writes dial now-playing previews: `PREVIEW_DIR=/some/dir PREVIEW_FONT=/path.ttf
    /// cargo test -p masterhub-core preview_dial -- --ignored`
    #[test]
    #[ignore]
    fn preview_dial_media() {
        let dir = std::env::var("PREVIEW_DIR").expect("PREVIEW_DIR");
        let font = std::env::var("PREVIEW_FONT").ok().map(PathBuf::from);
        let r = Renderer::new(font.as_deref());
        let samples = [
            ("Weak In Your Light", "Nation of Language"),
            ("Heart It Races - Cover Version", "Dr. Dog"),
            ("Like I Say (I runaway)", "Nilüfer Yanya"),
            ("757", "100 gecs"),
            ("Everything In Its Right Place", "Radiohead"),
            ("A Very Long Song Title That Goes On And On Forever", "The Artist Formerly Known As Long"),
            ("Supercalifragilisticexpialidocious (Extended Remix Version) [Live at the Hollywood Bowl]", "Somebody"),
        ];
        for (i, (title, artist)) in samples.iter().enumerate() {
            let live = LiveData::Media { title: (*title).into(), artist: (*artist).into(), art: None };
            let face = Face::default();
            r.render_rgb(&face, DIAL_SIZE, None, Some(&live)).save(format!("{dir}/dial-{i}.png")).unwrap();
        }
    }

    /// Writes key label previews, old (one shrinking line) above new: `PREVIEW_DIR=/some/dir
    /// PREVIEW_FONT=/path.ttf cargo test -p masterhub-core preview_key -- --ignored`
    #[test]
    #[ignore]
    fn preview_key_labels() {
        let dir = std::env::var("PREVIEW_DIR").expect("PREVIEW_DIR");
        let font = std::env::var("PREVIEW_FONT").ok().map(PathBuf::from);
        let r = Renderer::new(font.as_deref());
        let labels = ["Vol +", "Terminal", "Screenshot", "Play/Pause", "More sessions", "Next page", "Toggle do not disturb", "Open the team standup notes", "Supercalifragilistic"];
        for (i, label) in labels.iter().enumerate() {
            let face = Face { label: Some((*label).into()), ..Default::default() };
            r.render_rgb(&face, KEY_SIZE, None, None).save(format!("{dir}/new-{i}.png")).unwrap();
            let s = KEY_SIZE as f32;
            let mut old = RgbImage::new(KEY_SIZE, KEY_SIZE);
            r.text(&mut old, label, s * 0.5, s * 0.28, s * 0.9, Color::new(255, 255, 255));
            old.save(format!("{dir}/old-{i}.png")).unwrap();
        }
    }

    #[test]
    fn wraps_long_names() {
        let fits = |t: &str| t.chars().count() <= 10;
        assert_eq!(wrap("openmasterhub", 2, fits), ["openmaster", "hub"]);
        assert_eq!(wrap("openmasterhub-protocol", 2, fits), ["openmaster", "hub-proto…"]);
        assert_eq!(wrap("short", 2, fits), ["short"]);
        assert_eq!(wrap("Wire the CLI sandbox into", 2, fits), ["Wire the", "CLI sandb…"]);
        assert_eq!(wrap("Take a look at", 2, fits), ["Take a", "look at"]);
    }

    #[test]
    fn session_background_takes_status_colour() {
        let r = Renderer { font: None };
        let color = Color::new(0, 200, 100);
        for status in [Status::Working, Status::Ready, Status::Attention] {
            let live = LiveData::Session { name: "x".into(), status, color, frame: 0, checked: false, above: None, below: None };
            let img = r.render_rgb(&Face::default(), KEY_SIZE, None, Some(&live));
            let back = mix(Color::new(0, 0, 0), color, if status == Status::Attention { 0.5 } else { 0.4 });
            assert_eq!(img.get_pixel(0, KEY_SIZE - 1).0, [back.r, back.g, back.b], "{status:?}");
            let body = MASCOT_BODY;
            assert!(img.pixels().filter(|p| p.0 == [body.r, body.g, body.b]).count() > 300, "{status:?}");
        }
    }

    #[test]
    fn session_scroll_arrows() {
        let r = Renderer { font: None };
        let (arrow, color) = (Color::new(255, 0, 0), Color::new(0, 200, 100));
        let live =
            |above, below| LiveData::Session { name: String::new(), status: Status::Ready, color, frame: 0, checked: false, above, below };
        let count = |live: LiveData, top: bool| {
            let img = r.render_rgb(&Face::default(), KEY_SIZE, None, Some(&live));
            let half = |y: u32| if top { y < KEY_SIZE / 3 } else { y >= KEY_SIZE / 3 };
            img.enumerate_pixels().filter(|(_, y, p)| half(*y) && p.0 == [255, 0, 0]).count()
        };
        assert_eq!(count(live(None, None), true) + count(live(None, None), false), 0);
        assert!(count(live(Some(arrow), None), true) > 20);
        assert_eq!(count(live(Some(arrow), None), false), 0);
        assert!(count(live(None, Some(arrow)), false) > 20);
        assert_eq!(count(live(None, Some(arrow)), true), 0);
    }

    #[test]
    fn checked_sessions_fade() {
        let r = Renderer { font: None };
        let color = Color::new(0, 200, 100);
        let body = |checked| {
            let live = LiveData::Session { name: String::new(), status: Status::Ready, color, frame: 0, checked, above: None, below: None };
            let img = r.render_rgb(&Face::default(), KEY_SIZE, None, Some(&live));
            img.pixels().filter(|p| p.0 == [MASCOT_BODY.r, MASCOT_BODY.g, MASCOT_BODY.b]).count()
        };
        assert!(body(false) > 300);
        assert_eq!(body(true), 0);
    }
}

#[cfg(test)]
mod lamp_tests {
    use super::*;

    #[test]
    fn a_lit_lamp_fills_the_background() {
        let r = Renderer::new(None);
        let lamp = |lit| LiveData::Lamp { text: "REC".into(), caption: None, lit };
        let on = r.render_rgb(&Face::default(), 72, None, Some(&lamp(Some(Color::new(200, 30, 30)))));
        let off = r.render_rgb(&Face::default(), 72, None, Some(&lamp(None)));
        assert!(on.get_pixel(1, 1).0[0] > 150 && on.get_pixel(1, 1).0[1] < 60);
        assert_eq!(off.get_pixel(1, 1).0, [0, 0, 0]);
    }
}
