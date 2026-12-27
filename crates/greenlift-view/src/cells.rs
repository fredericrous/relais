//! The cells a text frame is drawn with: the style, the cell, the glyph set
//! and the cutting helpers, shared by every view that draws rows of cells.
//! Nothing here knows what a view shows.

/// How a cell is drawn; the plain-text frame ignores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Plain,
    Bold,
    /// Green and bold: a ticket a live session works.
    Green,
    Cyan,
    Yellow,
    Dim,
    /// Dimmer than [`Style::Dim`]: closed work far from any open ticket.
    Faint,
    /// Reverse video over a tint: the selected node, which keeps its
    /// state's colour.
    Selected(Tint),
}

/// The colour a selected node keeps under reverse video.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tint {
    Plain,
    Green,
    Cyan,
    Yellow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub style: Style,
}

/// The glyphs a frame is drawn with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlyphSet {
    Unicode,
    Ascii,
}

impl GlyphSet {
    /// The mark of text cut short.
    pub fn ellipsis(self) -> char {
        match self {
            Self::Unicode => '…',
            Self::Ascii => '.',
        }
    }
}

/// A frame: rows of cells, none wider than the pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub rows: Vec<Vec<Cell>>,
}

impl Frame {
    /// The frame as text, one string per row, trailing blanks dropped.
    pub fn lines(&self) -> Vec<String> {
        self.rows
            .iter()
            .map(|row| {
                let text: String = row.iter().map(|cell| cell.ch).collect();
                text.trim_end().to_string()
            })
            .collect()
    }

    pub fn to_text(&self) -> String {
        self.lines().join("\n")
    }
}

pub fn cells(text: &str, style: Style) -> Vec<Cell> {
    text.chars().map(|ch| Cell { ch, style }).collect()
}

pub fn blank(count: usize) -> Vec<Cell> {
    vec![
        Cell {
            ch: ' ',
            style: Style::Plain
        };
        count
    ]
}

/// `text`, cut to `max` characters with the ellipsis as the last one.
pub fn cut(text: &str, max: usize, glyphs: GlyphSet) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let kept: String = text.chars().take(max.saturating_sub(1)).collect();
    if max == 0 {
        kept
    } else {
        format!("{kept}{}", glyphs.ellipsis())
    }
}
