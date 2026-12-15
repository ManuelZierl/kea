---
title: Session persistence
nav_order: 5
---

# Session persistence

Kea sessions start **Temporary**. Terminal output can contain secrets, so persistence is never silently enabled just because Kea is running.

A live temporary session can transition to **Saving locally** at any time. Kea first writes the canonical history still retained to a new `.kea` file, fsyncs that snapshot, then appends future terminal events through the bounded background journal. If older history was trimmed, the file explicitly records that missing prefix. Existing files are never overwritten.

Saved session locations are product-owned rather than tied to the working directory:

- Linux: `$XDG_STATE_HOME/kea/sessions/`, otherwise `~/.local/state/kea/sessions/`
- macOS: `~/Library/Application Support/Kea/Sessions/`
- Windows: `%APPDATA%\Kea\Sessions\`

Explicit `--record NEW.kea` remains supported for callers that want a specific create-new path.

## States shown to users

- **Temporary** — history exists only for the current process.
- **Saving locally** — a `.kea` journal exists and new retained events are appended to it.
- **Saving stopped** — disk persistence failed or was explicitly stopped. In-memory history may continue; the UI must not describe the saved file as complete.
- **Earlier history trimmed** — the oldest events were automatically evicted at the in-memory limit; recent output continues recording. Retained replay starts empty at the retained terminal size, without earlier parser/screen state, and is explicitly partial.
- **History stopped** — an invalid event prevented further capture; quota exhaustion alone no longer stops in-memory history.

## Invariants

- Saving is an explicit user action.
- Starting save mid-session includes history already retained before the action.
- Files use create-new semantics and Unix mode `0600` where applicable.
- Disk work after the initial snapshot stays off the render loop.
- Persistence failure never stops or queues terminal execution.
- In-memory history evicts older events in batches at 32 MiB of accounted data/overhead or 100,000 events. Nearby output reads are grouped for up to 50 ms or 64 KiB; live rendering, observations and protocol replies are immediate. Resize, submission and exit preserve ordering and flush pending output.
- A disk file has its own 32 MiB / 100,000-event budget. Reaching it stops that file visibly while rolling in-memory history continues. Explicit Save session can start a new file; existing recordings are never silently overwritten or extended beyond readable limits.
- `.kea` files are unencrypted. The UI must communicate that saved terminal content may include secrets.

## Alpha acceptance

The session-persistence release criteria are:

1. Start temporary, produce recognizable output, choose **Save session**, produce
   more output, close, and replay the file. Both periods must be present.
2. Saving to an existing path refuses rather than overwrites it.
3. A disk-writer failure leaves the live PTY running and visibly reports that
   saving stopped.
4. Exhausting retained history leaves the live PTY and recent capture running,
   evicts older events, and visibly identifies partial history. A reader's displayed
   frame stays frozen until they seek again, even if its events were evicted.
5. A session never explicitly saved creates no `.kea` recording.
6. Saved files on Unix are owner-only (`0600`).
7. Replay neither launches the original process nor sends input to it.

## Submitted-draft history

Draft recall is separate from `.kea` session recording. It is in-memory by
default. The opt-in `persist_history = true` setting stores submitted drafts in
`draft-history.txt` in the session directory and reloads up to 500 entries on
startup. The text is plaintext; Unix files are owner-only. Disabling the setting
does not remove a previously written file.

Each submission is appended (one line, synced) by a background writer, never
blocking the UI. Appends take an exclusive lock on `draft-history.txt.lock`, so
several Kea instances add to the same history instead of overwriting each other's
entries. Past 4 MiB the file is compacted to the newest 500 entries by writing
and syncing a complete sibling under the same lock. Submissions starting with a
space are not written. A write failure stops draft persistence and is reported
visibly while in-memory recall continues for the current process. Loading is
bounded to the newest 500 entries and rejects files larger than 16 MiB rather
than reading unbounded input during startup.

## Unsent-draft recovery

`draft_recovery = true` is a separate, opt-in setting for unsent composer text.
Kea writes bounded, private snapshots to the session data directory using a
checksummed sibling replacement. Writes are debounced and performed by a
background worker. A crash can lose the current 200 ms coalescing interval
plus the duration of a write. Only the last successful snapshot is recoverable.
The limit is 8 MiB including encoded metadata. One process owns the recovery
directory at a time; a conflicting or corrupt snapshot produces a warning.

After a crash or forced termination, the next normal launch offers the saved
drafts as editable composer sections. Recovery restores text and ordering only:
it never restores a PTY, receiver, confirmation, execution queue or live
connection, and nothing is submitted automatically. Drafts recovered from
multiple previous tabs are presented together in the initial composer because
the old terminal receivers no longer exist.

Normal quit and confirmed tab close discard the corresponding recovery snapshot.
An explicit update restart flushes it before replacing the process. With
recovery disabled, Kea does not create the recovery directory or write draft
content; close confirmation protects unsent work but cannot restore it.
Snapshots are plaintext in `draft-recovery/unsent.kea` under the session
directory and may contain secrets. Changes to the setting apply at the next
launch. Disabling recovery does not erase an existing crash snapshot; remove
that file with Kea closed to discard it.
