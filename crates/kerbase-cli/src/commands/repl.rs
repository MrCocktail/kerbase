use std::io::{self, BufRead, Write};

pub fn run() -> anyhow::Result<()> {
    run_loop(io::stdin().lock(), io::stdout())
}

fn run_loop(mut input: impl BufRead, mut output: impl Write) -> anyhow::Result<()> {
    loop {
        write!(output, "kerbase> ")?;
        output.flush()?;

        let mut line = String::new();
        if input.read_line(&mut line)? == 0 {
            // Fin de l'entrée (Ctrl+D)
            writeln!(output)?;
            break;
        }

        let line = line.trim();

        if line == "exit" {
            break;
        }

        writeln!(output, "executing: {}", line)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::run_loop;

    #[test]
    fn stops_at_end_of_input() {
        let mut output = Vec::new();
        run_loop(&b"hello\n"[..], &mut output).expect("repl should stop cleanly");
        assert_eq!(output, b"kerbase> executing: hello\nkerbase> \n");
    }

    #[test]
    fn stops_on_exit() {
        let mut output = Vec::new();
        run_loop(&b"exit\nhello\n"[..], &mut output).expect("repl should stop cleanly");
        assert_eq!(output, b"kerbase> ");
    }
}
