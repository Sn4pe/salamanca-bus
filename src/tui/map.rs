//! The Mapa tab and the city map drawn on every tab.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::canvas::{Canvas, Line as Segment, Points};
use ratatui::widgets::{Block, Paragraph};
use serde::Deserialize;

use crate::api::{self, Stop, Vehicle};

use super::i18n::{ago, tr};
use super::theme::{line_colour, theme};
use super::widgets::{Focus, badge, cells, clip, panel};
use super::worker::Shared;
use super::{App, Hit};

pub(super) type Point = (f64, f64); // (lon, lat)

struct Landmark {
    es: &'static str,
    en: &'static str,
    at: Point,
}

const LANDMARKS: [Landmark; 4] = [
    Landmark {
        es: "Plaza Mayor",
        en: "Plaza Mayor",
        at: (-5.6640, 40.9650),
    },
    Landmark {
        es: "Estación de tren",
        en: "Train station",
        at: (-5.6487, 40.9722),
    },
    Landmark {
        es: "Hospital",
        en: "Hospital",
        at: (-5.6754, 40.9621),
    },
    Landmark {
        es: "Río Tormes",
        en: "Tormes river",
        at: (-5.6610, 40.9515),
    },
];

/// The map's line legend needs less.
const LEGEND_FROM: u16 = 100;

/// River and roads from OpenStreetMap, drawn under the stops.
#[derive(Deserialize)]
pub(super) struct Basemap {
    river: Vec<Vec<Point>>,
    main: Vec<Vec<Point>>,
    minor: Vec<Vec<Point>>,
    streets: Vec<Vec<Point>>,
}

/// A moved or zoomed Map tab: `height` degrees of latitude around `centre`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct View {
    pub(super) centre: Point,
    pub(super) height: f64,
}

/// About 170 m to 11 km tall, centre kept over the basemap so the city can't be lost.
const MIN_HEIGHT: f64 = 0.0015;
const MAX_HEIGHT: f64 = 0.1;
const AREA_LON: [f64; 2] = [-5.745, -5.615];
const AREA_LAT: [f64; 2] = [40.925, 40.995];
/// Below these degrees of longitude per column the map adds streets, then stop numbers.
const STREETS_FROM: f64 = 0.0006;
const STOP_NUMBERS_FROM: f64 = 0.00012;

impl View {
    pub(super) fn clamped(self) -> View {
        View {
            centre: (
                self.centre.0.clamp(AREA_LON[0], AREA_LON[1]),
                self.centre.1.clamp(AREA_LAT[0], AREA_LAT[1]),
            ),
            height: self.height.clamp(MIN_HEIGHT, MAX_HEIGHT),
        }
    }

    fn bounds(self, area: Rect) -> ([f64; 2], [f64; 2]) {
        let shrink = self.centre.1.to_radians().cos();
        let wanted = (f64::from(area.width.max(1)) * 2.0) / (f64::from(area.height.max(1)) * 4.0);
        let half_lon = self.height * wanted / shrink / 2.0;
        let (lon, lat) = self.centre;
        (
            [lon - half_lon, lon + half_lon],
            [lat - self.height / 2.0, lat + self.height / 2.0],
        )
    }

    /// Zoomed by `factor` (below 1 is closer) keeping `at` where it is on screen.
    pub(super) fn zoomed(self, factor: f64, at: Point) -> View {
        let height = (self.height * factor).clamp(MIN_HEIGHT, MAX_HEIGHT);
        let f = height / self.height;
        View {
            centre: (
                at.0 + (self.centre.0 - at.0) * f,
                at.1 + (self.centre.1 - at.1) * f,
            ),
            height,
        }
        .clamped()
    }
}

/// The map's inner area and the bounds it was last drawn with.
#[derive(Clone, Copy)]
pub(super) struct MapFrame {
    pub(super) area: Rect,
    pub(super) lon: [f64; 2],
    pub(super) lat: [f64; 2],
}

impl MapFrame {
    pub(super) fn view(self) -> View {
        View {
            centre: (
                f64::midpoint(self.lon[0], self.lon[1]),
                f64::midpoint(self.lat[0], self.lat[1]),
            ),
            height: self.lat[1] - self.lat[0],
        }
    }

    /// Degrees per column and per row.
    pub(super) fn cell(self) -> (f64, f64) {
        (
            (self.lon[1] - self.lon[0]) / f64::from(self.area.width.max(1)),
            (self.lat[1] - self.lat[0]) / f64::from(self.area.height.max(1)),
        )
    }

