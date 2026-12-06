use std::ops::ControlFlow::{self, Break, Continue};

use ratatui::crossterm::event::{
    KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::Position;

use crate::api;

use super::map::{MapFrame, View, lines_on_road};
use super::palette::Palette;
use super::settings::save_favourites;
use super::worker::lock;
use super::{App, Drag, Hit, Tab};

/// Which way to move through a list.
#[derive(Clone, Copy)]
enum Step {
    Next,
    Previous,
}

impl App {
    pub(super) fn on_mouse(&mut self, mouse: MouseEvent) -> ControlFlow<()> {
        let at = Position::new(mouse.column, mouse.row);
        self.mouse = Some(at);
        let on_map = lock(&self.shared).tab == Tab::Map;
        let over_map =
            on_map && self.palette.is_none() && self.map_frame.is_some_and(|m| m.area.contains(at));
        match mouse.kind {
            MouseEventKind::ScrollDown | MouseEventKind::ScrollUp if over_map => {
                let closer = mouse.kind == MouseEventKind::ScrollUp;
                self.zoom(if closer { 0.8 } else { 1.25 }, Some(at));
                Continue(())
            }
            MouseEventKind::ScrollDown | MouseEventKind::ScrollUp
                if on_map && self.palette.is_none() =>
            {
                self.cycle_line(if mouse.kind == MouseEventKind::ScrollDown {
                    Step::Next
                } else {
                    Step::Previous
                });
                Continue(())
            }
            MouseEventKind::ScrollDown => self.on_key(KeyCode::Down.into()),
            MouseEventKind::ScrollUp => self.on_key(KeyCode::Up.into()),
            MouseEventKind::Down(MouseButton::Left) if over_map => {
                self.drag = self.map_frame.map(|m| Drag {
                    from: at,
                    start: self.view.unwrap_or(m.view()),
                });
                Continue(())
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                // A click without movement leaves the view as it was.
                if let (Some(Drag { from, start }), Some(m)) = (self.drag, self.map_frame)
                    && at != from
                {
                    let (w, h) = m.cell();
                    let dx = f64::from(at.x) - f64::from(from.x);
                    let dy = f64::from(at.y) - f64::from(from.y);
                    let centre = (start.centre.0 - dx * w, start.centre.1 + dy * h);
                    self.view = Some(View { centre, ..start }.clamped());
                }
                Continue(())
            }
            MouseEventKind::Up(MouseButton::Left) => {
                self.drag = None;
                Continue(())
            }
            MouseEventKind::Down(MouseButton::Left) if self.palette.is_some() => {
                // Nothing under the palette takes the click: outside it, the click only closes it.
                let hit = self.hits.iter().rev().find(|(rect, _)| rect.contains(at));
                match hit.map(|(_, hit)| hit.clone()) {
                    Some(Hit::Command(i)) => {
                        self.palette = None;
                        return self
                            .palette_commands()
                            .get(i)
                            .copied()
                            .map_or(Continue(()), |c| self.run(c));
                    }
                    _ => self.palette = None,
                }
                Continue(())
            }
            MouseEventKind::Down(MouseButton::Left) => {
                let hit = self
                    .hits
                    .iter()
                    .rev()
                    .find(|(rect, _)| rect.contains(at))
                    .map(|(_, hit)| hit.clone());
                match hit {
                    Some(Hit::Key(code)) => return self.on_key(code.into()),
                    Some(Hit::Tab(tab)) => lock(&self.shared).tab = tab,
                    // A second click on the chosen stop saves it, like Enter.
                    Some(Hit::Result(i)) if self.results.selected() == Some(i) => {
                        return self.on_key(KeyCode::Enter.into());
                    }
                    Some(Hit::Result(i)) => self.results.select(Some(i)),
                    Some(Hit::Favourite(i)) => self.selected = i,
                    Some(Hit::Line(line)) => {
                        self.line = line;
                        self.view = None;
                    }
                    Some(Hit::Palette) => self.palette = Some(Palette::default()),
                    Some(Hit::Command(_)) | None => {}
                }
                Continue(())
            }
            _ => Continue(()),
        }
    }

    pub(super) fn on_key(&mut self, key: KeyEvent) -> ControlFlow<()> {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && key.code == KeyCode::Char('c') {
            return Break(());
        }
        if ctrl && key.code == KeyCode::Char('p') {
            self.palette = match self.palette {
                Some(_) => None,
                None => Some(Palette::default()),
            };
            return Continue(());
        }
        if self.palette.is_some() {
            return self.on_palette_key(key.code);
        }
        // Its own handle, so the guard doesn't borrow `self` in the arms below.
        let shared = self.shared.clone();
        let mut s = lock(&shared);
        match (s.tab, key.code) {
            (Tab::Stops, KeyCode::Tab) | (Tab::Map, KeyCode::BackTab) => s.tab = Tab::Arrivals,
            (Tab::Arrivals, KeyCode::Tab) | (Tab::Stops, KeyCode::BackTab) => s.tab = Tab::Map,
            (Tab::Map, KeyCode::Tab) | (Tab::Arrivals, KeyCode::BackTab) => s.tab = Tab::Stops,

            (Tab::Stops, KeyCode::Char(c)) => {
                self.query.push(c);
                self.results.select(Some(0));
            }
            (Tab::Stops, KeyCode::Backspace) => {
                self.query.pop();
                self.results.select(Some(0));
            }
            (Tab::Stops, KeyCode::Esc) if !self.query.is_empty() => self.query.clear(),
            (Tab::Stops, KeyCode::Down) => self.results.select_next(),
            (Tab::Stops, KeyCode::Up) => self.results.select_previous(),
            (Tab::Stops, KeyCode::Enter) => {
                let found = api::search(&self.stops, &self.query);
                if let Some(stop) = self.results.selected().and_then(|i| found.get(i)) {
                    if !s.favourites.contains(&stop.id) {
                        s.favourites.push(stop.id.clone());
                        save_favourites(&s.favourites);
                    }
                    self.selected = s
                        .favourites
                        .iter()
                        .position(|id| *id == stop.id)
                        .unwrap_or(0);
                    s.tab = Tab::Arrivals;
                }
            }

            (_, KeyCode::Char('q') | KeyCode::Esc) => return Break(()),
            (_, KeyCode::Char('r')) => s.refresh = true,

            (Tab::Arrivals, KeyCode::Down | KeyCode::Char('j')) => {
                self.selected = (self.selected + 1).min(s.favourites.len().saturating_sub(1));
            }
            (Tab::Arrivals, KeyCode::Up | KeyCode::Char('k')) => {
                self.selected = self.selected.saturating_sub(1);
            }
            (Tab::Arrivals, KeyCode::Char('d') | KeyCode::Delete)
                if self.selected < s.favourites.len() =>
            {
                let id = s.favourites.remove(self.selected);
                s.arrivals.remove(&id);
                save_favourites(&s.favourites);
                self.selected = self.selected.min(s.favourites.len().saturating_sub(1));
            }

            (Tab::Map, KeyCode::Down | KeyCode::Right | KeyCode::Up | KeyCode::Left) => {
                drop(s);
                self.cycle_line(if matches!(key.code, KeyCode::Down | KeyCode::Right) {
                    Step::Next
                } else {
                    Step::Previous
                });
            }
            (Tab::Map, KeyCode::Char('+' | '=')) => self.zoom(0.8, None),
            (Tab::Map, KeyCode::Char('-')) => self.zoom(1.25, None),
            (Tab::Map, KeyCode::Char('0')) => self.view = None,
            (Tab::Map, KeyCode::Char(c @ ('w' | 'a' | 's' | 'd' | 'W' | 'A' | 'S' | 'D'))) => {
                if let Some(view) = self.view.or(self.map_frame.map(MapFrame::view)) {
                    // A quarter of the map per press.
                    let (step_lon, step_lat) = self.map_frame.map_or((0.0, 0.0), |m| {
                        ((m.lon[1] - m.lon[0]) / 4.0, (m.lat[1] - m.lat[0]) / 4.0)
                    });
                    let (dx, dy) = match c.to_ascii_lowercase() {
                        'a' => (-step_lon, 0.0),
                        'd' => (step_lon, 0.0),
                        'w' => (0.0, step_lat),
                        _ => (0.0, -step_lat),
                    };
                    let centre = (view.centre.0 + dx, view.centre.1 + dy);
                    self.view = Some(View { centre, ..view }.clamped());
                }
            }
            _ => {}
        }
        Continue(())
    }

    /// All lines, then each line with a bus on the road, then all again.
    fn cycle_line(&mut self, step: Step) {
        let s = lock(&self.shared);
        let mut options: Vec<Option<String>> = vec![None];
        options.extend(
            lines_on_road(&s.positions)
                .into_iter()
                .map(|road| Some(road.line)),
        );
        let at = options.iter().position(|o| *o == self.line).unwrap_or(0);
        let step = match step {
            Step::Next => 1,
            Step::Previous => options.len() - 1,
        };
        self.line.clone_from(&options[(at + step) % options.len()]);
        self.view = None;
    }

    /// Around the pointer when there is one over the map, else around the middle.
    fn zoom(&mut self, factor: f64, at: Option<Position>) {
        let Some(m) = self.map_frame else { return };
        let view = self.view.unwrap_or(m.view());
        let at = at.map_or(view.centre, |at| m.point(at));
        self.view = Some(view.zoomed(factor, at));
    }
}
