//! Runs the real program.

// A module of tests, so that clippy.toml's exemptions reach its helpers too.
#[cfg(test)]
mod cli {
    use std::io::Write;
    use std::process::{Command, Output, Stdio};

    fn run(input: &[u8]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_app"));
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        child.wait_with_output().unwrap()
    }

    #[test]
    fn each_message_is_a_line() {
        let output = run(b"\x00\x02hi\x00\x03you");
        assert_eq!(output.stdout, b"hi\nyou\n");
        assert_eq!(output.status.code(), Some(0));
    }

    #[test]
    fn a_bad_message_ends_the_program_with_a_reason() {
        let output = run(b"\x00\x09hi");
        assert_eq!(output.stderr, b"app: the message is cut short\n");
        assert_eq!(output.status.code(), Some(1));
    }
}