    /// The place under the middle of a cell; rows run down while latitude runs up.
    pub(super) fn point(self, at: Position) -> Point {
        let (w, h) = self.cell();
        (
            self.lon[0] + (f64::from(at.x - self.area.x) + 0.5) * w,
            self.lat[1] - (f64::from(at.y - self.area.y) + 0.5) * h,
        )
    }
}

/// What `draw_city` puts on a map, bottom layer first.
#[derive(Default)]
pub(super) struct City<'a> {
    /// The map is fitted to these, unless the user has moved it.
    pub(super) focus: &'a [Point],
    pub(super) view: Option<View>,
    pub(super) dots: &'a [Point],
    pub(super) bright: &'a [Point],
    pub(super) bright_colour: Color,
    pub(super) trails: Vec<(&'a [Point], Color)>,
    pub(super) labels: Vec<(Point, Span<'static>)>,
}

impl App {
    pub(super) fn draw_map(&mut self, frame: &mut Frame, area: Rect, s: &Shared) {
        let t = theme();
        let followed = |line: &str| self.line.as_deref().is_none_or(|l| l == line);
        let vehicles: Vec<&Vehicle> = s.positions.iter().filter(|v| followed(&v.line)).collect();
        let everything: Vec<Point> = self.stops.iter().filter_map(point).collect();
        let of_line: Vec<Point> = match &self.line {
            Some(line) => self
                .stops
                .iter()
                .filter(|stop| stop.lines.contains(line))
                .filter_map(point)
                .collect(),
            None => vec![],
        };
        // Trails of every bus at once are noise: only for the line being followed.
        let core = core(&everything);
        let trails = vehicles
            .iter()
            .filter(|_| self.line.is_some())
            .filter_map(|v| Some((s.trails.get(&v.id)?.as_slice(), line_colour(&v.line))))
            .collect();
        let mut labels: Vec<(Point, Span)> = self
            .stops
            .iter()
            .filter(|stop| s.favourites.contains(&stop.id))
            .filter_map(|stop| Some((point(stop)?, "★".fg(t.accent))))
            .collect();
        labels.extend(vehicles.iter().map(|v| {
            // Each bus is its line number. Following one line there is room for its heading too.
            let close = self.view.is_some_and(|v| v.height < 0.01);
            let label = match self.line {
                _ if close => {
                    Span::styled(format!(" {} {}", v.line, heading(v)), badge(&v.line).style)
                }
                Some(_) => {
                    Span::styled(format!(" {} {}", v.line, heading(v)), badge(&v.line).style)
                }
                None => Span::styled(v.line.clone(), badge(&v.line).style),
            };
            ((v.lon, v.lat), label)
        }));

        let (map, side) = if area.width >= LEGEND_FROM {
            let [map, _, side] = Layout::horizontal([
                Constraint::Min(0),
                Constraint::Length(2),
                Constraint::Length(36),
            ])
            .areas(area);
            (map, Some(side))
        } else {
            (area, None)
        };
        let age = s
            .positions_at
            .map_or(tr("cargando…", "loading…").to_owned(), ago);
        let title = match &self.line {
            Some(line) => format!(
                "{} {line} · {} {}",
                tr("Línea", "Line"),
                vehicles.len(),
                tr("autobuses", "buses")
            ),
            None => format!(
                "Salamanca · {} {}",
                vehicles.len(),
                tr("autobuses", "buses")
            ),
        };
        let key = match self.line {
            Some(_) => tr(
                " → en marcha   ● parado   ★ parada guardada",
                " → moving   ● stopped   ★ saved stop",
            ),
            None => tr(
                " número = línea del autobús   ★ parada guardada",
                " number = the bus's line   ★ saved stop",
            ),
        };
        let block = panel(&title, Focus::Idle)
            .title_top(Line::from(format!("{age} ")).fg(t.muted).right_aligned())
            .title_bottom(Line::from(key).fg(t.muted))
            .title_bottom(Line::from("© OpenStreetMap ").fg(t.muted).right_aligned());
        let city = City {
            focus: if of_line.is_empty() { &core } else { &of_line },
            view: self.view,
            dots: &everything,
            bright: &of_line,
            bright_colour: line_colour(self.line.as_deref().unwrap_or("")),
            trails,
            labels,
        };
        self.map_frame = Some(self.draw_city(frame, map, block, &city));

        if let Some(side) = side {
            self.draw_lines(frame, side, s);
        }
    }

    /// The lines with buses on the road, to follow one; the selected one stays in view.
    fn draw_lines(&mut self, frame: &mut Frame, area: Rect, s: &Shared) {
        let t = theme();
        let block = panel(tr("Líneas en servicio", "Lines running"), Focus::Idle);
        let inner = block.inner(area);
        let on_road = lines_on_road(&s.positions);
        let mut entries = vec![(
            None,
            "    ".into(),
            tr("Todas las líneas", "All lines").to_owned(),
            s.positions.len(),
        )];
        entries.extend(on_road.into_iter().map(|road| {
            let mark = badge(&road.line);
            (Some(road.line), mark, road.name, road.buses)
        }));
        // Keep the selected line on screen when the list is taller than the panel.
        let at = entries
            .iter()
            .position(|(line, ..)| *line == self.line)
            .unwrap_or(0);
        let scroll = (at + 1).saturating_sub(usize::from(inner.height));
        let mut rows = vec![];
        for (i, (line, mark, name, buses)) in entries.into_iter().enumerate().skip(scroll) {
            let rect = Rect {
                y: inner.y + cells(i - scroll),
                height: 1,
                ..inner
            };
            if rect.y >= inner.bottom() {
                break;
            }
            let base = match (
                line == self.line,
                self.mouse.is_some_and(|at| rect.contains(at)),
            ) {
                (true, _) => Style::new().fg(t.bg).bg(t.primary).bold(),
                (false, true) => Style::new().bg(t.panel),
                (false, false) => Style::new().fg(t.muted),
            };
            let name = Span::styled(format!(" {:<23}{buses:>3} ", clip(&name, 22)), base);
            rows.push(Line::from(vec![" ".into(), mark, name]));
            self.hits.push((rect, Hit::Line(line)));
        }
        frame.render_widget(Paragraph::new(rows).block(block), area);
    }

    /// City map: roads and river, stop dots, highlighted stops, trails, then labels on top.
    pub(super) fn draw_city(
        &self,
        frame: &mut Frame,
        area: Rect,
        block: Block,
        city: &City,
    ) -> MapFrame {
        let t = theme();
        let inner = block.inner(area);
        let (x_bounds, y_bounds) = match city.view {
            Some(view) => view.bounds(inner),
            None => fit(city.focus, inner),
        };
        // Labels are drawn from their left edge; nudge them so they sit on the point.
        let cell = (x_bounds[1] - x_bounds[0]) / f64::from(inner.width.max(1));
        let canvas = Canvas::default()
            .block(block)
            .background_color(t.surface)
            .marker(Marker::Braille)
            .x_bounds(x_bounds)
            .y_bounds(y_bounds)
            .paint(|ctx| {
                let streets: &[Vec<Point>] = if cell < STREETS_FROM {
                    &self.basemap.streets
                } else {
                    &[]
                };
                for (lines, colour) in [
                    (streets, t.road_minor),
                    (&self.basemap.minor[..], t.road_minor),
                    (&self.basemap.main[..], t.road),
                    (&self.basemap.river[..], t.river),
                ] {
                    for pair in lines.iter().flat_map(|line| line.windows(2)) {
                        ctx.draw(&Segment::new(
                            pair[0].0, pair[0].1, pair[1].0, pair[1].1, colour,
                        ));
                    }
                }
                ctx.layer();
                ctx.draw(&Points {
                    coords: city.dots,
                    color: t.stop,
                });
                ctx.layer();
                for (trail, colour) in &city.trails {
                    ctx.draw(&Points {
                        coords: trail,
                        color: *colour,
                    });
                }
                ctx.draw(&Points {
                    coords: city.bright,
                    color: city.bright_colour,
                });
                if cell < STOP_NUMBERS_FROM {
                    for stop in &self.stops {
                        if let Some((lon, lat)) = point(stop) {
                            ctx.print(lon + cell, lat, stop.id.clone().fg(t.muted));
                        }
                    }
                }
                // Zoomed out to the whole network the names would sit on top of each other.
                let places = if cell < 0.0015 { &LANDMARKS[..] } else { &[] };
                for place in places {
                    let name = tr(place.es, place.en);
                    let (lon, lat) = place.at;
                    let shift = cell * f64::from(cells(name.chars().count())) / 2.0;
                    ctx.print(lon - shift, lat, name.fg(t.stop).italic());
                }
                for ((lon, lat), label) in &city.labels {
                    let shift = cell * f64::from(cells(label.width().saturating_sub(1))) / 2.0;
                    ctx.print(lon - shift, *lat, label.clone());
                }
            });
        frame.render_widget(canvas, area);
        MapFrame {
            area: inner,
            lon: x_bounds,
            lat: y_bounds,
        }
    }
}

/// A line with buses on the road, and how many.
pub(super) struct LineOnRoad {
    pub(super) line: String,
    name: String,
    buses: usize,
}

/// Every line with a bus on the road, in line order.
pub(super) fn lines_on_road(positions: &[Vehicle]) -> Vec<LineOnRoad> {
    let mut lines: Vec<LineOnRoad> = vec![];
    for v in positions {
        match lines.iter_mut().find(|road| road.line == v.line) {
            Some(road) => road.buses += 1,
            None => lines.push(LineOnRoad {
                line: v.line.clone(),
                name: v.line_name.clone(),
                buses: 1,
            }),
        }
    }
    lines.sort_by_key(|road| api::numeric(&road.line));
    lines
}

/// Arrow for a moving bus, dot for a stopped one (the API sends bearing 0 when stopped).
fn heading(v: &Vehicle) -> &'static str {
    const ARROWS: [&str; 8] = ["↑", "↗", "→", "↘", "↓", "↙", "←", "↖"];
    match (v.bearing, v.speed) {
        (Some(bearing), Some(speed)) if speed > 0.0 => {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "an eighth of a turn; bearings run 0 to 360"
            )]
            let eighth = ((bearing + 22.5) / 45.0) as usize;
            ARROWS[eighth % 8]
        }
        _ => "●",
    }
}

