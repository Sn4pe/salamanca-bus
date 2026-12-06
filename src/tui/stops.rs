//! The Paradas tab: stop search.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{List, Paragraph};

use crate::api::{self, Stop};

use super::i18n::tr;
use super::map::{City, Point, point};
use super::theme::{line_colour, theme};
use super::widgets::{Focus, cells, clip, panel, with_side_panel};
use super::worker::Shared;
use super::{App, Hit};

const WORDMARK: [&str; 3] = [
    "█▀▀▀ █▀▀█ █    █▀▀▄ █  █ █▀▀▀",
    "▀▀▀█ █▀▀█ █    █▀▀▄ █  █ ▀▀▀█",
    "▄▄▄█ █  █ █▄▄▄ █▄▄▀ █▄▄█ ▄▄▄█",
];

impl App {
    pub(super) fn draw_stops(&mut self, frame: &mut Frame, area: Rect, s: &Shared) {
        let t = theme();
        let (left, side) = with_side_panel(area);
        // The wordmark and the bus give way to results as soon as there is something to look for.
        let hero = if self.query.is_empty() && left.height >= 30 {
            15
        } else {
            0
        };
        let [hero, input, _, count, _, list] = Layout::vertical([
            Constraint::Length(hero),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(0),
        ])
        .areas(left);
        if hero.height > 0 {
            self.draw_hero(frame, hero);
        }

        self.draw_query(frame, input);

        let found = api::search(&self.stops, &self.query);
        let help = format!(
            "{} {}",
            found.len(),
            tr(
                "paradas. Elige una con las flechas o el ratón.",
                "stops. Pick one with the arrows or the mouse.",
            )
        );
        frame.render_widget(Line::from(help.fg(t.muted)), count);

        // Badges need 4 columns per line; the busiest stops have 8 or more.
        let name_width = usize::from(left.width).saturating_sub(48).clamp(16, 30);
        let first = self.results.offset();
        let chosen = self.results.selected();
        let items = found.iter().enumerate().map(|(i, stop)| {
            let row = Rect {
                y: list.y + cells(i.saturating_sub(first)),
                height: 1,
                ..list
            };
            let hot = i >= first
                && self
                    .mouse
                    .is_some_and(|at| row.contains(at) && list.contains(at));
            // The cursor stops short of the line numbers so they keep their colours.
            let base = match (chosen == Some(i), hot) {
                (true, _) => Style::new().fg(t.bg).bg(t.primary).bold(),
                (false, true) => Style::new().bg(t.panel),
                (false, false) => Style::new(),
            };
            let star = if s.favourites.contains(&stop.id) {
                "★"
            } else {
                " "
            };
            let number = Span::styled(format!(" {star} {:>3}  ", stop.id), base);
            let mut cells = vec![
                if chosen == Some(i) {
                    number
                } else {
                    number.fg(t.accent)
                },
                Span::styled(
                    format!("{:<name_width$} ", clip(&stop.name, name_width)),
                    base,
                ),
                " ".into(),
            ];
            let room = usize::from(left.width).saturating_sub(name_width + 14);
            cells.extend(line_numbers(&stop.lines, room));
            Line::from(cells)
        });
        let rows = found.len();
        frame.render_stateful_widget(
            List::new(items).style(Style::new().bg(t.surface)),
            list,
            &mut self.results,
        );
        let first = self.results.offset();
        for row in 0..usize::from(list.height).min(rows.saturating_sub(first)) {
            let rect = Rect {
                y: list.y + cells(row),
                height: 1,
                ..list
            };
            self.hits.push((rect, Hit::Result(first + row)));
        }

        if let Some(side) = side {
            let stop = self.results.selected().and_then(|i| found.get(i)).copied();
            self.draw_stop_map(frame, side, stop);
        }
    }

    /// What is typed so far, or a hint of what can be typed.
    fn draw_query(&self, frame: &mut Frame, area: Rect) {
        let t = theme();
        let width = usize::from(area.width).saturating_sub(10).min(56);
        let typed = if self.query.is_empty() {
            format!(
                " {:<width$}",
                tr("nombre, calle o número", "name, street or number")
            )
            .fg(t.muted)
        } else {
            format!(" {:<width$}", format!("{}▏", self.query)).fg(t.fg)
        };
        frame.render_widget(
            Line::from(vec![
                format!("{:<9}", tr("Parada", "Stop")).fg(t.muted),
                typed.bg(t.field),
            ]),
            area,
        );
    }

    /// The wordmark, the tagline and the bus pulling in.
    fn draw_hero(&mut self, frame: &mut Frame, hero: Rect) {
        let t = theme();
        let mut art: Vec<Line> = WORDMARK
            .iter()
            .map(|row| Line::from(row.fg(t.primary).bold()))
            .collect();
        art.push(Line::default());
        art.push(Line::from(
            tr(
                "Autobuses urbanos de Salamanca, en vivo",
                "Salamanca city buses, live",
            )
            .fg(t.muted),
        ));
        frame.render_widget(Paragraph::new(art).centered(), hero);
        let street = Rect {
            y: hero.y + 6,
            height: 8,
            ..hero
        };
        self.draw_bus(frame, street);
    }

    /// Every stop, with the chosen one marked.
    fn draw_stop_map(&self, frame: &mut Frame, area: Rect, stop: Option<&Stop>) {
        let t = theme();
        let everything: Vec<Point> = self.stops.iter().filter_map(point).collect();
        let title = stop.map_or(tr("Mapa", "Map").to_owned(), |stop| {
            format!("{} · {}", stop.id, stop.name)
        });
        let labels = stop
            .and_then(point)
            .map(|p| (p, "◉".fg(t.accent).bold()))
            .into_iter()
            .collect();
        let city = City {
            focus: &everything,
            dots: &everything,
            labels,
            ..City::default()
        };
        self.draw_city(frame, area, panel(&title, Focus::Idle), &city);
    }
}

/// A stop's line numbers in their colours, as many as fit in `room`, then a count of the rest.
fn line_numbers(lines: &[String], room: usize) -> Vec<Span<'static>> {
    let t = theme();
    let mut room = room;
    let mut cells = vec![];
    for (n, line) in lines.iter().enumerate() {
        // Coloured text, not filled badges: a wall of 300 filled badges glares.
        let badge = Span::styled(
            format!(" {line:>2} "),
            Style::new().fg(line_colour(line)).bold(),
        );
        if badge.width() > room {
            cells.push(format!(" +{}", lines.len() - n).fg(t.muted));
            break;
        }
        room -= badge.width();
        cells.push(badge);
    }
    cells
}
