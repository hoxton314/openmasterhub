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
    /// and already looked at, drawn faded. On the dial, `doing` is a line under the name
    /// (what the session is doing) and `progress` (0..=1) a ring in the status colour.
    Session {
        name: String,
        status: Status,
        color: Color,
        frame: u32,
        checked: bool,
        above: Option<Color>,
        below: Option<Color>,
        doing: Option<String>,
        progress: Option<f32>,
    },
    /// A dial card on a profile or setup switch, and the dial picker: a small `caption`
    /// ("SETUP"), the `name`, a `sub` line, inside a ring in the setup colour.
    Card { caption: String, name: String, sub: String, ring: Color },
    /// A question on the dial (the MCP `ask` tool): who asks in small capitals on top, the
    /// question in up to four lines at the largest size that fits, a ring in `ring`.
    Question { caption: String, text: String, ring: Color },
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
    load_picture_area(path, (size, size), how)
}

/// Load a picture placed as `how` on an area of `size` pixels (see [`merged_px`]).
pub fn load_picture_area(path: &Path, size: (u32, u32), how: ImageFit) -> Result<Picture> {
    let fit = |img: DynamicImage, size: (u32, u32)| place(img, size, how);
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

/// Scale (or crop) an image for an area of `width`×`height` pixels.
fn place(img: DynamicImage, (width, height): (u32, u32), how: ImageFit) -> RgbaImage {
    match how {
        ImageFit::Fit => img.resize(width, height, FilterType::Lanczos3).to_rgba8(),
        ImageFit::Fill => img.resize_to_fill(width, height, FilterType::Lanczos3).to_rgba8(),
        ImageFit::Center => {
            let (w, h) = (img.width().min(width), img.height().min(height));
            img.crop_imm((img.width() - w) / 2, (img.height() - h) / 2, w, h).to_rgba8()
        }
    }
}

/// Pixels of a merged key over `cols`×`rows` keys as the user sees it, on a keypad whose images
/// are turned by `turn`: a quarter turn swaps its sides.
pub fn merged_px((cols, rows): (u8, u8), turn: u16) -> (u32, u32) {
    let (w, h) = (u32::from(cols) * KEY_SIZE, u32::from(rows) * KEY_SIZE);
    if turn % 180 == 90 { (h, w) } else { (w, h) }
}

/// The part of a merged key's image ([`Renderer::render_merged`]) for the key `col`, `row` in it.
pub fn tile(img: &RgbImage, col: u8, row: u8) -> RgbImage {
    image::imageops::crop_imm(img, u32::from(col) * KEY_SIZE, u32::from(row) * KEY_SIZE, KEY_SIZE, KEY_SIZE).to_image()
}

/// Turn an image clockwise by 0, 90, 180 or 270 degrees.
pub fn turned(img: RgbImage, turn: u16) -> RgbImage {
    match turn % 360 {
        90 => image::imageops::rotate90(&img),
        180 => image::imageops::rotate180(&img),
        270 => image::imageops::rotate270(&img),
        _ => img,
    }
}

/// Encode as the baseline JFIF JPEG the modules expect.
pub fn encode(img: &RgbImage) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 85).encode_image(img)?;
    Ok(out)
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
                // On the dial a long title wraps upward, so the cover is shaded from its top.
                let block = if size == DIAL_SIZE { self.title_layout(&img, title, s * 0.61) } else { None };
                if let Some(art) = art {
                    let cover = image::imageops::resize(art, size, size, FilterType::Triangle);
                    blend_over(&mut img, &cover, 0, 0, 1.0);
                    darken_bottom(&mut img, block.as_ref().map(|(_, px, top, _)| (top - px, px * 0.5)));
                }
                let edge = |radius| art.as_ref().map(|_| (face.outline_color.map_or(Color::new(0, 0, 0), |c| c.0), radius));
                if size == DIAL_SIZE {
                    if let Some((lines, px, top, step)) = &block {
                        for (i, line) in lines.iter().enumerate() {
                            self.text_with_edge(&mut img, line, top + step * i as f32, *px, s * 0.9, fg, edge(2));
                        }
                    }
                    self.text_with_edge(&mut img, artist, s * 0.83, s * 0.09, s * 0.9, dim(fg), edge(1));
                } else {
                    self.text_with_edge(&mut img, title, s * 0.72, s * 0.15, s * 0.9, fg, edge(1));
                    self.text_with_edge(&mut img, artist, s * 0.87, s * 0.11, s * 0.9, dim(fg), edge(1));
                }
            }
            Some(LiveData::Session { name, status, color, frame, checked, doing, progress, .. }) if size >= DIAL_SIZE => {
                // The dial: a ring in the status colour (the agent's progress, if it gave one),
                // the mascot, the name, and what the session is doing.
                let tint = match status {
                    Status::Attention if frame % 2 == 1 => 0.15,
                    Status::Attention => 0.35,
                    _ if *checked => 0.08,
                    _ => 0.2,
                };
                let back = mix(bg, *color, tint);
                img = RgbImage::from_pixel(size, size, Rgb([back.r, back.g, back.b]));
                match progress {
                    Some(f) => draw_ring(&mut img, *f, *color),
                    None => draw_circle(&mut img, *color),
                }
                let fade = if *checked { 0.55 } else { 0.0 };
                draw_mascot(&mut img, mascot(*status, *frame), s * 0.16, s * 0.22, back, fade);
                self.two_lines(&mut img, name, s * 0.52, s * 0.1, s * 0.7, fg);
                if let Some(d) = doing {
                    self.two_lines(&mut img, d, s * 0.72, s * 0.075, s * 0.62, dim(fg));
                }
            }
            Some(LiveData::Session { name, status, color, frame, checked, above, below, .. }) => {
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
                self.one_line(&mut img, sub, s * 0.69, s * 0.065, s * 0.66, dim(white));
            }
            Some(LiveData::Question { caption, text, ring }) => {
                img = RgbImage::from_pixel(size, size, Rgb([0, 0, 0]));
                draw_circle(&mut img, *ring);
                let white = Color::new(255, 255, 255);
                self.text(&mut img, &caption.to_uppercase(), s * 0.22, s * 0.065, s * 0.5, dim(white));
                if self.font.is_some() {
                    for scale in [0.13, 0.11, 0.095, 0.08] {
                        let px = s * scale;
                        let step = px * 1.12;
                        let width = s * 0.68;
                        let (lines, truncated) = wrap(text, 4, |_, line| self.measure(line, px) <= width);
                        if truncated && scale > 0.08 {
                            continue;
                        }
                        let top = s * 0.53 - step * (lines.len() as f32 - 1.0) / 2.0;
                        for (i, line) in lines.iter().enumerate() {
                            self.text(&mut img, line, top + step * i as f32, px, width, white);
                        }
                        break;
                    }
                }
            }
            None => {
                let over = face.label_over_image == Some(true) && face.label.is_some();
                // A face's picture hides its icon.
                if let (None, Some(name)) = (picture, face.icon.as_deref()) {
                    let labelled = face.label.as_deref().is_some_and(|l| !l.is_empty());
                    let side = size * if labelled { 48 } else { 58 } / 100;
                    if let Some(icon) = crate::icons::render(name, fg, side) {
                        let y = if labelled { size * 14 / 100 } else { (size - side) / 2 };
                        blend_over(&mut img, &icon, (size - side) / 2, y, 1.0);
                        if let Some(label) = face.label.as_deref() {
                            self.text(&mut img, label, s * 0.80, s * 0.17, s * 0.9, fg);
                        }
                        return img;
                    }
                }
                if let Some(pic) = picture {
                    let (x, y) = ((size.saturating_sub(pic.width())) / 2, (size.saturating_sub(pic.height())) / 2);
                    if over {
                        blend_over(&mut img, pic, x, y, 1.0);
                        darken_bottom(&mut img, None);
                    } else if face.label.is_some() {
                        // Shrink the picture to leave room for the label underneath.
                        let small = image::imageops::resize(pic, size * 2 / 3, size * 2 / 3, FilterType::Triangle);
                        blend_over(&mut img, &small, (size - small.width()) / 2, size / 12, 1.0);
                    } else {
                        blend_over(&mut img, pic, x, y, 1.0);
                    }
                }
                if let Some(label) = &face.label {
                    if picture.is_some() {
                        self.text(&mut img, label, s * 0.86, s * 0.2, s * 0.9, fg);
                    } else if size == KEY_SIZE {
                        self.key_label(&mut img, label, fg);
                    } else {
                        self.text(&mut img, label, s * 0.5, s * 0.28, s * 0.9, fg);
                    }
                }
            }
        }
        img
    }

    /// Render and encode as the baseline JFIF JPEG the modules expect, turned clockwise by
    /// `turn` degrees (0/90/180/270) so it reads upright on a rotated module.
    pub fn render(&self, face: &Face, size: u32, picture: Option<&RgbaImage>, live: Option<&LiveData>, turn: u16) -> Result<Vec<u8>> {
        encode(&turned(self.render_rgb(face, size, picture, live), turn))
    }

    /// Render a face across a merged key of `span` keys as they sit on the hardware, turned
    /// clockwise by `turn` as a whole; cut it with [`tile`]. `picture`: loaded for [`merged_px`].
    pub fn render_merged(&self, face: &Face, span: (u8, u8), picture: Option<&RgbaImage>, live: Option<&LiveData>, turn: u16) -> RgbImage {
        turned(self.render_area(face, merged_px(span, turn), picture, live), turn)
    }

    /// [`Self::render_rgb`] for a rectangle. An oblong puts the drawing (cover, ring, mascot,
    /// icon) in a square at its start and the text in the rest, so that on keys two apart
    /// neither runs across the gap.
    fn render_area(&self, face: &Face, (w, h): (u32, u32), picture: Option<&RgbaImage>, live: Option<&LiveData>) -> RgbImage {
        let bg = face.background.map(|c| c.0).unwrap_or(Color::new(0, 0, 0));
        let fg = face.text_color.map(|c| c.0).unwrap_or(Color::new(255, 255, 255));
        let side = w.min(h);
        let label = face.label.as_deref().filter(|l| !l.is_empty());
        let square = w == h;
        let solid = |c: Color| RgbImage::from_pixel(w, h, Rgb([c.r, c.g, c.b]));
        let mut img = solid(bg);
        // The drawing alone, on the background it brings along.
        let beside = |live: LiveData, title: &str, sub: &str, fg: Color| {
            let part = self.render_rgb(&Face { label: None, ..face.clone() }, side, None, Some(&live));
            let mut img = RgbImage::from_pixel(w, h, *part.get_pixel(0, 0));
            image::imageops::replace(&mut img, &part, 0, 0);
            self.text_beside(&mut img, title, sub, fg);
            img
        };
        match live {
            Some(live) if square => return self.render_rgb(face, side, picture, Some(live)),
            Some(LiveData::Text { text, caption }) => self.wide_text(&mut img, text, label.or(caption.as_deref()), fg),
            Some(LiveData::Lamp { text, caption, lit }) => {
                let fg = match lit {
                    Some(c) => {
                        img = solid(mix(bg, *c, 0.85));
                        Color::new(255, 255, 255)
                    }
                    None => dim(fg),
                };
                self.wide_text(&mut img, text, label.or(caption.as_deref()), fg);
            }
            Some(LiveData::Media { title, artist, art }) => match art {
                Some(art) => {
                    let cover = image::imageops::resize(art, side, side, FilterType::Triangle);
                    blend_over(&mut img, &cover, 0, 0, 1.0);
                    self.text_beside(&mut img, title, artist, fg);
                }
                None => self.text_block(&mut img, title, artist, fg),
            },
            Some(LiveData::Gauge { fraction, text, caption }) => {
                let ring = LiveData::Gauge { fraction: *fraction, text: text.clone(), caption: String::new() };
                return beside(ring, label.unwrap_or(caption), "", fg);
            }
            Some(LiveData::Session { name, checked, doing, .. }) => {
                let mut mascot = live.cloned().expect("matched above");
                if let LiveData::Session { name, .. } = &mut mascot {
                    name.clear();
                }
                let fg = if *checked { dim(dim(fg)) } else { fg };
                return beside(mascot, name, doing.as_deref().unwrap_or_default(), fg);
            }
            Some(LiveData::Card { caption, name, sub, ring }) => {
                let card = LiveData::Card { caption: caption.clone(), name: String::new(), sub: String::new(), ring: *ring };
                return beside(card, name, sub, Color::new(255, 255, 255));
            }
            Some(live @ LiveData::Question { .. }) => {
                let part = self.render_rgb(face, side, None, Some(live));
                image::imageops::replace(&mut img, &part, i64::from((w - side) / 2), i64::from((h - side) / 2));
            }
            None => {
                if let Some(pic) = picture {
                    let (pw, ph) = pic.dimensions();
                    let middle = |a: u32, b: u32| a.saturating_sub(b) / 2;
                    match label {
                        Some(_) if face.label_over_image != Some(true) => {
                            // Shrink the picture to leave room for the label underneath.
                            let small = image::imageops::resize(pic, (pw * 2 / 3).max(1), (ph * 2 / 3).max(1), FilterType::Triangle);
                            blend_over(&mut img, &small, middle(w, small.width()), h / 12 + middle(h * 2 / 3, small.height()), 1.0);
                        }
                        Some(_) => {
                            blend_over(&mut img, pic, middle(w, pw), middle(h, ph), 1.0);
                            darken_bottom(&mut img, None);
                        }
                        None => blend_over(&mut img, pic, middle(w, pw), middle(h, ph), 1.0),
                    }
                    if let Some(label) = label {
                        self.text(&mut img, label, h as f32 * 0.86, side as f32 * 0.17, w as f32 * 0.9, fg);
                    }
                    return img;
                }
                if let Some(name) = face.icon.as_deref() {
                    if square {
                        return self.render_rgb(face, side, None, None);
                    }
                    let px = side * 58 / 100;
                    if let Some(icon) = crate::icons::render(name, fg, px) {
                        let (area_w, area_h) = if label.is_some() { (side, side) } else { (w, h) };
                        blend_over(&mut img, &icon, (area_w - px) / 2, (area_h - px) / 2, 1.0);
                        self.text_beside(&mut img, label.unwrap_or_default(), "", fg);
                        return img;
                    }
                }
                if let Some(label) = label {
                    self.key_label(&mut img, label, fg);
                }
            }
        }
        img
    }

    /// A short live value as large as an oblong takes it, over an optional caption.
    fn wide_text(&self, img: &mut RgbImage, text: &str, caption: Option<&str>, fg: Color) {
        let (w, h) = (img.width() as f32, img.height() as f32);
        let px = (h * 0.55).min(w * 0.36);
        let small = w.min(h) * 0.16;
        let y = if caption.is_some() { (h - small * 1.2) / 2.0 } else { h / 2.0 };
        self.text(img, text, y, px, w * 0.9, fg);
        if let Some(c) = caption {
            self.text(img, c, y + px * 0.5 + small * 0.7, small, w * 0.85, dim(fg));
        }
    }

    /// [`Self::text_block`] in what the square at the start of an oblong leaves.
    fn text_beside(&self, img: &mut RgbImage, title: &str, sub: &str, fg: Color) {
        let (w, h) = img.dimensions();
        let (x, y, rw, rh) = if w > h { (h, 0, w - h, h) } else { (0, w, w, h - w) };
        let mut rest = image::imageops::crop_imm(img, x, y, rw, rh).to_image();
        self.text_block(&mut rest, title, sub, fg);
        image::imageops::replace(img, &rest, i64::from(x), i64::from(y));
    }

    /// A title of up to three lines over a dimmer second text, centred: the largest of a few
    /// sizes at which both fit whole, else cut by `…` at the smallest.
    fn text_block(&self, img: &mut RgbImage, title: &str, sub: &str, fg: Color) {
        if self.font.is_none() {
            return;
        }
        let (w, h) = (img.width() as f32, img.height() as f32);
        let width = w * 0.9;
        let scales = [0.32, 0.28, 0.24, 0.21, 0.18];
        for (i, scale) in scales.iter().enumerate() {
            let px = w.min(h) * scale;
            let sub_px = px * 0.8;
            let whole = |text: &str, px: f32| text.split_whitespace().all(|word| self.measure(word, px) <= width);
            let (top, cut) = wrap_with(title.trim(), 3, true, |_, line| self.measure(line, px) <= width);
            let (bottom, sub_cut) = wrap_with(sub.trim(), 2, true, |_, line| self.measure(line, sub_px) <= width);
            let (step, sub_step) = (px * 1.05, sub_px * 1.1);
            let height = step * top.len() as f32 + sub_step * bottom.len() as f32;
            let fits = !cut && !sub_cut && height <= h * 0.94 && whole(title, px) && whole(sub, sub_px);
            if !fits && i + 1 < scales.len() {
                continue;
            }
            let mut y = (h - height) / 2.0;
            for line in &top {
                self.text(img, line, y + step / 2.0, px, width, fg);
                y += step;
            }
            for line in &bottom {
                self.text(img, line, y + sub_step / 2.0, sub_px, width, dim(fg));
                y += sub_step;
            }
            return;
        }
    }

    /// Draw a label alone on a key (or merged keys), kept readable: the largest of a few sizes at which it fits
    /// in one to three lines without splitting a word; a word too wide even at the smallest
    /// size is split, and a label too long for three lines ends in `…`.
    fn key_label(&self, img: &mut RgbImage, label: &str, fg: Color) {
        let label = label.trim();
        if draw_transport(img, label, fg) {
            return;
        }
        if self.font.is_none() || label.is_empty() {
            return;
        }
        let (w, h) = (img.width() as f32, img.height() as f32);
        let size = w.min(h);
        let width = w * 0.9;
        // Below 0.19 only to keep a long word whole; a long label is cut at 0.19 instead.
        let scales = [0.28, 0.24, 0.21, 0.19, 0.17, 0.15];
        for (index, &scale) in scales.iter().enumerate() {
            let px = size * scale;
            let smallest = index + 1 == scales.len();
            if !smallest && label.split_inclusive([' ', '/', '-']).any(|word| self.measure(word.trim(), px) > width) {
                continue;
            }
            let (lines, truncated) = wrap_with(label, 3, true, |_, line| self.measure(line, px) <= width);
            if truncated && index < 3 {
                continue;
            }
            let step = px * 1.05;
            let top = (h - step * (lines.len() as f32 - 1.0)) / 2.0;
            for (index, line) in lines.iter().enumerate() {
                self.text(img, line, top + index as f32 * step, px, width, fg);
            }
            break;
        }
    }

    /// Lay out the now-playing title on the round dial, kept readable: the largest of a few
    /// sizes at which it fits in one to three lines inside the circle; at the smallest size,
    /// three lines with the last cut by `…`. Never smaller than that. Returns the lines, their
    /// `px`, the centre of the first line and the line step.
    fn title_layout(&self, img: &RgbImage, text: &str, center_y: f32) -> Option<(Vec<String>, f32, f32, f32)> {
        let text = text.trim();
        if self.font.is_none() || text.is_empty() {
            return None;
        }
        let s = img.width() as f32;
        let sizes = [s * 0.12, s * 0.108, s * 0.096];
        let place = |px: f32, n: usize| {
            let step = px * 1.05;
            // Centred on `center_y`, but a long block grows upward, clear of the artist line.
            let top = (center_y - step * (n as f32 - 1.0) / 2.0).min(s * 0.67 - step * (n as f32 - 1.0));
            (top, step)
        };
        let layout = |px, count| {
            let (top, step) = place(px, count);
            let (lines, truncated) = wrap(text, count, |index, line| {
                self.fits(img, line, top + step * index as f32, px, s * 0.9)
            });
            (lines, truncated, top, step)
        };
        let mut chosen = None;
        'search: for &px in &sizes {
            for n in 1..=3 {
                let (lines, truncated, top, step) = layout(px, n);
                if !truncated {
                    chosen = Some((lines, px, top, step));
                    break 'search;
                }
            }
        }
        Some(chosen.unwrap_or_else(|| {
            let px = sizes[sizes.len() - 1];
            let (lines, _, top, step) = layout(px, 3);
            (lines, px, top, step)
        }))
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
        if self.fits(img, text, single, px * 0.8, max_width) {
            self.text(img, text, single, px, max_width, fg);
            return;
        }
        let step = px * 1.05;
        let top = center_y - step / 2.0;
        let (lines, _) = wrap(text, 2, |index, line| self.fits(img, line, top + step * index as f32, px, max_width));
        for (i, line) in lines.iter().enumerate() {
            self.text(img, line, top + step * i as f32, px, max_width, fg);
        }
    }

    /// Draw `text` on one line, ending in `…` if cut. Key text keeps its `px`; the dial
    /// shrinks it to about 8 px first.
    fn one_line(&self, img: &mut RgbImage, text: &str, center_y: f32, px: f32, max_width: f32, fg: Color) {
        if self.font.is_none() {
            return;
        }
        let smallest = if is_round(img) { px.min(8.0) } else { px };
        let (lines, _) = wrap(text.trim(), 1, |_, line| self.fits(img, line, center_y, smallest, max_width));
        for line in &lines {
            self.text(img, line, center_y, px, max_width, fg);
        }
    }

    fn glyphs(&self, text: &str, center_y: f32, px: f32, width: f32) -> impl Iterator<Item = ab_glyph::OutlinedGlyph> {
        let font = self.font.as_ref().expect("font checked before layout");
        let scaled = font.as_scaled(PxScale::from(px));
        let baseline = center_y + (scaled.ascent() + scaled.descent()) / 2.0;
        let mut x = (width - self.measure(text, px)) / 2.0;
        text.chars().filter_map(move |character| {
            let id = scaled.glyph_id(character);
            let glyph = id.with_scale_and_position(px, ab_glyph::point(x, baseline));
            x += scaled.h_advance(id);
            font.outline_glyph(glyph)
        })
    }

    fn fits(&self, img: &RgbImage, text: &str, center_y: f32, px: f32, max_width: f32) -> bool {
        if self.measure(text, px) > max_width {
            return false;
        }
        if !is_round(img) {
            return true;
        }
        let radius = DIAL_SIZE as f32 / 2.0;
        self.glyphs(text, center_y, px, img.width() as f32).all(|glyph| {
            let bounds = glyph.px_bounds();
            let dx = (radius - bounds.min.x).max(bounds.max.x - radius);
            let dy = (radius - bounds.min.y).max(bounds.max.y - radius);
            dx * dx + dy * dy <= (radius - 2.0).powi(2)
        })
    }

    fn text(&self, img: &mut RgbImage, text: &str, center_y: f32, px: f32, max_width: f32, fg: Color) {
        self.text_with_edge(img, text, center_y, px, max_width, fg, None);
    }

    #[allow(clippy::too_many_arguments)]
    fn text_with_edge(&self, img: &mut RgbImage, text: &str, center_y: f32, mut px: f32, max_width: f32, fg: Color, edge: Option<(Color, i32)>) {
        if self.font.is_none() || text.is_empty() {
            return;
        }
        while !self.fits(img, text, center_y, px, max_width) {
            if !is_round(img) && px <= 7.0 {
                break;
            }
            if px <= 1.0 {
                return;
            }
            px -= 1.0;
        }
        let width = img.width() as f32;
        let mut paint = |x: i32, y: i32, color: Color, coverage: f32| {
            let Some(pixel) = img.get_pixel_mut_checked(x as u32, y as u32) else { return };
            let a = coverage.clamp(0.0, 1.0);
            for (ch, v) in [color.r, color.g, color.b].into_iter().enumerate() {
                pixel[ch] = (v as f32 * a + pixel[ch] as f32 * (1.0 - a)) as u8;
            }
        };
        // Paint all edges first so neighbouring letters cannot obscure each other.
        if let Some((color, radius)) = edge {
            for glyph in self.glyphs(text, center_y, px, width) {
                let origin = glyph.px_bounds().min;
                glyph.draw(|gx, gy, coverage| {
                    for dy in -radius..=radius {
                        for dx in -radius..=radius {
                            if dx * dx + dy * dy <= radius * radius + 1 {
                                paint(origin.x as i32 + gx as i32 + dx, origin.y as i32 + gy as i32 + dy, color, coverage);
                            }
                        }
                    }
                });
            }
        }
        for glyph in self.glyphs(text, center_y, px, width) {
            let origin = glyph.px_bounds().min;
            glyph.draw(|gx, gy, coverage| {
                paint(origin.x as i32 + gx as i32, origin.y as i32 + gy as i32, fg, coverage);
            });
        }
    }
}

