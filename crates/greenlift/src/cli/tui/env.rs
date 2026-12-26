//! What a viewer reads of its surroundings to decide how to draw: the pane's
//! size, the glyph set and whether a full-screen run is possible at all.

use greenlift_programme::programme::render::GlyphSet;

/// One dimension of the pane: the flag, then the environment, then the
/// terminal's own size, else `default`.
pub(crate) fn dimension(flag: Option<u16>, env: Option<&str>, default: usize) -> usize {
    flag.map(usize::from)
        .or_else(|| env.and_then(|text| text.trim().parse::<usize>().ok()))
        .filter(|size| *size > 0)
        .unwrap_or(default)
}

/// The terminal's size when stdout is one; never known off unix.
pub(crate) fn measured_terminal_size() -> Option<(usize, usize)> {
    #[cfg(unix)]
    {
        use std::io::IsTerminal;

        if std::io::stdout().is_terminal() {
            return greenlift_core::procs::terminal::size();
        }
    }
    None
}

fn utf8_locale(lookup: &dyn Fn(&str) -> Option<String>) -> bool {
    ["LC_ALL", "LC_CTYPE", "LANG"]
        .into_iter()
        .find_map(|name| lookup(name).filter(|value| !value.is_empty()))
        .is_some_and(|value| {
            let upper = value.to_ascii_uppercase();
            upper.contains("UTF-8") || upper.contains("UTF8")
        })
}

/// The glyphs `--ascii` forces (`Some`), else ASCII when asked for or `GREENLIFT_GRAPH_ASCII=1`, and when
/// the locale is not UTF-8 or `TERM=dumb`.
pub(crate) fn glyph_set(
    forced: Option<GlyphSet>,
    lookup: &dyn Fn(&str) -> Option<String>,
) -> GlyphSet {
    if let Some(glyphs) = forced {
        return glyphs;
    }
    let asked = lookup("GREENLIFT_GRAPH_ASCII").as_deref() == Some("1");
    let dumb = lookup("TERM").as_deref() == Some("dumb");
    if asked || dumb || !utf8_locale(lookup) {
        GlyphSet::Ascii
    } else {
        GlyphSet::Unicode
    }
}

/// Whether the full-screen viewer runs: both ends are terminals and `TERM`
/// names one that can draw. Always false off unix, where `graph` is `--once`.
pub(crate) fn interactive_terminal(stdin_tty: bool, stdout_tty: bool, term: Option<&str>) -> bool {
    cfg!(unix)
        && stdin_tty
        && stdout_tty
        && term.is_some_and(|term| !term.is_empty() && term != "dumb")
}
