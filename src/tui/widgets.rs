//! Pieces shared by the tabs: panels, badges, layout.

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Style, Stylize};
use ratatui::text::Span;
use ratatui::widgets::Block;

use super::theme::{line_colour, theme};

/// Arrival rows keep their destination at this width; the side panel only fits beyond it.
const MAIN_WIDTH: u16 = 78;
const WIDE: u16 = MAIN_WIDTH + 38;

pub(super) fn badge(line: &str) -> Span<'static> {
    Span::styled(
        format!(" {line:>2} "),
        Style::new().bg(line_colour(line)).fg(theme().bg).bold(),
    )
}

/// A flat surface titled on its first row, no borders.
pub(super) fn panel(title: &str, active: bool) -> Block<'static> {
    let t = theme();
    let (surface, text) = if active {
        (t.panel, t.primary)
    } else {
        (t.surface, t.fg)
    };
    Block::new()
        .style(Style::new().bg(surface))
        .title(Span::from(format!(" {title} ")).fg(text).bold())
}

pub(super) fn with_side_panel(area: Rect) -> (Rect, Option<Rect>) {
    if area.width < WIDE {
        return (area, None);
    }
    let main = MAIN_WIDTH.max(area.width * 58 / 100);
    let [left, _, side] = Layout::horizontal([
        Constraint::Length(main),
        Constraint::Length(2),
        Constraint::Min(0),
    ])
    .areas(area);
    (left, Some(side))
}

pub(super) fn clip(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_owned();
    }
    text.chars()
        .take(width.saturating_sub(1))
        .chain(['…'])
        .collect()
}