/// The dial's screen is round; keys are square.
fn is_round(img: &RgbImage) -> bool {
    img.width() == DIAL_SIZE && img.height() == DIAL_SIZE
}


/// Split `text` into at most `max_lines` lines that `fits`, breaking at spaces (or inside a
/// word too long for a line); the last line ends in `…` when text is left over.
fn wrap(text: &str, max_lines: usize, fits: impl Fn(usize, &str) -> bool) -> (Vec<String>, bool) {
    wrap_with(text, max_lines, false, fits)
}

/// [`wrap`]; with `key`, also break after `/` and `-`, and always at the last break before the
/// line is full (key labels are short, so a short line beats splitting a word).
fn wrap_with(text: &str, max_lines: usize, key: bool, fits: impl Fn(usize, &str) -> bool) -> (Vec<String>, bool) {
    let mut lines: Vec<String> = Vec::new();
    let mut rest: Vec<char> = text.chars().collect();
    while !rest.is_empty() && lines.len() < max_lines {
        let last = lines.len() + 1 == max_lines;
        let all: String = rest.iter().collect();
        if fits(lines.len(), &all) {
            lines.push(all);
            rest.clear();
            break;
        }
        // Longest prefix that fits, with room for the ellipsis on the last line.
        let mut n = rest.len();
        while n > 0 {
            let mut cand: String = rest[..n].iter().collect();
            if last {
                cand = format!("{}…", cand.trim_end());
            }
            if fits(lines.len(), &cand) {
                break;
            }
            n -= 1;
        }
        if n == 0 {
            // Nothing fits on this line: end the previous one with `…` instead.
            if let Some(previous) = lines.pop() {
                let mut chars: Vec<char> = previous.chars().collect();
                while !chars.is_empty() {
                    let cand = format!("{}…", chars.iter().collect::<String>().trim_end());
                    if fits(lines.len(), &cand) {
                        lines.push(cand);
                        break;
                    }
                    chars.pop();
                }
            }
            break;
        }
        // Prefer a break after a space (or a separator on keys) unless, on the dial, that
        // wastes most of the line; never leave a leading `-` or `/` alone on a line.
        if !last && n < rest.len() && !(key && rest[n] == ' ')
            && let Some(sp) = rest[..n].iter().rposition(|c| *c == ' ' || key && matches!(c, '/' | '-'))
            && if key { sp > 0 } else { sp * 2 >= n }
        {
            n = sp + 1;
        }
        let line: String = rest[..n].iter().collect::<String>().trim().to_owned();
        rest.drain(..n);
        while rest.first() == Some(&' ') {
            rest.remove(0);
        }
        lines.push(if last && !rest.is_empty() { format!("{line}…") } else { line });
    }
    (lines, !rest.is_empty())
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

/// Standalone transport labels, laid out for a 72 px key and scaled to the middle of merged
/// ones. Many system fonts lack these symbols, and a text-sized glyph would use little of the key.
fn draw_transport(img: &mut RgbImage, label: &str, fg: Color) -> bool {
    let label = label.strip_suffix(['\u{fe0e}', '\u{fe0f}']).unwrap_or(label);
    if !matches!(label, "⏮" | "⏯" | "⏭") {
        return false;
    }
    // Mirror the next-track face for previous. Blend the sloping edges
    // over one pixel so the triangles stay smooth after JPEG encoding.
    let (w, h) = img.dimensions();
    let side = w.min(h);
    let scale = side as f32 / KEY_SIZE as f32;
    let (x0, y0) = ((w - side) / 2, (h - side) / 2);
    for row in side / 4..side * 3 / 4 {
        let height = 18.0 - ((row as f32 + 0.5) / scale - 36.0).abs();
        for column in side / 6..side * 5 / 6 {
            let x = column as f32 / scale;
            let triangle = |left: f32, width: f32| {
                if x < left { 0.0 } else { ((height * width / 18.0 - (x - left)) * scale).clamp(0.0, 1.0) }
            };
            let coverage = if label == "⏯" {
                if (41.0..47.0).contains(&x) || (52.0..58.0).contains(&x) { 1.0 } else { triangle(14.0, 23.0) }
            } else if x >= 54.0 {
                1.0
            } else {
                triangle(12.0, 20.0).max(triangle(32.0, 20.0))
            };
            let col = if label == "⏮" { side - 1 - column } else { column };
            let pixel = img.get_pixel_mut(x0 + col, y0 + row);
            let [r, g, b] = pixel.0;
            let color = mix(Color::new(r, g, b), fg, coverage);
            *pixel = Rgb([color.r, color.g, color.b]);
        }
    }
    true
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

/// Darken the bottom of cover art so text over it stays readable. With `shade = (start, ramp)`,
/// also darken from row `start` down, fading in over `ramp` px, for text that reaches higher.
fn darken_bottom(img: &mut RgbImage, shade: Option<(f32, f32)>) {
    let h = img.height() as f32;
    for (_, y, p) in img.enumerate_pixels_mut() {
        let mut t = ((y as f32 / h - 0.45) / 0.55).clamp(0.0, 1.0) * 0.8;
        if let Some((start, ramp)) = shade {
            t = t.max(((y as f32 - start) / ramp).clamp(0.0, 1.0) * 0.6);
        }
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
mod session_progress_tests {
    use super::*;

    fn session(doing: Option<&str>, progress: Option<f32>) -> LiveData {
        LiveData::Session {
            name: "openmasterhub".into(),
            status: Status::Working,
            color: Color::new(0, 0x60, 0xff),
            frame: 0,
            checked: false,
            above: None,
            below: None,
            doing: doing.map(Into::into),
            progress,
        }
    }

    /// Set `OMH_PREVIEW_DIR` to also write the faces as PNGs, to look at.
    fn keep(img: &RgbImage, name: &str) {
        if let Some(dir) = std::env::var_os("OMH_PREVIEW_DIR") {
            img.save(std::path::Path::new(&dir).join(format!("{name}.png"))).unwrap();
        }
    }

    #[test]
    fn the_dial_shows_a_session_with_its_progress() {
        let r = Renderer::new(None);
        let ring = r.render_rgb(&Face::default(), DIAL_SIZE, None, Some(&session(Some("Fixing the tilt test"), None)));
        let half = r.render_rgb(&Face::default(), DIAL_SIZE, None, Some(&session(Some("Migrating 3 of 5 tables"), Some(0.6))));
        let key = r.render_rgb(&Face::default(), KEY_SIZE, None, Some(&session(Some("Fixing"), None)));
        keep(&ring, "dial-session");
        keep(&half, "dial-session-progress");
        keep(&key, "key-session");
        // A full ring in the status colour at the left edge; the progress ring's track is grey
        // there, as it starts at the bottom left.
        let left = |img: &RgbImage| img.get_pixel((DIAL_SIZE as f32 * 0.035) as u32, DIAL_SIZE / 2).0;
        assert!(left(&ring)[2] > 200, "{:?}", left(&ring));
        // The progress ring's top is filled (60% of the sweep passes 12 o'clock).
        let top = half.get_pixel(DIAL_SIZE / 2, (DIAL_SIZE as f32 * 0.08) as u32).0;
        assert!(top[2] > 200, "{top:?}");
        // Keys are as before: no ring.
        assert!(key.get_pixel(1, KEY_SIZE / 2).0[2] < 200);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport_keys_are_themed_and_font_independent() {
        let renderer = Renderer { font: None };
        let key = |label: &str| {
            let face = Face {
                label: Some(label.into()),
                background: crate::config::Color::parse("#123456"),
                text_color: crate::config::Color::parse("#abcdef"),
                ..Default::default()
            };
            renderer.render_rgb(&face, KEY_SIZE, None, None)
        };
        let bg = Rgb([0x12, 0x34, 0x56]);
        let fg = Rgb([0xab, 0xcd, 0xef]);
        let play = key("⏯");
        let next = key("⏭");
        assert_eq!(key("⏮"), image::imageops::flip_horizontal(&next));
        assert_eq!(key("⏯\u{fe0f}"), play);
        assert_eq!(key("⏭\u{fe0e}"), next);
        assert_eq!(next[(56, 20)], fg);
        assert_eq!(next[(14, 36)], fg);
        assert_eq!(next[(34, 36)], fg);
        assert_eq!(play[(15, 36)], fg);
        assert_eq!(play[(44, 36)], fg);
        assert_eq!(play[(50, 36)], bg);
        assert_eq!(play[(55, 36)], fg);
        assert_eq!(play[(0, 0)], bg);
        assert!(key("⏯ Music").pixels().all(|p| *p == bg));
    }

    #[test]
    fn merged_faces_fill_their_keys() {
        let r = Renderer::new(None);
        let art = RgbaImage::from_pixel(50, 50, image::Rgba([200, 40, 40, 255]));
        let media = |art| LiveData::Media { title: "A rather long song title".into(), artist: "Some Artist".into(), art };
        let text = || LiveData::Text { text: "12:34".into(), caption: Some("Mon 12".into()) };
        let gauge = || LiveData::Gauge { fraction: 0.42, text: "42%".into(), caption: "CPU".into() };
        let session = LiveData::Session {
            name: "openmasterhub".into(),
            status: Status::Working,
            color: Color::new(0, 0x60, 0xff),
            frame: 0,
            checked: false,
            above: None,
            below: None,
            doing: Some("Fixing the tests".into()),
            progress: None,
        };
        let lamp = LiveData::Lamp { text: "REC".into(), caption: Some("0:42".into()), lit: Some(Color::new(200, 0, 0)) };
        let card = LiveData::Card { caption: "Tests".into(), name: "Build it".into(), sub: "Running".into(), ring: Color::new(0, 200, 0) };
        let label = Face { label: Some("Switch audio output".into()), ..Default::default() };
        let icon = Face { label: Some("Music".into()), icon: Some("music".into()), ..Default::default() };
        let play = Face { label: Some("⏯".into()), ..Default::default() };
        let picture = Face { label: Some("Cover".into()), ..Default::default() };
        let plain = Face::default();
        let cases: Vec<(&str, &Face, Option<LiveData>, bool)> = vec![
            ("media", &plain, Some(media(Some(art.clone()))), false),
            ("media-no-art", &plain, Some(media(None)), false),
            ("clock", &plain, Some(text()), false),
            ("gauge", &plain, Some(gauge()), false),
            ("session", &plain, Some(session), false),
            ("lamp", &plain, Some(lamp), false),
            ("card", &plain, Some(card), false),
            ("label", &label, None, false),
            ("icon", &icon, None, false),
            ("play", &play, None, false),
            ("picture", &picture, None, true),
        ];
        for span in [(2, 1), (1, 2), (2, 2), (3, 1), (1, 3), (3, 2), (5, 3)] {
            let size = merged_px(span, 0);
            for (name, face, live, pictured) in &cases {
                let pic = pictured.then(|| place(DynamicImage::ImageRgba8(art.clone()), size, ImageFit::Fit));
                let img = r.render_merged(face, span, pic.as_ref(), live.as_ref(), 0);
                assert_eq!(img.dimensions(), size);
                if let Some(dir) = std::env::var_os("OMH_PREVIEW_DIR") {
                    img.save(Path::new(&dir).join(format!("{name}-{}x{}.png", span.0, span.1))).unwrap();
                }
            }
            // The cover takes the square at the start of an oblong, without a shade.
            let cover = r.render_merged(&plain, span, None, cases[0].2.as_ref(), 0);
            let side = size.0.min(size.1);
            assert!(size.0 == size.1 || cover.get_pixel(side - 2, side - 2).0[0] > 190, "{span:?}");
            // A quarter turn lays the face out for the user, then turns it as a whole.
            let upright = r.render_area(&plain, (size.1, size.0), None, cases[0].2.as_ref());
            assert_eq!(r.render_merged(&plain, span, None, cases[0].2.as_ref(), 90), turned(upright, 90));
        }
        let img = RgbImage::from_fn(144, 72, |x, _| Rgb([(x / 72) as u8, 0, 0]));
        assert!(tile(&img, 1, 0).pixels().all(|p| p.0[0] == 1));
    }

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
            let p = place(wide.clone(), (KEY_SIZE, KEY_SIZE), how);
            (p.width(), p.height())
        };
        assert_eq!(size(ImageFit::Fit), (72, 36));
        assert_eq!(size(ImageFit::Fill), (72, 72));
        assert_eq!(size(ImageFit::Center), (72, 72));
    }


    fn dial_renderer() -> Renderer {
        let font = std::env::var_os("PREVIEW_FONT").map(PathBuf::from);
        let renderer = Renderer::new(font.as_deref());
        assert!(renderer.font.is_some(), "a system font is required to test dial layout");
        renderer
    }

    fn assert_inside(img: &RgbImage, range: std::ops::Range<u32>) {
        let radius = DIAL_SIZE as f32 / 2.0;
        let mut pixels = 0;
        for (x, y, pixel) in img.enumerate_pixels() {
            if range.contains(&y) && pixel[0] > 40 {
                let distance = (x as f32 + 0.5 - radius).hypot(y as f32 + 0.5 - radius);
                assert!(distance <= radius - 2.0, "text pixel at ({x}, {y}) is outside the round screen");
                pixels += 1;
            }
        }
        assert!(pixels > 0, "no text in {range:?}");
    }

    #[test]
    fn dial_text_stays_inside_the_circle() {
        let renderer = dial_renderer();
        for art in [None, Some(RgbaImage::from_pixel(16, 16, image::Rgba([0, 90, 120, 255])))] {
            let live = LiveData::Media {
                title: "An extremely long song title that cannot possibly fit".into(),
                artist: "Some Artist With A Very Long Name Indeed".into(),
                art,
            };
            let img = renderer.render_rgb(&Face::default(), DIAL_SIZE, None, Some(&live));
            assert_inside(&img, 0..180);
            assert_inside(&img, 180..DIAL_SIZE);
        }
    }

    #[test]
    fn media_outline_only_colours_text_over_cover_art() {
        let renderer = dial_renderer();
        let base: Face = serde_json::from_str(r##"{"outline_color":"#ff0000"}"##).unwrap();
        let inherited = Face::default().over(&base);
        let plain = Face::default();
        let art = RgbaImage::from_pixel(16, 16, image::Rgba([255, 255, 255, 255]));
        for size in [KEY_SIZE, DIAL_SIZE] {
            for (title, artist) in [("Title", ""), ("", "Artist")] {
                let media = |art| LiveData::Media { title: title.into(), artist: artist.into(), art };
                let draw = |face, art| renderer.render_rgb(face, size, None, Some(&media(art)));
                let custom = draw(&inherited, Some(art.clone()));
                assert!(custom.pixels().any(|p| p[0] > 200 && p[1] < 50 && p[2] < 50));
                let default = draw(&plain, Some(art.clone()));
                assert!(default.pixels().any(|p| p.0.iter().all(|&v| v < 20)));
                assert_eq!(draw(&plain, None), draw(&inherited, None));
            }
        }
    }

    #[test]
    fn long_titles_stay_readable_on_bright_covers() {
        let renderer = dial_renderer();
        let live = LiveData::Media {
            title: "An extremely long song title that cannot possibly fit".into(),
            artist: "Somebody".into(),
            art: Some(RgbaImage::from_pixel(16, 16, image::Rgba([200, 200, 200, 255]))),
        };
        let img = renderer.render_rgb(&Face::default(), DIAL_SIZE, None, Some(&live));
        // The cover is grey (200); only the white title reaches 250.
        let top = img.rows().position(|row| row.into_iter().any(|p| p[0] >= 250)).expect("a title") as u32;
        let darkest = (0..DIAL_SIZE).map(|x| img.get_pixel(x, top)[0]).min().unwrap();
        assert!(darkest < 120, "cover behind the title's first row is not darkened ({darkest})");
    }

    #[test]
    fn picture_labels_and_card_captions_shrink_without_truncation() {
        let renderer = dial_renderer();
        let size = DIAL_SIZE as f32;
        let picture = RgbaImage::from_pixel(16, 16, image::Rgba([0, 90, 120, 255]));
        let white = Color::new(255, 255, 255);
        let full_line = |img: &RgbImage, text: &str, center, px: f32, color, rows: std::ops::Range<u32>| {
            assert_inside(img, rows.clone());
            let matches = (0..px as usize).any(|step| {
                let mut reference = RgbImage::new(DIAL_SIZE, DIAL_SIZE + 1);
                renderer.text(&mut reference, text, center, px - step as f32, size, color);
                let section = |image: &RgbImage| image::imageops::crop_imm(image, 0, rows.start, DIAL_SIZE, rows.len() as u32).to_image();
                section(img) == section(&reference)
            });
            assert!(matches, "expected the full line: {text}");
        };
        for label in ["Volume", "Spotify", "Discord Mute"] {
            let face = Face { label: Some(label.into()), ..Default::default() };
            let img = renderer.render_rgb(&face, DIAL_SIZE, Some(&picture), None);
            full_line(&img, label, size * 0.86, size * 0.2, white, 181..DIAL_SIZE);
        }
        let sub = "A fairly long sub caption line here";
        let card = LiveData::Card {
            caption: "Setup".into(), name: "Wire the CLI sandbox into the build pipeline".into(),
            sub: sub.into(), ring: Color::new(0, 0, 0),
        };
        let img = renderer.render_rgb(&Face::default(), DIAL_SIZE, None, Some(&card));
        assert_inside(&img, 0..88);
        assert_inside(&img, 88..120);
        assert_inside(&img, 120..155);
        full_line(&img, sub, size * 0.69, size * 0.065, dim(white), 155..DIAL_SIZE);
    }

    #[test]
    fn long_card_details_end_in_an_ellipsis() {
        let renderer = dial_renderer();
        let black = Color::new(0, 0, 0);
        let long = "Waiting for approval to run the integration tests on every host";
        for (size, smallest) in [(KEY_SIZE, KEY_SIZE as f32 * 0.065), (DIAL_SIZE, 8.0)] {
            let s = size as f32;
            let draw = |sub: &str| {
                let card = LiveData::Card { caption: String::new(), name: String::new(), sub: sub.into(), ring: black };
                renderer.render_rgb(&Face::default(), size, None, Some(&card))
            };
            let canvas = RgbImage::new(size, size);
            let cut: Vec<String> = (1..long.len()).rev().map(|n| format!("{}…", long[..n].trim_end())).collect();
            let expected = cut.iter().find(|line| renderer.fits(&canvas, line, s * 0.69, smallest, s * 0.66)).unwrap();
            let img = draw(long);
            assert!(img == draw(expected), "expected {expected:?} at {size} px");
            // The start and end stay clear of the screen edge.
            let margin = (s * 0.15) as u32;
            assert!(img.enumerate_pixels().all(|(x, _, p)| (margin..size - margin).contains(&x) || p.0 == [0; 3]));
            // A short line is drawn as it is.
            let mut plain = canvas.clone();
            renderer.text(&mut plain, "Needs input", s * 0.69, s * 0.065, s * 0.66, dim(Color::new(255, 255, 255)));
            assert!(draw("Needs input") == plain);
        }
    }

    #[test]
    fn lower_wrapped_line_fits_and_nothing_is_drawn_past_the_rim() {
        let renderer = dial_renderer();
        let mut img = RgbImage::new(DIAL_SIZE, DIAL_SIZE);
        let white = Color::new(255, 255, 255);
        renderer.text(&mut img, "X", 240.0, 30.0, 216.0, white);
        assert!(img.as_raw().iter().all(|channel| *channel == 0));
        renderer.two_lines(&mut img, "Wire the CLI sandbox into the build pipeline", 199.2, 36.0, 220.8, white);
        assert_inside(&img, 0..199);
        assert_inside(&img, 199..DIAL_SIZE);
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

    #[test]
    fn key_labels_prefer_word_and_separator_breaks() {
        let lines = |label| wrap_with(label, 3, true, |_, line| line.chars().count() <= 6);
        assert_eq!(lines("Play/Pause").0, ["Play/", "Pause"]);
        assert_eq!(lines("Go-back").0, ["Go-", "back"]);
        assert_eq!(lines("A long word").0, ["A long", "word"]);
        assert_eq!(lines("Switch to app").0, ["Switch", "to app"]);
        assert_eq!(lines("Screenshot").0, ["Screen", "shot"]);
        assert!(lines("Open the team standup notes").1);
        assert_eq!(lines("-abcdefgh").0, ["-abcde", "fgh"]);
    }

    /// Runs of rows with ink, i.e. lines of text.
    fn text_lines(img: &RgbImage) -> usize {
        let inked: Vec<bool> = img.rows().map(|mut row| row.any(|p| p[0] > 100)).collect();
        inked.windows(2).filter(|w| w[1] && !w[0]).count() + usize::from(inked[0])
    }

    #[test]
    fn key_labels_keep_single_words_whole() {
        let renderer = dial_renderer();
        let key = |label: &str| {
            let face = Face { label: Some(label.into()), ..Default::default() };
            text_lines(&renderer.render_rgb(&face, KEY_SIZE, None, None))
        };
        // Line counts beyond these depend on the system font (CI runs three).
        assert_eq!(key("Screenshot"), 1);
        assert_eq!(key("Microphone"), 1);
        assert!(key("Toggle do not disturb") > 1);
        assert!(key("Supercalifragilisticexpialidocious") > 1);
    }

    /// Writes key label previews: `PREVIEW_DIR=/some/dir
    /// PREVIEW_FONT=/path.ttf cargo test -p masterhub-core preview_key -- --ignored`
    #[test]
    #[ignore]
    fn preview_key_labels() {
        let dir = std::env::var("PREVIEW_DIR").expect("PREVIEW_DIR");
        let font = std::env::var("PREVIEW_FONT").ok().map(PathBuf::from);
        let r = Renderer::new(font.as_deref());
        let labels = ["Vol +", "Terminal", "Screenshot", "Take screenshot", "Microphone", "Play/Pause", "More sessions", "Next page", "Toggle do not disturb", "Open the team standup notes", "Supercalifragilistic"];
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
        let fits = |_: usize, text: &str| text.chars().count() <= 10;
        assert_eq!(wrap("openmasterhub", 2, fits).0, ["openmaster", "hub"]);
        assert_eq!(wrap("openmasterhub-protocol", 2, fits).0, ["openmaster", "hub-proto…"]);
        assert_eq!(wrap("short", 2, fits).0, ["short"]);
        assert_eq!(wrap("Wire the CLI sandbox into", 2, fits).0, ["Wire the", "CLI sandb…"]);
        assert_eq!(wrap("Take a look at", 2, fits).0, ["Take a", "look at"]);
        assert!(!wrap("To Be Continued…", 2, fits).1);
        assert!(wrap("Continued… extra", 1, fits).1);
        assert_eq!(wrap("wide", 1, |_, _| false), (Vec::new(), true));
        // No room on the second line: the first one carries the `…`.
        let first_only = |index: usize, text: &str| index == 0 && text.chars().count() <= 10;
        assert_eq!(wrap("openmasterhub-protocol", 2, first_only), (vec!["openmaste…".to_owned()], true));
    }

    #[test]
    fn session_background_takes_status_colour() {
        let r = Renderer { font: None };
        let color = Color::new(0, 200, 100);
        for status in [Status::Working, Status::Ready, Status::Attention] {
            let live = LiveData::Session { name: "x".into(), status, color, frame: 0, checked: false, above: None, below: None, doing: None, progress: None };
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
            |above, below| LiveData::Session { name: String::new(), status: Status::Ready, color, frame: 0, checked: false, above, below, doing: None, progress: None };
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
            let live = LiveData::Session { name: String::new(), status: Status::Ready, color, frame: 0, checked, above: None, below: None, doing: None, progress: None };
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

#[cfg(test)]
mod dial_session_tests {
    use super::*;

    /// Set `OMH_PREVIEW_DIR` to also write the faces as PNGs, to look at.
    fn keep(img: &RgbImage, name: &str) {
        if let Some(dir) = std::env::var_os("OMH_PREVIEW_DIR") {
            img.save(std::path::Path::new(&dir).join(format!("{name}.png"))).unwrap();
        }
    }

    #[test]
    fn questions_shrink_before_they_are_cut() {
        let r = Renderer::new(None);
        let q = |text: &str| LiveData::Question { caption: "openmasterhub".into(), text: text.into(), ring: Color::new(0xff, 0x40, 0) };
        let short = r.render_rgb(&Face::default(), DIAL_SIZE, None, Some(&q("Ship it?")));
        let long = r.render_rgb(
            &Face::default(),
            DIAL_SIZE,
            None,
            Some(&q("Apply the migration to the production database now, or wait for the backup to finish first?")),
        );
        keep(&short, "dial-question-short");
        keep(&long, "dial-question-long");
        // Nothing drawn in the corners, outside the round screen.
        for img in [&short, &long] {
            for (x, y) in [(2, 2), (DIAL_SIZE - 3, 2), (2, DIAL_SIZE - 3), (DIAL_SIZE - 3, DIAL_SIZE - 3)] {
                assert_eq!(img.get_pixel(x, y).0, [0, 0, 0]);
            }
        }
    }
}

#[cfg(test)]
mod display_regressions;
