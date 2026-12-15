---
title: Quickstart demo
nav_order: 2
---

# Quickstart demo

This short walkthrough uses harmless sample data. It demonstrates the two
surfaces without requiring a network connection, an SSH host or a coding-agent
account.

![Editing, confirming, recalling and switching to a terminal pager in Kea](assets/quickstart.gif)

1. Launch Kea with Bash. The recording uses a shell without integration so
   you can see the confirmation step. A ready integrated shell skips it.
2. Click the composer and enter:

   ```text
   printf 'sample row 1\nsample row 2\n'
   ```

3. Press **Ctrl+Enter**. If the receiver is not explicitly ready, inspect the
   confirmation and press **Enter** once to authorize it. The draft is replaced
   with a fresh empty draft after a successful submit.
4. Press **Ctrl+Up**, change `row 2` to `row 3`, and submit again. Recall inserts
   text for editing; it never runs a command by itself.
5. Press **Ctrl+L** to focus the terminal, then run:

   ```text
   seq 1 50 | less
   ```

   Press **q** to leave the pager, then **Ctrl+L** to return to the composer. Terminal focus preserves
   native shell/TUI input; composer focus provides multiline editing.

For a built checkout, `cargo run --locked --release -- --demo` opens the
offline sample recording used by the desktop smoke checks. The demo is
read-only, so it cannot execute commands.
