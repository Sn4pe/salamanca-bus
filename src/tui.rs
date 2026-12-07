//! Terminal UI: stop search, live arrivals and live bus map, by keyboard or mouse.

mod arrivals;
mod bus;
mod i18n;
mod input;
mod map;
mod palette;
mod settings;
mod stops;
mod theme;
mod widgets;
mod worker;

use std::collections::HashMap;
use std::ops::ControlFlow;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::{io, thread};

use ratatui::crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind,
};
use ratatui::crossterm::execute;
use ratatui::layout::{Constraint, Layout, Margin, Position, Rect};
use ratatui::style::{Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, ListState};
use ratatui::{DefaultTerminal, Frame};

use crate::api::{self, Client, Stop};

use self::bus::DOORS_OPEN;
use self::i18n::{lang, set_lang, tr};
use self::map::{Basemap, MapFrame, View};
use self::palette::Palette;
use self::settings::{load_favourites, load_settings, system_appearance, system_lang};
use self::theme::{set_appearance, theme};
use self::widgets::cells;
use self::worker::{Shared, lock, worker};

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Stops,
    Arrivals,
    Map,
}

/// What a click on a region of the screen does.
#[derive(Clone, PartialEq)]
enum Hit {
    Tab(Tab),
    Key(KeyCode),
    Result(usize),
    Favourite(usize),
    Line(Option<String>),
    Palette,
    Command(usize),
}

struct App {
    stops: Vec<Stop>,
    basemap: Basemap,
    shared: Arc<Mutex<Shared>>,
    query: String,
    results: ListState,
    selected: usize,
    line: Option<String>,
    /// Clickable regions of the last frame.
    hits: Vec<(Rect, Hit)>,
    mouse: Option<Position>,
    /// When the bus on the Paradas tab was first shown: its animation runs from here.
    bus_since: Option<Instant>,
    palette: Option<Palette>,
    /// The Map tab's view once moved or zoomed; `None` fits it to what is shown.
    view: Option<View>,
    map_frame: Option<MapFrame>,
    drag: Option<Drag>,
}

/// A drag on the map: where it started, and the view then.
#[derive(Clone, Copy)]
struct Drag {
    from: Position,
    start: View,
}

pub fn run(client: Client) -> io::Result<()> {
    let settings = load_settings();
    set_lang(settings.lang.unwrap_or_else(system_lang));
    set_appearance(settings.theme.unwrap_or_else(system_appearance));
    let favourites = load_favourites();
    let shared = Arc::new(Mutex::new(Shared {
        tab: if favourites.is_empty() {
            Tab::Stops
        } else {
            Tab::Arrivals
        },
        favourites,
        refresh: false,
        positions: vec![],
        positions_at: None,
        trails: HashMap::new(),
        arrivals: HashMap::new(),
        error: None,
    }));
    // Not joined: the process ends when the UI does.
    thread::spawn({
        let shared = shared.clone();
        move || worker(&client, &shared)
    });
    let mut app = App {
        stops: api::bundled_stops(),
        basemap: serde_json::from_str(include_str!("../data/basemap.json"))
            .expect("bundled basemap.json"),
        shared,
        query: String::new(),
        results: ListState::default().with_selected(Some(0)),
        selected: 0,
        line: None,
        hits: vec![],
        mouse: None,
        bus_since: None,
        palette: None,
        view: None,
        map_frame: None,
        drag: None,
    };
    let mut terminal = ratatui::init();
    // ratatui's panic hook restores the screen but leaves mouse reporting on.
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = execute!(io::stdout(), DisableMouseCapture);
        hook(info);
    }));
    let result =
        execute!(io::stdout(), EnableMouseCapture).and_then(|()| app.event_loop(&mut terminal));
    let _ = execute!(io::stdout(), DisableMouseCapture);
    ratatui::restore();
    result
}
impl App {
    fn event_loop(&mut self, terminal: &mut DefaultTerminal) -> io::Result<()> {
        loop {
            terminal.draw(|frame| self.draw(frame))?;
            // Smooth only while the bus is on its way in.
            let moving = self.bus_since.is_some_and(|t| t.elapsed() < DOORS_OPEN);
            if !event::poll(Duration::from_millis(if moving { 33 } else { 200 }))? {
                continue;
            }
            let flow = match event::read()? {
                Event::Key(key) if key.kind == KeyEventKind::Press => self.on_key(key),
                Event::Mouse(mouse) => self.on_mouse(mouse),
                _ => ControlFlow::Continue(()),
            };
            if flow.is_break() {
                return Ok(());
            }
        }
    }

    /// A row of clickable groups of spans, laid out left to right. The one under the mouse lights up.
    fn buttons(
        &mut self,
        area: Rect,
        items: Vec<(Vec<Span<'static>>, Option<Hit>)>,
    ) -> Line<'static> {
        let mut x = area.x;
        let mut line = vec![];
        for (spans, hit) in items {
            let width = cells(spans.iter().map(Span::width).sum());
            let rect = Rect {
                x,
                width,
                height: 1,
                ..area
            };
            x += width;
            let hot = hit.is_some() && self.mouse.is_some_and(|at| rect.contains(at));
            line.extend(
                spans
                    .into_iter()
                    .map(|span| if hot { span.bg(theme().panel) } else { span }),
            );
            self.hits.extend(hit.map(|hit| (rect, hit)));
        }
        Line::from(line)
    }

