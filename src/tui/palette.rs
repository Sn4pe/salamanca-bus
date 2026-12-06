//! The ctrl+p command palette.

use std::ops::ControlFlow::{self, Break, Continue};

use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::{Margin, Rect};
use ratatui::style::{Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::Clear;

use crate::api::{self, Lang};

use super::i18n::{lang, set_lang, tr};
use super::settings::{load_settings, save_settings};
use super::theme::{Appearance, appearance, set_appearance, theme};
use super::widgets::{Focus, cells, clip, panel};
use super::worker::lock;
use super::{App, Hit, Tab};

#[derive(Clone, Copy)]
pub(super) enum Command {
    Go(Tab),
    Refresh,
    Replay,
    Theme,
    Language,
    Quit,
}

impl Command {
    const ALL: [Command; 8] = [
        Command::Go(Tab::Stops),
        Command::Go(Tab::Arrivals),
        Command::Go(Tab::Map),
        Command::Refresh,
        Command::Replay,
        Command::Theme,
        Command::Language,
        Command::Quit,
    ];

    fn name(self) -> &'static str {
        match self {
            Command::Go(Tab::Stops) => tr("Ir a Paradas", "Go to Stops"),
            Command::Go(Tab::Arrivals) => tr("Ir a Llegadas", "Go to Arrivals"),
            Command::Go(Tab::Map) => tr("Ir al Mapa", "Go to Map"),
            Command::Refresh => tr("Actualizar ahora", "Refresh now"),
            Command::Replay => tr("Ver llegar el autobús", "Watch the bus pull in"),
            Command::Theme => match appearance() {
                Appearance::Dark => tr("Modo claro", "Light mode"),
                Appearance::Light => tr("Modo oscuro", "Dark mode"),
            },
            Command::Language => tr("English (cambiar idioma)", "Español (change language)"),
            Command::Quit => tr("Salir", "Quit"),
        }
    }

    /// The key that does the same outside the palette, if any.
    fn key(self) -> &'static str {
        match self {
            Command::Refresh => "r",
            Command::Quit => "q",
            _ => "",
        }
    }
}

#[derive(Default)]
pub(super) struct Palette {
    query: String,
    selected: usize,
}

impl App {
    pub(super) fn on_palette_key(&mut self, code: KeyCode) -> ControlFlow<()> {
        let found = self.palette_commands();
        let Some(p) = self.palette.as_mut() else {
            return Continue(());
        };
        match code {
            KeyCode::Esc => self.palette = None,
            KeyCode::Down => p.selected = (p.selected + 1).min(found.len().saturating_sub(1)),
            KeyCode::Up => p.selected = p.selected.saturating_sub(1),
            KeyCode::Backspace => {
                p.query.pop();
                p.selected = 0;
            }
            KeyCode::Char(c) => {
                p.query.push(c);
                p.selected = 0;
            }
            KeyCode::Enter => {
                let chosen = found.get(p.selected).copied();
                self.palette = None;
                return chosen.map_or(Continue(()), |c| self.run(c));
            }
            _ => {}
        }
        Continue(())
    }

    /// The commands whose name matches what is typed in the palette.
    pub(super) fn palette_commands(&self) -> Vec<Command> {
        let query = self
            .palette
            .as_ref()
            .map_or(String::new(), |p| api::fold(&p.query));
        Command::ALL
            .into_iter()
            .filter(|c| api::fold(c.name()).contains(&query))
            .collect()
    }

    pub(super) fn run(&mut self, command: Command) -> ControlFlow<()> {
        let mut s = lock(&self.shared);
        match command {
            Command::Go(tab) => s.tab = tab,
            Command::Refresh => s.refresh = true,
            Command::Replay => {
                self.query.clear();
                self.bus_since = None;
                s.tab = Tab::Stops;
            }
            Command::Theme => {
                let appearance = appearance().toggled();
                set_appearance(appearance);
                let mut settings = load_settings();
                settings.theme = Some(appearance);
                save_settings(&settings);
            }
            Command::Language => {
                let lang = match lang() {
                    Lang::Es => Lang::En,
                    Lang::En => Lang::Es,
                };
                set_lang(lang);
                let mut settings = load_settings();
                settings.lang = Some(lang);
                save_settings(&settings);
            }
            Command::Quit => return Break(()),
        }
        Continue(())
    }

    /// A box over the middle of the screen: what is typed, then the matching commands.
    pub(super) fn draw_palette(&mut self, frame: &mut Frame) {
        let t = theme();
        let found = self.palette_commands();
        let Some(p) = self.palette.as_mut() else {
            return;
        };
        p.selected = p.selected.min(found.len().saturating_sub(1));
        let screen = frame.area();
        let width = screen.width.saturating_sub(4).min(56);
        let height = (cells(found.len().max(1)) + 4).min(screen.height.saturating_sub(2));
        let area = Rect {
            x: screen.x + (screen.width - width) / 2,
            y: screen.y + (screen.height - height) / 3,
            width,
            height,
        };
        frame.render_widget(Clear, area);
        let block = panel(tr("Comandos", "Commands"), Focus::Active).title_top(
            Line::from(tr("esc cerrar ", "esc close "))
                .fg(t.muted)
                .right_aligned(),
        );
        let inner = block.inner(area).inner(Margin::new(1, 0));
        frame.render_widget(block, area);
        let typed = format!("› {}▏", p.query);
        let input = Rect { height: 1, ..inner };
        frame.render_widget(Line::from(typed.fg(t.fg)).bg(t.field), input);
        let selected = p.selected;
        if found.is_empty() {
            let none = Rect {
                y: inner.y + 2,
                height: 1,
                ..inner
            };
            frame.render_widget(
                Line::from(tr("Ningún comando casa", "No matching command").fg(t.muted)),
                none,
            );
        }
        for (i, command) in found.iter().enumerate() {
            let (name, key) = (command.name(), command.key());
            let row = Rect {
                y: inner.y + 2 + cells(i),
                height: 1,
                ..inner
            };
            if row.bottom() > inner.bottom() {
                break;
            }
            let hot = self.mouse.is_some_and(|at| row.contains(at));
            let style = match (i == selected, hot) {
                (true, _) => Style::new().fg(t.bg).bg(t.primary).bold(),
                (false, true) => Style::new().fg(t.fg).bg(t.surface),
                (false, false) => Style::new().fg(t.fg),
            };
            let room = usize::from(row.width).saturating_sub(key.chars().count() + 2);
            let text = format!(" {:<room$}{key} ", clip(name, room));
            frame.render_widget(Line::from(Span::styled(text, style)), row);
            self.hits.push((row, Hit::Command(i)));
        }
    }
}
