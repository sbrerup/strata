//! What the builder pastes once, so that Claude Code or Codex can find the open project.

use serde_json::{Value, json};

const FLAGS: [&str; 3] = ["--mcp", "--compact", "--editor"];

fn program() -> String {
    std::env::current_exe().unwrap_or_default().to_string_lossy().into_owned()
}
/// The path for PowerShell on Windows and for a POSIX shell elsewhere. PowerShell drops a
/// bare `--` when the agent was installed as a script, so there it has quotes as well.
fn command(start: &str, program: &str, windows: bool) -> String {
    let (separator, path) =
        if windows { ("'--'", program.replace('\'', "''")) } else { ("--", program.replace('\'', "'\\''")) };
    format!("{start} strata_editor {separator} '{path}' {}", FLAGS.join(" "))
}
/// The command that adds Strata to Claude Code, in every folder.
pub fn claude_setup() -> String {
    command("claude mcp add --scope user", &program(), cfg!(windows))
}
/// The command that adds Strata to Codex.
pub fn codex_setup() -> String {
    command("codex mcp add", &program(), cfg!(windows))
}
/// The same as a configuration file. Whoever copies the path into another one need not
/// think about backslashes.
pub fn mcp_config() -> Value {
    let program = if cfg!(windows) { program().replace('\\', "/") } else { program() };
    json!({"mcpServers": {"strata": {"command": program, "args": FLAGS}}})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_survive_the_shell() {
        let path = r"C:\Users\O'Neil\strata.exe";
        let windows =
            r"codex mcp add strata_editor '--' 'C:\Users\O''Neil\strata.exe' --mcp --compact --editor";
        assert_eq!(command("codex mcp add", path, true), windows);
        let posix = r"claude mcp add --scope user strata_editor -- '/opt/a'\''b' --mcp --compact --editor";
        assert_eq!(command("claude mcp add --scope user", "/opt/a'b", false), posix);
        let config = mcp_config();
        let entry = &config["mcpServers"]["strata"];
        assert_eq!(entry["args"], json!(["--mcp", "--compact", "--editor"]));
        let command = entry["command"].as_str().unwrap();
        assert!(std::path::Path::new(command).is_file() && !command.contains('\\'), "{command}");
        assert!(
            claude_setup().contains(" --scope user ") && codex_setup().ends_with(" --mcp --compact --editor")
        );
    }
}