pub(super) fn point(stop: &Stop) -> Option<Point> {
    Some((stop.lon?, stop.lat?))
}

/// `points` minus the outer 5% on each axis: the whole network leaves the centre too cramped.
fn core(points: &[Point]) -> Vec<Point> {
    let range = |axis: fn(&Point) -> f64| {
        let mut values: Vec<f64> = points.iter().map(axis).collect();
        values.sort_by(f64::total_cmp);
        let cut = values.len() / 20;
        values.get(cut).copied().unwrap_or(f64::MIN)
            ..=values.iter().rev().nth(cut).copied().unwrap_or(f64::MAX)
    };
    let (lons, lats) = (range(|p| p.0), range(|p| p.1));
    points
        .iter()
        .copied()
        .filter(|p| lons.contains(&p.0) && lats.contains(&p.1))
        .collect()
}

/// Lon/lat bounds over `points`, widened so the map keeps its shape (braille dots are ~square).
fn fit(points: &[Point], area: Rect) -> ([f64; 2], [f64; 2]) {
    const MIN_SPAN: f64 = 0.006; // about 650 m: a single stop still shows its surroundings
    const CENTRE: Point = (-5.664, 40.965);
    let (west, east) = points.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| {
        (lo.min(p.0), hi.max(p.0))
    });
    let (south, north) = points.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| {
        (lo.min(p.1), hi.max(p.1))
    });
    let (mid_lon, mid_lat) = if points.is_empty() {
        CENTRE
    } else {
        (f64::midpoint(west, east), f64::midpoint(south, north))
    };
    let shrink = mid_lat.to_radians().cos(); // a degree of longitude is shorter than one of latitude
    let mut width = ((east - west) * shrink).max(MIN_SPAN) * 1.12;
    let mut height = (north - south).max(MIN_SPAN) * 1.12;
    let wanted = (f64::from(area.width.max(1)) * 2.0) / (f64::from(area.height.max(1)) * 4.0);
    if width / height < wanted {
        width = height * wanted;
    } else {
        height = width / wanted;
    }
    let half_lon = width / shrink / 2.0;
    (
        [mid_lon - half_lon, mid_lon + half_lon],
        [mid_lat - height / 2.0, mid_lat + height / 2.0],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_keeps_the_place_under_the_pointer() {
        let area = Rect::new(10, 5, 80, 30);
        let view = View {
            centre: (-5.664, 40.965),
            height: 0.04,
        };
        let frame = |v: View| {
            let (lon, lat) = v.bounds(area);
            MapFrame { area, lon, lat }
        };
        let pointer = Position::new(30, 12);
        let before = frame(view).point(pointer);
        let after = frame(view.zoomed(0.5, before)).point(pointer);
        assert!((before.0 - after.0).abs() < 1e-5 && (before.1 - after.1).abs() < 1e-5);
        assert_eq!(view.zoomed(1e-6, before).height, MIN_HEIGHT);
    }
}
