//! Colours: the dark and light themes, and one hue per bus line.

use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use ratatui::style::Color;
use serde::{Deserialize, Serialize};

/// Own background, so it looks the same on any terminal theme; blues from the operator's site.
pub(super) struct Theme {
    pub(super) bg: Color,
    pub(super) surface: Color,
    pub(super) panel: Color,
    pub(super) field: Color,
    pub(super) fg: Color,
    pub(super) muted: Color,
    pub(super) primary: Color,
    pub(super) accent: Color,
    pub(super) success: Color,
    pub(super) warning: Color,
    pub(super) error: Color,
    pub(super) river: Color,
    pub(super) road: Color,
    pub(super) road_minor: Color,
    pub(super) stop: Color,
}

static TRUECOLOR: LazyLock<bool> = LazyLock::new(|| {
    std::env::var("COLORTERM").is_ok_and(|v| v.contains("truecolor") || v.contains("24bit"))
});
static LIGHT: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Appearance {
    Dark,
    Light,
}

impl Appearance {
    pub(super) fn toggled(self) -> Self {
        match self {
            Appearance::Dark => Appearance::Light,
            Appearance::Light => Appearance::Dark,
        }
    }
}

pub(super) fn appearance() -> Appearance {
    if LIGHT.load(Relaxed) {
        Appearance::Light
    } else {
        Appearance::Dark
    }
}

pub(super) fn set_appearance(appearance: Appearance) {
    LIGHT.store(appearance == Appearance::Light, Relaxed);
}

static DARK_THEME: LazyLock<Theme> = LazyLock::new(|| Theme {
    bg: rgb(0x0c111d),
    surface: rgb(0x141b2c),
    panel: rgb(0x1e2941),
    field: rgb(0x1a2b4b),
    fg: rgb(0xe4e9f2),
    muted: rgb(0x8d97ab),
    primary: rgb(0x3f9de3), // the site's button blue, a touch softer
    accent: rgb(0x9dcff5),
    success: rgb(0x8fc48a),
    warning: rgb(0xe0b25c),
    error: rgb(0xe0675c),
    river: rgb(0x2f6ea8),
    road: rgb(0x3b4459),
    road_minor: rgb(0x252d3f),
    stop: rgb(0x65708a),
});

static LIGHT_THEME: LazyLock<Theme> = LazyLock::new(|| Theme {
    bg: rgb(0xf4f7fb),
    surface: rgb(0xe9eef6),
    panel: rgb(0xd6e0ee),
    // Not lighter: in 256 colours it would land on the same grey as `panel`.
    field: rgb(0xcfdcef),
    fg: rgb(0x1b2333),
    muted: rgb(0x5f6b80),
    primary: rgb(0x1a73c2),
    accent: rgb(0x0d4f8f),
    success: rgb(0x2e6b34),
    warning: rgb(0x8f5300),
    error: rgb(0xb3261e),
    river: rgb(0x5a9bd8),
    road: rgb(0xb3bccb),
    road_minor: rgb(0xd3dae5),
    stop: rgb(0x8a94a8),
});

pub(super) fn theme() -> &'static Theme {
    match appearance() {
        Appearance::Dark => &DARK_THEME,
        Appearance::Light => &LIGHT_THEME,
    }
}

/// 24-bit colour where the terminal says it has it, else the nearest of the 256.
pub(super) fn rgb(hex: u32) -> Color {
    let [_, r, g, b] = hex.to_be_bytes();
    if *TRUECOLOR {
        Color::Rgb(r, g, b)
    } else {
        nearest_256(r, g, b)
    }
}

fn nearest_256(r: u8, g: u8, b: u8) -> Color {
    // The 256 palette has a 6x6x6 cube and a 24-step grey ramp: take whichever lands closer.
    const STEPS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let step = |v: u8| {
        (0..6u8)
            .min_by_key(|&i| v.abs_diff(STEPS[usize::from(i)]))
            .expect("six steps")
    };
    let (cr, cg, cb) = (step(r), step(g), step(b));
    let grey = ((u16::from(r) + u16::from(g) + u16::from(b)) / 3).saturating_sub(3) / 10;
    let grey = u8::try_from(grey.min(23)).expect("23 fits in a byte");
    let off = |to: [u8; 3]| -> u32 {
        [r, g, b]
            .iter()
            .zip(to)
            .map(|(v, t)| u32::from(v.abs_diff(t)).pow(2))
            .sum()
    };
    if off([8 + 10 * grey; 3]) < off([cr, cg, cb].map(|i| STEPS[usize::from(i)])) {
        Color::Indexed(232 + grey)
    } else {
        Color::Indexed(16 + 36 * cr + 6 * cg + cb)
    }
}

/// Muted hue per line: the operator's all-blue scheme is too close to tell lines apart.
pub(super) fn line_colour(line: &str) -> Color {
    let hex = match line {
        "1" => 0xd9665b,
        "2" => 0xe0935a,
        "3" => 0xdcc060,
        "4" => 0xa8c95f,
        "5" => 0x63b06a,
        "6" => 0x5bbf9f,
        "7" => 0x5fc8d2,
        "8" => 0x62a3db,
        "9" => 0x6f8be0,
        "10" | "28" => 0x9a8ae0,
        "11" => 0xbb7fd4,
        "12" => 0xd97fb0,
        "13" | "26" => 0xb98a6a,
        "14" => 0xa3a36b,
        "15" => 0xc9c4ba,
        "91" => 0x7f86b8,
        "92" => 0x9a80ac,
        _ => 0x8f8a80,
    };
    if appearance() == Appearance::Dark {
        return rgb(hex);
    }
    // The same hues, darkened to read on a light background.
    let [_, r, g, b] = hex.to_be_bytes();
    let dark = |v: u8| u32::from(v) * 7 / 10;
    rgb(dark(r) << 16 | dark(g) << 8 | dark(b))
}
