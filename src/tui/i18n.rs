//! Spanish or English, chosen at start and switchable from the palette.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Instant;

use crate::api::Lang;

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub(super) fn lang() -> Lang {
    if ENGLISH.load(Relaxed) {
        Lang::En
    } else {
        Lang::Es
    }
}

pub(super) fn set_lang(lang: Lang) {
    ENGLISH.store(lang == Lang::En, Relaxed);
}

pub(super) fn tr(es: &'static str, en: &'static str) -> &'static str {
    match lang() {
        Lang::Es => es,
        Lang::En => en,
    }
}

pub(super) fn ago(at: Instant) -> String {
    let secs = at.elapsed().as_secs();
    match lang() {
        Lang::Es => format!("hace {secs} s"),
        Lang::En => format!("{secs} s ago"),
    }
}
