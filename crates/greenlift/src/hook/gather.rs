//! What a session start's gatherer answers: the ready-ticket context, or
//! why there is none. Shared by [`respond`](super::respond), which runs the
//! gather, and [`resume`](super::resume), which implements it.

/// Why a session start went without context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    /// The gatherer had not answered when the deadline passed.
    Deadline,
    /// It answered with nothing: the repository holds no programme, or
    /// nothing in it is ready.
    Nothing,
    /// It could not read the repository or its programmes.
    Error,
    /// Its thread died or could not start.
    Failed,
}

impl SkipReason {
    pub(super) fn label(self) -> &'static str {
        match self {
            SkipReason::Deadline => "deadline",
            SkipReason::Nothing => "nothing",
            SkipReason::Error => "error",
            SkipReason::Failed => "failed",
        }
    }
}

/// Why a gatherer answered with no context: the reason, and for
/// [`SkipReason::Error`] (or a deadline that met unreadable repositories),
/// the text of what failed, which the journal keeps as `gather_error`.
/// The text travels beside the reason so that the reason stays `Copy`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skip {
    pub(crate) why: SkipReason,
    /// Built only through [`Skip::from_parts`], which bounds it.
    pub(crate) error: Option<String>,
}

/// The longest `gather_error` a journal line keeps: git's stderr can run
/// long, and one line is one write.
pub const GATHER_ERROR_MAX: usize = 512;

impl Skip {
    /// A [`SkipReason::Error`] carrying what failed.
    pub fn error(text: impl Into<String>) -> Self {
        Skip::from_parts(SkipReason::Error, Some(text.into()))
    }

    /// A skip with its text cut to [`GATHER_ERROR_MAX`] bytes, on a char
    /// boundary, ending `…` when cut.
    pub fn from_parts(why: SkipReason, error: Option<String>) -> Self {
        let error = error.map(|mut text| {
            if text.len() > GATHER_ERROR_MAX {
                let mut end = GATHER_ERROR_MAX;
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                text.truncate(end);
                text.push('…');
            }
            text
        });
        Skip { why, error }
    }
}

impl From<SkipReason> for Skip {
    fn from(why: SkipReason) -> Self {
        Skip { why, error: None }
    }
}

/// What a gather outside a repository covered: the child repositories read
/// in time and those not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Coverage {
    pub read: usize,
    pub unread: usize,
}

/// What a gatherer returns: the context text, and its coverage when it
/// read several repositories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gathered {
    pub text: String,
    pub coverage: Option<Coverage>,
}

impl From<String> for Gathered {
    fn from(text: String) -> Self {
        Gathered {
            text,
            coverage: None,
        }
    }
}

/// The name of the gather thread, whose panics stay silent. Resume's
/// per-repository readers reuse the name on purpose, so their panics stay
/// silent too.
pub(super) const GATHER_THREAD_NAME: &str = "greenlift-hook-gather";
