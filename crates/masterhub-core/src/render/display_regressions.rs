use super::{Color, DIAL_SIZE, Face, FontVec, KEY_SIZE, LiveData, Renderer, RgbImage};
use crate::config;
use image::Rgb;
use std::path::Path;

fn theme(background: Color, foreground: Color) -> Face {
    Face {
        background: Some(config::Color(background)),
        text_color: Some(config::Color(foreground)),
        ..Face::default()
    }
}

#[test]
fn display_pixels() {
    // Use the existing OFL fixture directly so a missing or invalid font cannot
    // silently switch to the host font or refresh baselines without labels.
    let font = include_bytes!("../../../masterhub-games-render/fonts/ChakraPetch-Bold.ttf");
    let renderer = Renderer {
        font: Some(FontVec::try_from_vec(font.to_vec()).unwrap()),
    };
    let dark = theme(Color::new(17, 22, 37), Color::new(100, 232, 211));
    let light = theme(Color::new(250, 241, 219), Color::new(57, 36, 92));
    let red = Color::new(221, 41, 61);
    let lamp = |lit| LiveData::Lamp {
        text: "REC".into(),
        caption: Some("Studio".into()),
        lit,
    };
    let gauge = |fraction, text: &str| LiveData::Gauge {
        fraction,
        text: text.into(),
        caption: "CPU".into(),
    };
    let question = LiveData::Question {
        caption: "Build".into(),
        text: "Should I restart the service after installing the new configuration?".into(),
        ring: red,
    };

    let cases = [
        (
            "key-short",
            KEY_SIZE,
            Face {
                label: Some("Go".into()),
                ..dark.clone()
            },
            None,
        ),
        (
            "key-long",
            KEY_SIZE,
            Face {
                label: Some("Switch audio output device".into()),
                ..light.clone()
            },
            None,
        ),
        ("key-off", KEY_SIZE, dark.clone(), Some(lamp(None))),
        ("key-on", KEY_SIZE, dark.clone(), Some(lamp(Some(red)))),
        (
            "dial-low",
            DIAL_SIZE,
            dark.clone(),
            Some(gauge(0.25, "25%")),
        ),
        ("dial-high", DIAL_SIZE, light, Some(gauge(0.875, "87.5%"))),
        ("dial-question", DIAL_SIZE, dark, Some(question)),
    ];

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let output = root.join("../../target/display-regressions");
    let refresh = std::env::var("OMH_REFRESH_DISPLAY").as_deref() == Ok("1");
    let mut failures = Vec::new();
    for (name, size, face, live) in cases {
        let actual = renderer.render_rgb(&face, size, None, live.as_ref());
        let path = root.join("tests/display").join(format!("{name}.png"));
        if refresh {
            actual.save(path).unwrap();
            continue;
        }
        let expected = image::open(&path).map(|img| img.into_rgb8());
        if expected.as_ref().is_ok_and(|img| img == &actual) {
            continue;
        }

        std::fs::create_dir_all(&output).unwrap();
        actual
            .save(output.join(format!("{name}-actual.png")))
            .unwrap();
        let reason = match expected {
            Err(error) => format!("cannot read baseline: {error}"),
            Ok(img) if img.dimensions() != actual.dimensions() => {
                format!(
                    "expected {:?}, got {:?}",
                    img.dimensions(),
                    actual.dimensions()
                )
            }
            Ok(img) => {
                let mut changed = 0;
                let diff = RgbImage::from_fn(actual.width(), actual.height(), |x, y| {
                    if img.get_pixel(x, y) == actual.get_pixel(x, y) {
                        Rgb([0, 0, 0])
                    } else {
                        changed += 1;
                        Rgb([255, 0, 255])
                    }
                });
                diff.save(output.join(format!("{name}-diff.png"))).unwrap();
                format!("{changed} pixel(s) changed")
            }
        };
        failures.push(format!("{}: {reason}", path.display()));
    }
    assert!(
        failures.is_empty(),
        "{}\nSee {} for actual images and pixel differences",
        failures.join("\n"),
        output.display()
    );
}
