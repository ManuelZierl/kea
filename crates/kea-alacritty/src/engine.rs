use alacritty_terminal::{
    event::{Event as TerminalEvent, EventListener},
    grid::Dimensions,
    term::{ClipboardType, Config},
    vte::ansi::{Handler, NamedPrivateMode, Processor},
    Term,
};
use kea_core::{Projection, Recording, Size};
use std::sync::{Arc, Mutex};

use crate::TERMINAL_SCROLLBACK_LINES;

const MAX_PENDING_TERMINAL_EVENTS: usize = 256;
pub const MAX_CLIPBOARD_STORE_BYTES: usize = 1024 * 1024;

#[derive(Debug, Default, Eq, PartialEq)]
pub struct ClipboardStores {
    pub latest: Option<String>,
    pub rejected: usize,
}

#[derive(Clone, Default)]
pub(crate) struct Listener {
    replies: Option<Arc<Mutex<Vec<String>>>>,
    clipboard_stores: Option<Arc<Mutex<ClipboardStores>>>,
}

fn push_bounded(queue: &Option<Arc<Mutex<Vec<String>>>>, value: String) {
    let Some(queue) = queue else {
        return;
    };
    let mut queue = queue.lock().unwrap_or_else(|e| e.into_inner());
    if queue.len() < MAX_PENDING_TERMINAL_EVENTS {
        queue.push(value);
    }
}

fn push_clipboard_store(queue: &Option<Arc<Mutex<ClipboardStores>>>, value: String) {
    let Some(queue) = queue else {
        return;
    };
    let mut queue = queue.lock().unwrap_or_else(|e| e.into_inner());
    if value.len() > MAX_CLIPBOARD_STORE_BYTES {
        queue.rejected = queue.rejected.saturating_add(1);
    } else {
        // The platform clipboard only observes the latest accepted request.
        queue.latest = Some(value);
    }
}

impl EventListener for Listener {
    fn send_event(&self, event: TerminalEvent) {
        // Live engines may return protocol replies and request writes to the
        // platform clipboard. Clipboard reads, title changes, bells, URL
        // opening and PTY resize requests remain ignored. Historical engines
        // have no event queues, so replay cannot perform either live effect.
        match event {
            TerminalEvent::PtyWrite(text) => push_bounded(&self.replies, text),
            TerminalEvent::ClipboardStore(ClipboardType::Clipboard, text) => {
                push_clipboard_store(&self.clipboard_stores, text);
            }
            _ => {}
        }
    }
}

struct Geometry(Size);

impl Dimensions for Geometry {
    fn total_lines(&self) -> usize {
        self.screen_lines()
    }

    fn screen_lines(&self) -> usize {
        usize::from(self.0.rows)
    }

    fn columns(&self) -> usize {
        usize::from(self.0.columns)
    }
}

pub struct Engine {
    pub(crate) terminal: Term<Listener>,
    pub(crate) parser: Processor,
    replies: Option<Arc<Mutex<Vec<String>>>>,
    clipboard_stores: Option<Arc<Mutex<ClipboardStores>>>,
    pub(crate) size: Size,
    pub(crate) selection_anchor: Option<alacritty_terminal::index::Point>,
    pub(crate) selection_head: Option<alacritty_terminal::index::Point>,
    pub(crate) selection_block: bool,
    pub(crate) selection_explicit: bool,
    pub(crate) selection_invalidated: bool,
    pub(crate) additional_selections: Vec<StoredSelection>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct StoredSelection {
    pub head: alacritty_terminal::index::Point,
    pub range: Option<alacritty_terminal::selection::SelectionRange>,
}

impl Engine {
    pub fn new(size: Size, live: bool) -> Self {
        let replies = live.then(|| Arc::new(Mutex::new(Vec::new())));
        let clipboard_stores = live.then(|| Arc::new(Mutex::new(ClipboardStores::default())));
        let listener = Listener {
            replies: replies.clone(),
            clipboard_stores: clipboard_stores.clone(),
        };
        let config = Config {
            scrolling_history: TERMINAL_SCROLLBACK_LINES,
            // Let applications explicitly negotiate the Kitty/CSI-u keyboard protocol.
            // Classic encoding remains authoritative until a mode is actually enabled.
            kitty_keyboard: true,
            ..Config::default()
        };
        Self {
            terminal: Term::new(config, &Geometry(size), listener),
            parser: Processor::new(),
            replies,
            clipboard_stores,
            size,
            selection_anchor: None,
            selection_head: None,
            selection_block: false,
            selection_explicit: false,
            selection_invalidated: false,
            additional_selections: Vec::new(),
        }
    }

