//! The text commands without the window, so the test suites can run them quickly.

fn main() -> std::process::ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match strata_assist::cli::run(&args) {
        Some(code) => code.into(),
        None => {
            eprintln!("This program has no window.");
            1.into()
        }
    }
}
