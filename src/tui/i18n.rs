//! Spanish or English, chosen at start and switchable from the palette.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Instant;

pub(super) static ENGLISH: AtomicBool = AtomicBool::new(false);

pub(super) fn tr(es: &'static str, en: &'static str) -> &'static str {
    if ENGLISH.load(Relaxed) { en } else { es }
}

pub(super) fn ago(at: Instant) -> String {
    let secs = at.elapsed().as_secs();
    if ENGLISH.load(Relaxed) {
        format!("{secs} s ago")
    } else {
        format!("hace {secs} s")
    }
}
