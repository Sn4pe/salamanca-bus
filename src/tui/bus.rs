//! The pixel-art bus that pulls in on the Paradas tab.

use std::time::{Duration, Instant};

use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Stylize};
use ratatui::text::Line;

use super::App;
use super::theme::{rgb, theme};
use super::widgets::cells;

/// Pixel art, two pixels per cell, palette in `sprite_colour`; the bus faces the stop sign.
const BUS: [&str; 14] = [
    ".........DDDDDDDDDDDD...................",
    "..BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB..",
    ".BBBBBBBBBBBBBBBBBBBBBBBBSAASAASASASBBB.",
    ".BBBBBBBBBBBBBBBBBBBBBBBBSASASAASAASBBB.",
    ".BWWWWBWWWWWBddiddBWWWWWBWWWWWBddiddBWW.",
    ".BWWWWBWWWWWBddiddBWWWWWBWWWWWBddiddBWW.",
    ".BWWWWBWWWWWBddiddBWWWWWBWWWWWBddiddBWW.",
    ".BWWWWBWWWWWBddiddBWWWWWBWWWWWBddiddBWW.",
    ".LLLLLLLLLLLLddiddLLLLLLLLLLLLLddiddLLL.",
    ".TBBBBBBBBBBBddiddBBBBBBBBBBBBBddiddBBA.",
    ".BBBBBBBKKBBBBBBBBBBBBBBBBBBKKBBBBBBBBB.",
    ".DDDDDDKHHKDDDDDDDDDDDDDDDKHHKDDDDDDDDD.",
    ".......KHHK...............KHHK..........",
    "........KK.................KK...........",
];
const STOP_SIGN: [&str; 14] = [
    ".....", "FFFFF", "FBBBF", "FBBBF", "FFFFF", "..P..", "..P..", "..P..", "..P..", "..P..",
    "..P..", "..P..", "..P..", "..P..",
];
const BUS_WIDTH: i32 = 40;
/// The bus, a gap, the sign.
const SCENE_WIDTH: i32 = BUS_WIDTH + 2 + 5;
const DRIVE: Duration = Duration::from_millis(1800);
pub(super) const DOORS_OPEN: Duration = Duration::from_millis(2300);

impl App {
    /// The bus pulls in from the left, stops at the sign and opens its doors, once per run.
    pub(super) fn draw_bus(&mut self, frame: &mut Frame, area: Rect) {
        let since = self.bus_since.get_or_insert_with(Instant::now).elapsed();
        let parked = ((i32::from(area.width) - SCENE_WIDTH) / 2).max(0);
        let left = 1.0 - (since.as_secs_f64() / DRIVE.as_secs_f64()).min(1.0);
        // Out of sight at first, braking as it nears the sign.
        #[expect(
            clippy::cast_possible_truncation,
            reason = "within the bus's width plus the screen's"
        )]
        let x = parked - (f64::from(parked + BUS_WIDTH) * left.powi(3)).round() as i32;
        let spoke = x.rem_euclid(4) as usize;
        let doors = if since >= DOORS_OPEN {
            Doors::Open
        } else {
            Doors::Closed
        };
        let paint = |pixel, col, row| sprite_colour(pixel, col, row, spoke, doors);
        draw_sprite(frame, area, parked + BUS_WIDTH + 2, &STOP_SIGN, paint);
        draw_sprite(frame, area, x, &BUS, paint);
        let road = Rect {
            y: area.y + 7,
            height: 1,
            ..area
        };
        frame.render_widget(
            Line::from("▀".repeat(area.width.into()).fg(theme().road)),
            road,
        );
    }
}

/// `sprite` drawn `x` cells from `area`'s left edge, clipped to it; `None` pixels are see-through.
fn draw_sprite(
    frame: &mut Frame,
    area: Rect,
    x: i32,
    sprite: &[&str],
    colour: impl Fn(u8, usize, usize) -> Option<Color>,
) {
    for (row, pair) in sprite.chunks(2).enumerate() {
        let (top, bottom) = (pair[0].as_bytes(), pair[1].as_bytes());
        for col in 0..top.len() {
            let on_screen = i32::from(area.x) + x + i32::from(cells(col));
            let (Ok(sx), sy) = (u16::try_from(on_screen), area.y + cells(row)) else {
                continue;
            };
            if !area.contains(Position::new(sx, sy)) {
                continue;
            }
            let cell = &mut frame.buffer_mut()[(sx, sy)];
            match (
                colour(top[col], col, 2 * row),
                colour(bottom[col], col, 2 * row + 1),
            ) {
                (Some(top), Some(bottom)) => cell.set_char('▀').set_fg(top).set_bg(bottom),
                (Some(top), None) => cell.set_char('▀').set_fg(top),
                (None, Some(bottom)) => cell.set_char('▄').set_fg(bottom),
                (None, None) => cell,
            };
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Doors {
    Closed,
    Open,
}

/// `spoke` is which of a hub's four pixels is lit, so the wheels turn.
/// The bus keeps its own colours in both themes; only the sign's frame follows the theme.
fn sprite_colour(pixel: u8, x: usize, y: usize, spoke: usize, doors: Doors) -> Option<Color> {
    let hex = match pixel {
        b'F' => return Some(theme().fg),
        b'B' => 0x3f9de3,
        b'i' if doors == Doors::Closed => 0x3f9de3,
        b'D' => 0x2f6ea8,
        b'W' => 0x9dcff5,
        b'd' if doors == Doors::Closed => 0x9dcff5,
        b'd' | b'i' | b'S' => 0x1e2941,
        b'L' => 0xe4e9f2,
        b'A' => 0xe0b25c,
        b'T' => 0xe0675c,
        b'K' | b'P' => 0x8d97ab,
        b'H' => {
            // The hub's pixels clockwise from the top left; the wheels are 19 apart.
            let (dx, dy) = ((x + 11) % 19, y - 11);
            let clockwise = if dy == 0 { dx } else { 3 - dx };
            if clockwise == spoke {
                0xe4e9f2
            } else {
                0x65708a
            }
        }
        _ => return None,
    };
    Some(rgb(hex))
}
