<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/kea-logo-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="assets/kea-logo.svg">
    <img alt="Kea" src="assets/kea-logo.svg" width="220">
  </picture>
</p>

<h1 align="center">Kea</h1>
<p align="center"><strong>A terminal workspace with a real editor for input.</strong></p>

Kea keeps a terminal and a multiline editor visible together in each independent tab.
Compose a command or prompt and submit it to the active terminal receiver,
then recall and edit it without losing your next draft. Your shell, SSH, Vim,
REPLs and other terminal applications keep their native input behavior.

**Release candidate:** `v0.0.1-alpha.4` is prepared for acceptance, not published.
The latest published release is `v0.0.1-alpha.3`. Expect rough edges;
real-platform compatibility is still being validated. See the
[compatibility checklist](docs/terminal-compatibility-alpha.md) and
[known limits](docs/usage.md#limits-and-privacy).

Maintainer checks before publication: [alpha.4 acceptance](docs/alpha4-acceptance.md).

[Documentation](https://manuelzierl.github.io/kea/) ·
[Releases](https://github.com/ManuelZierl/kea/releases) ·
[Contributing](CONTRIBUTING.md) · [Roadmap](docs/roadmap.md)

See [Terminal tabs](docs/terminal-tabs.md) for creation, switching, reordering and per-tab state.

## Why Kea?

- **Edit before you send.** Multiline composition, selection, undo, search,
  syntax highlighting and local completion suggestions.
- **Keep the terminal native.** Switch focus to interact directly with your shell
  or TUI. One session and one **Submit** action; uncertain input requires confirmation.
- **Reuse authored input.** Recall submitted drafts or search history and named
  memories. Recall never executes automatically.
- **Inspect output.** Select and copy terminal text, browse bounded scrollback,
  or save and replay a session. Command blocks are optional.
- **Manage tmux visually.** List local or explicitly chosen SSH-host tmux sessions, attach them as Kea tabs,
  and explicitly kill persistent sessions without remembering tmux commands.
- **Choose what persists.** Sessions start temporary. Saving is explicit;
  recordings and persisted history are unencrypted and may contain secrets.

## Getting started

Windows releases provide a **current-user installer** under
`%LOCALAPPDATA%\\Programs\\Kea`; it does not require administrator privileges.
Installed Windows builds can check GitHub Releases from the title bar, verify the
release asset's SHA-256 digest, download the update while Kea keeps running, then
restart into it only after explicit confirmation. The portable
Windows ZIP remains available for manual use. Linux and macOS continue to use
standalone release archives. Release binaries are not Authenticode/code-signed
yet, so Windows may still show a SmartScreen warning on the initial download.
Linux needs a Vulkan-capable graphics stack and the system libraries listed in
the [source setup](docs/usage.md#run-from-source).

To build from source, install stable Rust and the platform build dependencies
described in the [user guide](docs/usage.md#run-from-source), then:

```sh
git clone https://github.com/ManuelZierl/kea.git
cd kea
cargo run --locked --release
```

### Try your first command

See the [sample-data quickstart](docs/quickstart-demo.md) for a visual
walkthrough of editing, submitting, recalling and switching surfaces.

1. Open a fresh local shell. Click the **composer** below the terminal and type
   `echo hello`. Press **Ctrl+Enter** to submit.
2. If Kea asks for confirmation, check which program is waiting above. Press
   **Enter** to send to that program or **Esc** to keep editing. Look for
   `hello` in the terminal.
3. Press **Ctrl+Up** in the composer. Change `hello` to `again`. Recall leaves
   the command in the editor until you submit it. **Ctrl+R** searches earlier
   input and **Enter** inserts a match.
4. Press **Ctrl+L** to work directly in the terminal. In a terminal app such as
   Vim, keys now go to the app. Press **Ctrl+L** again to return to the composer.

In the composer, **Enter** adds a line outside confirmation and search.
Try two lines of `echo` commands in a shell with bracketed paste enabled.
If the shell cannot accept multiline input safely, submit one line at a time.

### Everyday shortcuts

| Action | Default |
| --- | --- |
| New terminal / close terminal | Ctrl+Shift+T / Ctrl+Shift+W |
| Next / previous terminal | Ctrl+Tab / Ctrl+Shift+Tab |
| Newline in the composer | Enter |
| Submit draft to the active terminal receiver | Ctrl+Enter |
| Switch terminal ⇄ composer | Ctrl+L / Cmd+L |
| Recall previous / next draft | Ctrl+Up / Ctrl+Down |
| Search submitted input and memories | Ctrl+R |
| Complete in the composer | Tab |

**Submit** sends authored text followed by Enter, without a per-command shell
wrapper. At an explicitly reported ready input prompt it submits immediately.
Otherwise it asks for a second Enter; another key cancels without sending.
Multiline sends require bracketed paste. Ctrl+Shift+Enter remains a legacy alias
for the same guarded action. Integrated remote and nested shells use the same
[active-input contract](docs/active-input.md). Native TUI completion remains
available with terminal focus; composer providers require explicit configuration.
Shortcuts and appearance are configurable in Settings. The
[user guide](docs/usage.md) covers selection, configuration, shell integration,
history and privacy in detail.

## Contributing

Contributions are welcome: bug reports, documentation, desktop testing and code.
Start with [CONTRIBUTING.md](CONTRIBUTING.md), especially the platform testing
notes. Open pull requests against **`develop`**; **`main`** holds release-ready
work. Please follow our [Code of Conduct](CODE_OF_CONDUCT.md).

For vulnerabilities, see [SECURITY.md](SECURITY.md). For design and implementation,
see the [architecture](docs/architecture.md) and [documentation index](docs/index.md).

## License

[MIT](LICENSE). Dependencies retain their licenses. Kea is independent, not an
official Zed feature or extension.
