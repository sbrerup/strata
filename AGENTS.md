# Strata builds

**Designs.** For requests to inspect or edit a Minecraft design, use the [Strata skill](skills/strata/SKILL.md). Use the connected Strata tools or run `./target/release/strata --agent`. The [agent guide](MCP.md) covers the open editor, reviews and saving copies. Only the builder applies a change to the open project.

**Code.** Strata is a Rust workspace. The window is in `crates/app`, the rest of the program in the other folders of `crates`.

- Build: `cargo build --release` makes `target/release/strata`. `cargo build --profile quick` is faster and makes `target/quick/strata`. On Windows, put `C:\msys64\ucrt64\bin` first on PATH ([setup](README.md#build-on-windows)) and close `strata.exe` in the folder you build, because Windows locks a running program.
- Test: `cargo test --workspace` needs no window. The [other checks](README.md#run-the-tests) need Node.js or Minecraft.
- Look at the window without opening it: `cargo run --profile quick -p strata --example look -- OUT.png`. The head of [look.rs](crates/app/examples/look.rs) lists the steps it can take first.
- Tests and tools must not touch the user's own folders. For a run by hand, set `STRATA_SHARING_DIR` to a folder of your own, and also `APPDATA` and `LOCALAPPDATA` on Windows or `XDG_CONFIG_HOME` and `XDG_DATA_HOME` on Linux. Without the real `APPDATA`, Strata finds no Minecraft pictures. Then put the path of a client JAR in `STRATA_CLIENT`.
- [guides.rs](crates/app/tests/gui/guides.rs) follows the README and the tutorial. If you change what a button says or does, change the guides too.
