# Huddlemux

One desktop window and terminal client for **Claude Code**, **Codex**, **Antigravity**, and other local coding agents — locally, over **SSH**, or from your **phone**.

Written in Rust with zero cloud relay: your assistants, keys, sessions, and git repositories stay on your machines.

> **A personal project.** I build Huddlemux for myself, so its features and direction follow my own needs and wishes. You are welcome to use it.

![Huddlemux chat view](assets/chat.png)

Open `/guide` in Desktop for interactive examples in English or Turkish. Read the [Turkish user guide](GUIDE.md) or browse the [keyboard shortcuts](SHORTCUTS.md).

## Highlights

- **Multiple assistants in one place** — Claude Code, Codex, Antigravity (ACP), OpenCode, Copilot, and direct OpenAI / Anthropic APIs.
- **Native Windows desktop + cross-platform CLI** — Fast Rust UI (`iced`) for Windows, plus CLI (`huddlemux` / `hmux`) for Windows, macOS, and Linux.
- **First-class SSH workflow** — Connect to remote macOS, Linux, or Windows hosts over OpenSSH with full project browsing, git diffs, interactive terminal launching, and remote CLI installation.
- **Phone access over Tailscale** — Read and continue live sessions securely from your mobile browser via `huddlemux remote serve`.
- **Shared personalisation & themes** — One set of custom instructions across Claude, Codex, and Antigravity; system/light/dark mode, built-in palettes, and custom colors; English & Turkish UI.
- **Built-in git & safety controls** — Review diffs, revert turns, manage worktrees, pin/archive chats, inspect token usage and subscription quotas, and control per-chat permissions.

<details>
<summary>More screenshots</summary>

![Appearance & themes](assets/appearance.png)

![Shared personalisation](assets/personalisation.png)

</details>

## Quick start

[Keyboard shortcuts (Türkçe)](SHORTCUTS.md)

### Download

See [what changed in the latest release](https://github.com/deadfellow34/huddlemux/releases/latest) and download the Windows installer or portable ZIP.

### CLI

```sh
# Start a chat with your last used assistant
huddlemux          # or: hmux

# Pick a specific assistant
huddlemux claude
huddlemux codex
huddlemux new agy

# Browse sessions, usage, and git diff
huddlemux panel
huddlemux usage --quota
huddlemux ssh
huddlemux remote serve --write
```

### Build from source

Requires Rust 1.96+ (stable).

```sh
# CLI
cargo build --release --locked

# Desktop app
cargo build --manifest-path desktop/Cargo.toml --release --locked
```

On Windows, package the installer and portable archive with:

```powershell
./desktop/packaging/windows.ps1 -NoFar
```

Pushes and pull requests run a quick Linux check. For the full Linux, macOS and Windows test and build matrix, open [CI](https://github.com/deadfellow34/huddlemux/actions/workflows/ci.yml) and select **Run workflow**.

## Storage

Huddlemux stores settings and local session data in `~/.huddlemux` (override with `HUDDLEMUX_HOME`). On upgrade, Huddlemux moves the previous data folder and keeps old paths working. Existing profiles are never merged. Claude and Codex keep their transcripts in their own folders.

## License

MIT — see [LICENSE](LICENSE).
