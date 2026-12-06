use std::io::BufRead;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The app said `bye`: nothing to do.
    CleanExit,
    /// The pipe closed (or failed) without `bye`: the app is gone.
    AppDied,
}

/// Read heartbeat lines until `bye` (clean) or EOF/error (app died).
pub fn watch(input: impl BufRead) -> Outcome {
    for line in input.lines() {
        match line {
            Ok(l) if l.trim() == "bye" => return Outcome::CleanExit,
            Ok(_) => {}
            Err(_) => return Outcome::AppDied,
        }
    }
    Outcome::AppDied
}