    fn draw(&mut self, frame: &mut Frame) {
        let t = theme();
        self.hits.clear();
        frame.render_widget(
            Block::new().style(Style::new().bg(t.bg).fg(t.fg)),
            frame.area(),
        );
        let [header, _, body, _, footer] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(0),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .areas(frame.area());
        let padded = Margin::new(2, 0);
        // Its own handle, so the guard doesn't borrow `self` while the tabs draw.
        let shared = self.shared.clone();
        let s = lock(&shared);

        self.draw_header(frame, header.inner(padded), &s);
        self.draw_footer(frame, footer, &s);

        let body = body.inner(padded);
        match s.tab {
            Tab::Stops => self.draw_stops(frame, body, &s),
            Tab::Arrivals => self.draw_arrivals(frame, body, &s),
            Tab::Map => self.draw_map(frame, body, &s),
        }
        drop(s);
        if self.palette.is_some() {
            self.draw_palette(frame);
        }
    }

    /// The name, the tabs, and how fresh the data is.
    fn draw_header(&mut self, frame: &mut Frame, area: Rect, s: &Shared) {
        let t = theme();
        let mut top = vec![(vec!["salbus".fg(t.primary).bold(), "   ".into()], None)];
        for (tab, name) in [
            (Tab::Stops, tr("Paradas", "Stops")),
            (Tab::Arrivals, tr("Llegadas", "Arrivals")),
            (Tab::Map, tr("Mapa", "Map")),
        ] {
            let label = format!(" {name} ");
            let label = if tab == s.tab {
                label.fg(t.bg).bg(t.primary).bold()
            } else {
                label.fg(t.muted)
            };
            // The chosen tab keeps its colour under the mouse.
            top.push((vec![label], (tab != s.tab).then_some(Hit::Tab(tab))));
            top.push((vec![" ".into()], None));
        }
        let top = self.buttons(area, top);
        frame.render_widget(top, area);
        let freshest = match s.tab {
            Tab::Stops => None,
            Tab::Arrivals => s.arrivals.values().map(|f| f.at).max(),
            Tab::Map => s.positions_at,
        };
        let live = match freshest {
            _ if s.tab == Tab::Stops => {
                format!("{} {}", self.stops.len(), tr("paradas", "stops")).fg(t.muted)
            }
            Some(at) if at.elapsed() < Duration::from_secs(90) => {
                tr("● en vivo", "● live").fg(t.success)
            }
            Some(_) => tr("● datos viejos", "● stale data").fg(t.warning),
            None => tr("○ cargando…", "○ loading…").fg(t.muted),
        };
        frame.render_widget(Line::from(live).right_aligned(), area);
    }

    /// The keys for the open tab, the palette, and the last error.
    fn draw_footer(&mut self, frame: &mut Frame, area: Rect, s: &Shared) {
        let t = theme();
        let hints: Vec<(&str, &str, KeyCode)> = match s.tab {
            Tab::Stops => vec![
                ("↑↓", tr("elegir", "choose"), KeyCode::Down),
                ("enter", tr("guardar parada", "save stop"), KeyCode::Enter),
                ("tab", tr("llegadas", "arrivals"), KeyCode::Tab),
                ("esc", tr("salir", "quit"), KeyCode::Esc),
            ],
            Tab::Arrivals => vec![
                ("↑↓", tr("parada", "stop"), KeyCode::Down),
                ("d", tr("quitar", "remove"), KeyCode::Char('d')),
                ("r", tr("actualizar", "refresh"), KeyCode::Char('r')),
                ("tab", tr("mapa", "map"), KeyCode::Tab),
                ("q", tr("salir", "quit"), KeyCode::Char('q')),
            ],
            Tab::Map => vec![
                ("↑↓", tr("línea", "line"), KeyCode::Down),
                ("wasd", tr("mover", "move"), KeyCode::Char('d')),
                ("+−", "zoom", KeyCode::Char('+')),
                ("0", tr("centrar", "reset"), KeyCode::Char('0')),
                ("q", tr("salir", "quit"), KeyCode::Char('q')),
            ],
        };
        let mut bar: Vec<(Vec<Span>, Option<Hit>)> = hints
            .iter()
            .map(|(key, what, code)| {
                let spans = vec![
                    format!(" {key} ").fg(t.accent).bold(),
                    format!("{what}  ").fg(t.fg),
                ];
                (spans, Some(Hit::Key(*code)))
            })
            .collect();
        bar.push((
            vec![
                " ctrl+p ".fg(t.accent).bold(),
                format!("{}  ", tr("comandos", "commands")).fg(t.fg),
            ],
            Some(Hit::Palette),
        ));
        if let Some(error) = &s.error {
            let error = error.message(lang());
            bar.push((vec![format!(" {error}").fg(t.error)], None));
        }
        frame.render_widget(Block::new().style(Style::new().bg(t.surface)), area);
        let bar = self.buttons(area.inner(Margin::new(1, 0)), bar);
        frame.render_widget(bar, area.inner(Margin::new(1, 0)));
    }
}
