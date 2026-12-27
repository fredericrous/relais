//! What a viewer reads of its surroundings to decide how to draw: the pane's
//! size, the glyph set and whether a full-screen run is possible at all.

use crate::cells::GlyphSet;

/// One dimension of the pane: the flag, then the environment, then the
/// terminal's own size, else `default`.
pub fn dimension(flag: Option<u16>, env: Option<&str>, default: usize) -> usize {
    flag.map(usize::from)
        .or_else(|| env.and_then(|text| text.trim().parse::<usize>().ok()))
        .filter(|size| *size > 0)
        .unwrap_or(default)
}

/// The terminal's size when stdout is one; never known off unix.
pub fn measured_terminal_size() -> Option<(usize, usize)> {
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
pub fn glyph_set(forced: Option<GlyphSet>, lookup: &dyn Fn(&str) -> Option<String>) -> GlyphSet {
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
pub fn interactive_terminal(stdin_tty: bool, stdout_tty: bool, term: Option<&str>) -> bool {
    cfg!(unix)
        && stdin_tty
        && stdout_tty
        && term.is_some_and(|term| !term.is_empty() && term != "dumb")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_string())
        }
    }

    #[test]
    fn the_size_comes_from_the_flag_then_the_environment_then_the_default() {
        assert_eq!(dimension(Some(100), Some("60"), 80), 100);
        assert_eq!(dimension(None, Some("60"), 80), 60);
        assert_eq!(dimension(None, Some("wide"), 80), 80);
        assert_eq!(dimension(None, Some("0"), 24), 24);
        assert_eq!(dimension(None, None, 24), 24);
    }

    #[test]
    fn glyphs_are_unicode_only_on_a_utf8_locale_that_is_not_dumb() {
        let utf8 = env_of(&[("LANG", "en_US.UTF-8")]);
        assert_eq!(glyph_set(None, &utf8), GlyphSet::Unicode);
        assert_eq!(glyph_set(Some(GlyphSet::Ascii), &utf8), GlyphSet::Ascii);
        assert_eq!(
            glyph_set(
                None,
                &env_of(&[("LANG", "en_US.utf8"), ("GREENLIFT_GRAPH_ASCII", "1")])
            ),
            GlyphSet::Ascii
        );
        assert_eq!(
            glyph_set(None, &env_of(&[("LANG", "en_US.UTF-8"), ("TERM", "dumb")])),
            GlyphSet::Ascii
        );
        assert_eq!(
            glyph_set(None, &env_of(&[("LC_ALL", "C"), ("LANG", "en_US.UTF-8")])),
            GlyphSet::Ascii
        );
        assert_eq!(glyph_set(None, &env_of(&[])), GlyphSet::Ascii);
    }

    #[test]
    #[cfg(unix)]
    fn the_viewer_needs_two_terminals_and_a_term_that_can_draw() {
        assert!(interactive_terminal(true, true, Some("xterm-256color")));
        assert!(!interactive_terminal(false, true, Some("xterm")));
        assert!(!interactive_terminal(true, false, Some("xterm")));
        assert!(!interactive_terminal(true, true, None));
        assert!(!interactive_terminal(true, true, Some("")));
        assert!(!interactive_terminal(true, true, Some("dumb")));
    }
}
