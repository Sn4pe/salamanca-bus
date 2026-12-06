//! The Llegadas tab: live arrivals at saved stops.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::api::{self, Arrival};

use super::i18n::{ago, tr};
use super::map::{City, Point, point};
use super::theme::{line_colour, theme};
use super::widgets::{Focus, badge, clip, panel, with_side_panel};
use super::worker::Shared;
use super::{App, Hit};

const ARRIVALS_SHOWN: usize = 6;

impl App {
    pub(super) fn draw_arrivals(&mut self, frame: &mut Frame, area: Rect, s: &Shared) {
        let t = theme();
        if s.favourites.is_empty() {
            return draw_no_favourites(frame, area);
        }
        let (cards, side) = with_side_panel(area);
        let now = api::now_epoch();
        // A title row, the arrivals, and a blank row before the next card.
        let height = |id: &String| {
            let rows = s
                .arrivals
                .get(id)
                .map_or(1, |f| f.arrivals.len().clamp(1, ARRIVALS_SHOWN));
            rows as u16 + 2
        };

        // Start at the first card that still leaves the selected one fully visible.
        let mut first = 0;
        while first < self.selected
            && s.favourites[first..=self.selected]
                .iter()
                .map(height)
                .sum::<u16>()
                > cards.height + 1
        {
            first += 1;
        }
        let mut y = cards.y;
        for (i, id) in s.favourites.iter().enumerate().skip(first) {
            let rect = Rect {
                y,
                height: (height(id) - 1).min(cards.bottom().saturating_sub(y)),
                ..cards
            };
            if rect.height < 2 {
                break;
            }
            y += rect.height + 1;
            let name = self
                .stops
                .iter()
                .find(|stop| stop.id == *id)
                .map_or("", |stop| stop.name.as_str());
            let fetched = s.arrivals.get(id);
            let age = fetched.map_or(tr("cargando…", "loading…").to_owned(), |f| ago(f.at));
            let focus = if i == self.selected {
                Focus::Active
            } else {
                Focus::Idle
            };
            let block = panel(&format!("★ {id} · {name}"), focus)
                .title_top(Line::from(format!("{age} ")).fg(t.muted).right_aligned());
            let width = usize::from(rect.width);
            let rows: Vec<Line> = match fetched {
                None => vec![],
                Some(f) if f.arrivals.is_empty() => {
                    vec![
                        tr(" sin autobuses previstos", " no buses expected")
                            .fg(t.muted)
                            .into(),
                    ]
                }
                Some(f) => f
                    .arrivals
                    .iter()
                    .take(ARRIVALS_SHOWN)
                    .map(|a| arrival_row(a, now, width))
                    .collect(),
            };
            frame.render_widget(Paragraph::new(rows).block(block), rect);
            self.hits.push((rect, Hit::Favourite(i)));
        }

        if let Some(side) = side {
            self.draw_coming(frame, side, s);
        }
    }

    /// The selected stop and the buses on their way to it.
    fn draw_coming(&self, frame: &mut Frame, area: Rect, s: &Shared) {
        let t = theme();
        let Some(id) = s.favourites.get(self.selected) else {
            return;
        };
        let here = self
            .stops
            .iter()
            .find(|stop| stop.id == *id)
            .and_then(point);
        // The arrivals already say where each bus is: no extra request for this map.
        let coming: Vec<(Point, &Arrival)> = s
            .arrivals
            .get(id)
            .map(|f| {
                f.arrivals
                    .iter()
                    .take(ARRIVALS_SHOWN)
                    .filter_map(|a| Some(((a.lon?, a.lat?), a)))
                    .collect()
            })
            .unwrap_or_default();
        let focus: Vec<Point> = here
            .into_iter()
            .chain(coming.iter().map(|(p, _)| *p))
            .collect();
        let everything: Vec<Point> = self.stops.iter().filter_map(point).collect();
        // Furthest first, so the next bus is drawn on top.
        let mut labels: Vec<(Point, Span)> = coming
            .iter()
            .rev()
            .map(|(p, a)| (*p, badge(&a.line)))
            .collect();
        labels.extend(here.map(|p| (p, "◉".fg(t.accent).bold())));
        let city = City {
            focus: &focus,
            dots: &everything,
            labels,
            ..City::default()
        };
        self.draw_city(
            frame,
            area,
            panel(tr("Autobuses en camino", "Buses on their way"), Focus::Idle),
            city,
        );
    }
}

/// How to save a first stop.
fn draw_no_favourites(frame: &mut Frame, area: Rect) {
    let t = theme();
    let (tab, enter) = ("tab".fg(t.accent).bold(), "enter".fg(t.accent).bold());
    let how = vec![
        tr("Pulsa ", "Press ").into(),
        tab,
        tr(
            " hasta «Paradas», busca una y pulsa ",
            " until «Stops», find one and press ",
        )
        .into(),
        enter,
        ".".into(),
    ];
    let help = vec![
        Line::default(),
        Line::from(tr(
            "Aún no has guardado ninguna parada.",
            "You have not saved any stop yet.",
        ))
        .bold()
        .centered(),
        Line::default(),
        Line::from(how).fg(t.muted).centered(),
    ];
    frame.render_widget(Paragraph::new(help), area);
}

fn arrival_row(a: &Arrival, now: i64, width: usize) -> Line<'static> {
    const BAR: usize = 14;
    const BAR_MINUTES: usize = 20;
    let t = theme();
    let minutes = a.expected_epoch.map(|e| api::minutes_until(e, now));
    let (eta, eta_colour) = match minutes {
        Some(0) => (tr("llegando", "arriving").to_owned(), t.success),
        Some(m) if m <= 2 => (format!("{m} min"), t.success),
        Some(m) if m <= 6 => (format!("{m} min"), t.warning),
        Some(m) => (format!("{m} min"), t.fg),
        None => ("?".to_owned(), t.muted),
    };
    // Fills up as the bus gets closer; empty at 20 minutes or more.
    let left = minutes.map_or(BAR_MINUTES, |m| (m as usize).min(BAR_MINUTES));
    let filled = BAR - left * BAR / BAR_MINUTES;
    let clock = a
        .expected
        .as_deref()
        .and_then(|e| e.get(11..16))
        .unwrap_or("");
    let distance = match a.distance_m {
        Some(m) if m >= 1000.0 => format!("{:.1} km", m / 1000.0),
        Some(m) => format!("{m:.0} m"),
        None => String::new(),
    };
    // Everything but the destination has a fixed width; the destination takes the rest.
    let room = width.saturating_sub(BAR + 34).max(8);
    Line::from(vec![
        " ".into(),
        badge(&a.line),
        format!(" {:<room$} ", clip(&a.destination, room)).into(),
        "━".repeat(filled).fg(line_colour(&a.line)),
        "─".repeat(BAR - filled).fg(t.panel),
        format!(" {eta:>9}").fg(eta_colour).bold(),
        format!("  {clock:<5}").fg(t.muted),
        format!("  {distance:>7} ").fg(t.muted),
    ])
}