    pub fn at(recording: &Recording, end: usize) -> std::io::Result<Self> {
        let mut engine = Self::new(recording.initial_size(), false);
        kea_core::replay(recording, end, &mut engine)?;
        Ok(engine)
    }

    pub fn size(&self) -> Size {
        self.size
    }

    /// Copy only the already-rendered terminal grid for an immutable local view.
    /// This is deliberately not a parser/replay checkpoint and has no live reply
    /// channel; callers must never feed output or input to the returned engine.
    pub fn frozen_grid(&self) -> Self {
        let mut frozen = Self::new(self.size, false);
        *frozen.terminal.grid_mut() = self.terminal.grid().clone();
        // The grid is copied identically, so a valid selection remains valid in
        // the frozen view. Keep the native range and Kea-side anchor/head
        // metadata together; Shift-click/drag uses both to extend it.
        frozen.terminal.selection = self.terminal.selection.clone();
        frozen.selection_anchor = self.selection_anchor;
        frozen.selection_head = self.selection_head;
        frozen.selection_block = self.selection_block;
        frozen.selection_explicit = self.selection_explicit;
        frozen.selection_invalidated = self.selection_invalidated;
        frozen.additional_selections = self.additional_selections.clone();
        if !self
            .terminal
            .mode()
            .contains(alacritty_terminal::term::TermMode::SHOW_CURSOR)
        {
            frozen
                .terminal
                .unset_private_mode(NamedPrivateMode::ShowCursor.into());
        }
        frozen
            .terminal
            .set_cursor_style(Some(self.terminal.cursor_style()));
        for index in 0..alacritty_terminal::term::color::COUNT {
            if let Some(color) = self.terminal.colors()[index] {
                frozen.terminal.set_color(index, color);
            }
        }
        frozen
    }

    pub fn drain_replies(&mut self) -> Vec<String> {
        self.replies
            .as_ref()
            .map(|q| std::mem::take(&mut *q.lock().unwrap_or_else(|e| e.into_inner())))
            .unwrap_or_default()
    }

    pub fn drain_clipboard_stores(&mut self) -> ClipboardStores {
        self.clipboard_stores
            .as_ref()
            .map(|q| std::mem::take(&mut *q.lock().unwrap_or_else(|e| e.into_inner())))
            .unwrap_or_default()
    }
}

impl Projection for Engine {
    fn output(&mut self, bytes: &[u8]) {
        if !bytes.is_empty() && self.has_secondary_selections() {
            self.invalidate_selection();
        }
        let had_selection = self.has_selection();
        let old_snapshot = self.selection_snapshot();
        self.parser.advance(&mut self.terminal, bytes);
        self.reconcile_selection(had_selection, old_snapshot);
    }

    fn resize(&mut self, size: Size) {
        if size != self.size && self.has_secondary_selections() {
            self.invalidate_selection();
        }
        let had_selection = self.has_selection();
        let snapshot = self.selection_snapshot();
        self.terminal.resize(Geometry(size));
        self.size = size;
        self.reconcile_selection(had_selection, snapshot);
    }
}

#[cfg(test)]
#[path = "../tests/unit/engine.rs"]
mod tests;
