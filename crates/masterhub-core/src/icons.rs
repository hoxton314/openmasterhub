//! The built-in icons of `icon = "<name>"` faces: the Lucide set (`assets/lucide.json`, ISC, see
//! `assets/LUCIDE_LICENSE`), made by `app/scripts/gen-icons.mjs`. The app's picker reads the
//! same file.

use std::collections::HashMap;
use std::sync::OnceLock;

use image::{Rgba, RgbaImage};
use masterhub_proto::Rgb;
use resvg::{tiny_skia, usvg};

fn set() -> &'static HashMap<String, String> {
    static SET: OnceLock<HashMap<String, String>> = OnceLock::new();
    SET.get_or_init(|| serde_json::from_str(include_str!("../assets/lucide.json")).expect("bundled icon set"))
}

/// Is there an icon called `name`?
pub fn exists(name: &str) -> bool {
    set().contains_key(name)
}

/// The icon `name` as a `size`² picture drawn in `color`; `None` for an unknown name.
pub fn render(name: &str, color: Rgb, size: u32) -> Option<RgbaImage> {
    let body = set().get(name)?;
    let color = format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b);
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"24\" viewBox=\"0 0 24 24\" color=\"{color}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\">{body}</svg>"
    );
    let tree = usvg::Tree::from_str(&svg, &usvg::Options::default()).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(size, size)?;
    let scale = size as f32 / 24.0;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    Some(RgbaImage::from_fn(size, size, |x, y| {
        let p = pixmap.pixels()[(y * size + x) as usize].demultiply();
        Rgba([p.red(), p.green(), p.blue(), p.alpha()])
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_bundled_icon_draws_something() {
        assert!(set().len() > 1000);
        let blank: Vec<&String> = set().keys().filter(|n| render(n, Rgb::new(255, 0, 0), 24).is_none_or(|i| i.pixels().all(|p| p[3] == 0))).collect();
        assert!(blank.is_empty(), "{blank:?}");
        assert!(render("no-such-icon", Rgb::new(0, 0, 0), 24).is_none());
    }
}
