---
title: Compatibility
nav_order: 7
---

# Terminal compatibility gate

Kea should improve input around an existing terminal application without making
common terminal interaction unreliable. The regular-release support promise is
blocked on the compatibility paths below.

## Required behavior

| Area | Alpha contract |
| --- | --- |
| Normal keys | Without local text interaction, representable keys reach the child except the configurable composer escape. With a Kea selection/caret, only Copy/Esc/navigation are local; unrelated input clears it and reaches the child. |
| IME / Unicode | Platform composition is committed before bytes are sent; confirming an IME candidate never triggers a Kea action. |
| AltGr | Completed text wins over treating Ctrl+Alt as a control chord. |
| Paste | Bracketed paste is honored. Multiline Submit otherwise requires a confirmed [native PowerShell offer](active-input.md#opt-in-psreadline-native-insertion) for the whole draft. |
| OSC 52 clipboard | A visible live view's latest accepted OSC 52 store for the system clipboard reaches the local platform clipboard, including through SSH/tmux. Hidden-tab and frozen-view stores, primary-selection stores and clipboard-load/read requests are not promoted to host effects; replay remains side-effect-free. Retained clipboard content is bounded to 1 MiB, although the upstream terminal parser may transiently process larger OSC strings before rejection. |
| Keyboard extensions | Kea enables Alacritty's Kitty keyboard negotiation support, but classic terminal encoding remains the fallback. Modified Enter uses CSI-u only after the child negotiated disambiguated keyboard input. |
| Mouse wheel | Legacy, UTF-8 and SGR wheel reports are forwarded when mouse reporting is active. Shift+wheel is always local scrollback. |
| Mouse buttons | Primary press/release is forwarded using the child's negotiated Legacy/UTF-8/SGR encoding. |
| Mouse drag/motion | Motion is forwarded only when Alacritty reports DECSET 1002/1003. Kea does not infer tracking mode from screen text. |
| Local selection | Shift+drag selects locally by default; the setting can forward it. Select text supplies explicit entry. Ownership stays fixed through release; local Alt adds a range and Shift+Alt starts a rectangle. Invalidated ranges become visible recovery carets. |
| Scrollback | Reading old output does not pause the PTY or force the viewport back to the tail on new output. |
| Shell semantics | Kea's shell instrumentation does not change the observable exit status or cwd semantics of editor-run commands. |

## Representative matrix

Before tagging alpha, manually exercise at least:

- Bash and PowerShell: direct typing, Ctrl+C, cwd changes, editor-run multiline commands and `$?`/`$LASTEXITCODE` behavior.
- OpenCode: composer send, Shift+Enter/modified Enter where negotiated, mouse selection/clicking, scrolling, interruption, terminal↔composer keyboard switching, draft recall, and OSC 52 copy into the local clipboard both locally and through SSH.
- Vim or Neovim: alternate screen, arrows/function keys, mouse click/drag when enabled, and clean return to the shell.
- SSH: local Kea composer can send to the remote application literally; Kea must not claim a remote cwd it cannot know.
- One REPL: native Tab/application input remains authoritative while editor completion stays local to the integrated shell.
- German/AltGr layout plus one real IME path on each release OS where available.
- [Terminal selection acceptance](terminal-text-selection.md#104-manual-acceptance), including disabled Shift override, explicit caret entry, focus loss, copy, changed output and IME precedence.

## Automated evidence

`terminal_mouse` unit tests cover protocol bytes for SGR/UTF-8/legacy input. `input` tests distinguish classic from negotiated modified Enter. The Linux graphical smoke fixture negotiates SGR drag reporting + Kitty level-1 keyboard input and verifies press, drag, release and Shift+Enter bytes reach the PTY.

## Current evidence record

Baseline recorded 2026-12-14:

| Environment / workload | Result | Evidence or missing prerequisite |
| --- | --- | --- |
| Linux x86_64, X11, Bash | PASS (hosted/local fixture only) | Alpha.4 acceptance; physical keyboard and clipboard remain unverified |
| Linux x86_64, PowerShell 7.7.1, PSReadLine 2.4.5 | PASS (local fixture only) | PTY offer, Unicode here-string, matching acknowledgement, exact single entry in both PowerShell and PSReadLine history, syntax rejection and preservation of an existing F12 binding |
| Linux x86_64, Wayland, Bash | NOT RUN | Physical Wayland desktop required |
| Windows x86_64, Windows PowerShell | NOT RUN | Physical non-admin desktop, profile and IME run required |
| Windows x86_64, PowerShell 7 | NOT RUN | Physical desktop and installed PSReadLine version required |
| Windows/Linux, SSH + tmux + OpenCode | NOT RUN | Real desktop reconnect, OSC 52 and tab-isolation run required |
| Windows/Linux, Vim/Neovim + REPL | NOT RUN | Real desktop native-input run required |
| macOS arm64 | BLOCKED | No real Mac acceptance; experimental only |

`PASS (hosted/local fixture only)` is not a supported-platform claim. Use
`PASS` only after the physical acceptance in `docs/manual-testing.md` has been
observed and recorded.

## Explicitly not claimed for the first regular release

Image protocols, sixel/graphics rendering, full Kitty higher-level key release/repeat reporting, hyperlinks/actions, and screen-reader certification are separate compatibility milestones. Unsupported advanced protocols must fail by omission rather than corrupting normal terminal input.
