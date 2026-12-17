//! Writing a command's answer to standard output, shared by every command.

use std::io::Write;

use super::CliError;

/// Writes the answer to stdout. A reader that went away early (`| head`)
/// is the normal end of a pipeline, not a failure.
pub(crate) fn print_stdout(text: &str) -> Result<(), CliError> {
    write_answer(&mut std::io::stdout().lock(), text)
}

fn write_answer(out: &mut impl Write, text: &str) -> Result<(), CliError> {
    super::ctx::write_text(out, text).map_err(|cause| CliError::Operational {
        operation: "writing stdout",
        cause: Box::new(cause),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Closed;

    impl Write for Closed {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
    }

    struct Full;

    impl Write for Full {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("disk full"))
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_closed_reader_is_the_normal_end_of_a_pipeline() {
        assert!(write_answer(&mut Closed, "frame\n").is_ok());
    }

    #[test]
    fn any_other_write_failure_is_reported_under_the_neutral_label() {
        let Err(CliError::Operational { operation, .. }) = write_answer(&mut Full, "frame\n")
        else {
            panic!("a failed write is an operational error");
        };
        assert_eq!(operation, "writing stdout");
    }
}
