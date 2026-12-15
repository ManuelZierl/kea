use super::*;
use gpui_component::input as edit;
use kea_app::{editor::completion, reverse_search::InputKind, terminal::input};
use std::path::PathBuf;

/// Why the active terminal currently refuses input. Shown prominently, because
/// a silently paused Submit is otherwise indistinguishable from a broken one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum NotLive {
    /// Rewound into recorded history; the live process keeps running.
    History,
    /// The visible screen is frozen for selection; live output continues.
    Frozen,
    /// The terminal process ended or never started.
    Ended,
}

impl NotLive {
    pub(super) fn of(running: bool, history: bool, frozen: bool) -> Option<Self> {
        if history {
            Some(Self::History)
        } else if frozen {
            Some(Self::Frozen)
        } else if !running {
            Some(Self::Ended)
        } else {
            None
        }
    }

    pub(super) fn badge(self) -> &'static str {
        match self {
            Self::History => "Not live · History",
            Self::Frozen => "Not live · Frozen",
            Self::Ended => "Ended",
        }
    }

    pub(super) fn banner(self) -> &'static str {
        match self {
            Self::History => "Not live: you are viewing recorded history. Submit returns live for confirmation.",
            Self::Frozen => "Not live: the terminal view is frozen for selection. Submit returns live for confirmation.",
            Self::Ended => "The terminal process has ended. Submit has nowhere to send; open a new terminal tab.",
        }
    }

    pub(super) fn submit_refusal(self) -> &'static str {
        match self {
            Self::History => "Not live (viewing history). Nothing was sent; your draft is kept. Return live, then Submit again.",
            Self::Frozen => "Not live (frozen view). Nothing was sent; your draft is kept. Return live, then Submit again.",
            Self::Ended => "The terminal process has ended. Nothing was sent; your draft is kept.",
        }
    }

    pub(super) fn can_return_live(self) -> bool {
        !matches!(self, Self::Ended)
    }
}

impl KeaView {
    pub(super) fn not_live(&self) -> Option<NotLive> {
        NotLive::of(
            self.session.is_running(),
            self.session.is_history(),
            self.session.is_frozen(),
        )
    }

    /// `run_shell` is retained as a configuration alias. Both old actions now
    /// submit authored text to the current receiver, never shell driver source.
    pub(super) fn run_shell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = command_editor::submission_text(&self.editor, window, cx) else {
            return;
        };
        self.request_submission(text, true, window, cx);
    }

    pub(super) fn request_submission(
        &mut self,
        text: String,
        consume: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if text.is_empty() {
            return;
        }
        self.pump_session(cx);
        let returned = consume
            && self.visible
            && self.session.is_running()
            && self.not_live().is_some_and(NotLive::can_return_live);
        if returned {
            self.invoke(
                &Invoke {
                    action: Action::GoLive,
                },
                window,
                cx,
            );
            self.pump_session(cx);
        }
        if !self.visible || !self.session.input_allowed() {
            self.pending_run = None;
            let message = if !self.session.is_running() {
                NotLive::Ended.submit_refusal()
            } else {
                self.not_live().map_or(
                    "This terminal is not visible. Nothing was sent.",
                    NotLive::submit_refusal,
                )
            };
            self.result(Err(anyhow::anyhow!(message)), cx);
            return;
        }
        let Some(draft) = command_editor::submission_text(&self.editor, window, cx) else {
            return;
        };
        // History is committed explicitly after a successful PTY write, never by
        // constructing an empty section after a split or cancelled submission.
        command_editor::cancel_submission_candidate(cx);

        // Validate the transport before arming confirmation. This preserves
        // the existing zero-byte rejection for unsupported multiline input;
        // the History/Frozen return path still performs this check only after
        // returning live and refreshing receiver state.
        if self.pending_insertion.is_some() {
            self.notice =
                Some("Waiting for PowerShell acknowledgement. No additional input sent.".into());
            cx.notify();
            return;
        }
        if !self.can_insert_native(&text, consume) {
            if let Err(error) = input::paste(&text, self.session.bracketed_paste()) {
                self.result(Err(error), cx);
                return;
            }
        }
        self.interrupt.cancel();
        self.composer_workflow.menu = None;
        self.dismiss_completion();
        if !returned && self.input_context.ready() {
            self.submit_text(text, consume, window, cx);
        } else {
            self.pending_run = Some(PendingRun {
                text,
                draft,
                consume,
                editor: self.editor.clone(),
                context_generation: self.input_context.generation(),
                released: !self.composer_enter_down,
            });
            self.notice = Some(if returned {
                "Returned to live. Nothing was sent. Inspect the terminal before confirming.".into()
            } else {
                "Input state is unconfirmed or nonempty. Nothing has been sent.".into()
            });
            cx.notify();
        }
    }

    fn can_insert_native(&self, text: &str, consume: bool) -> bool {
        consume
            && text.contains('\n')
            && !self.session.bracketed_paste()
            && self.native_insertion.is_some()
            && self.settings.powershell_native_insertion
            && self.input_context.native_nonce().is_some()
    }

    pub(super) fn finish_native_insertion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pending) = &self.pending_insertion else {
            return;
        };
        let reply = self
            .input_context
            .take_native_reply(pending.generation, &pending.nonce);
        let current = self.visible
            && window.is_window_active()
            && pending.started.elapsed().as_secs() < 5
            && self.session.input_allowed()
            && self.editor == pending.editor
            && self.editor.read(cx).value().as_ref() == pending.text;
        if current && reply.is_none() && pending.generation == self.input_context.generation() {
            return;
        }
        let pending = self.pending_insertion.take().unwrap();
        if reply == Some(true) && current {
            self.record_delivery(&pending.text, InputKind::PowerShell, Some("local"), cx);
            self.finish_delivery(&pending.text, true, window, cx);
        } else {
            self.notice = Some(if reply == Some(false) {
                "PowerShell rejected the request. Draft kept; inspect the terminal buffer.".into()
            } else {
                "PowerShell delivery uncertain or draft changed. Inspect the terminal before retrying.".into()
            });
        }
        cx.notify();
    }

    fn submit_text(
        &mut self,
        text: String,
        consume: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shell_ready = self.input_context.shell_ready();
        let context_id = self.input_context.id().to_owned();
        let kind = match self.input_context.kind() {
            kea_app::terminal::context::ReceiverKind::Posix if shell_ready => InputKind::Posix,
            kea_app::terminal::context::ReceiverKind::PowerShell if shell_ready => {
                InputKind::PowerShell
            }
            _ => InputKind::Application,
        };
        self.pending_run = None;
        if self.can_insert_native(&text, consume) {
            let nonce = self.input_context.native_nonce().unwrap().to_owned();
            let result = self
                .native_insertion
                .as_ref()
                .unwrap()
                .write_request(&nonce, &text)
                .and_then(|request| {
                    self.session.send(b"\x1b[24~".to_vec())?;
                    self.document.note_terminal_input();
                    Ok(request)
                });
            self.input_context.invalidate();
            self.prompt_line.invalidate();
            match result {
                Ok(request) => {
                    self.pending_insertion = Some(PendingInsertion {
                        nonce,
                        generation: self.input_context.generation(),
                        started: Instant::now(),
                        editor: self.editor.clone(),
                        text,
                        _request: request,
                    });
                    self.notice = Some("Waiting for PowerShell to accept the draft…".into());
                    cx.notify();
                }
                Err(error) => self.result(Err(error), cx),
            }
            return;
        }
        let result = input::paste(&text, self.session.bracketed_paste()).and_then(|mut bytes| {
            bytes.push(b'\r');
            self.session.send(bytes)
        });
        if let Err(error) = result {
            self.result(Err(error), cx);
            return;
        }
        self.record_delivery(&text, kind, shell_ready.then_some(&context_id), cx);
        self.input_context.invalidate();
        self.prompt_line.invalidate();
        self.document.note_terminal_input();
        self.finish_delivery(&text, consume, window, cx);
    }

    fn record_delivery(
        &mut self,
        text: &str,
        kind: InputKind,
        context: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        if let Some(context_id) = context.filter(|_| {
            !text.is_empty()
                && text.len() <= kea_document::MAX_COMMAND_BYTES
                && !text.contains('\0')
        }) {
            let id = self.document.allocate_id();
            let at = self.session.note_submission(id, context_id, text);
            self.document.note_submission(id, context_id, text, at);
        }
        let directory = context
            .is_some()
            .then(|| self.document.directory().map(ToOwned::to_owned))
            .flatten();
        self.reverse_search.update(cx, |search, cx| {
            search.record(text.to_owned(), kind, directory, cx)
        });
        command_editor::record_submission(text, cx);
    }

    fn finish_delivery(
        &mut self,
        text: &str,
        consume: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut closed = None;
        self.session.scroll_bottom();
        self.session.clear_terminal_selection();
        self.clear_composer_layout_history();
        if consume {
            closed = self.finish_section_submission(text, window, cx);
        }
        self.save_recovery(cx);

        self.dismiss_completion();
        match self.settings.post_submit_focus {
            kea_app::config::settings::PostSubmitFocus::Editor => self.focus_editor(window, cx),
            kea_app::config::settings::PostSubmitFocus::Terminal => window.focus(&self.focus),
        }
        self.document_ui.page_start = None;
        self.document_ui.dirty = true;
        self.notice = closed;
        cx.notify();
        self.capture_draft_history_warning(cx);
    }

    pub(super) fn submit_button(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let confirming = self.pending_run.is_some();
        self.pump_session(cx);
        if let Some(pending) = self.pending_run.take() {
            let valid = self.visible
                && self.session.input_allowed()
                && pending.editor == self.editor
                && pending.context_generation == self.input_context.generation()
                && command_editor::submission_text(&self.editor, window, cx).as_deref()
                    == Some(&pending.draft);
            command_editor::cancel_submission_candidate(cx);
            if valid {
                self.submit_text(pending.text, pending.consume, window, cx);
            }
        } else if !confirming {
            self.run_shell(window, cx);
        }
    }

    pub(super) fn send_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.run_shell(window, cx);
    }

    /// Runs before action dispatch, but only while the actual composer owns
    /// focus. Cancellation falls through to ordinary platform text editing.
    pub(super) fn composer_keystroke(
        &mut self,
        event: &KeystrokeEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.workflow_keystroke(event, window, cx) {
            return;
        }
        if !self.editor.focus_handle(cx).is_focused(window) {
            return;
        }
        if self.editor.update(cx, |state, cx| {
            state.marked_text_range(window, cx).is_some()
        }) {
            self.pending_run = None;
            return;
        }
        let confirming = self.pending_run.is_some();
        self.pump_session(cx);
        let key = &event.keystroke;
        if matches!(key.key.as_str(), "enter" | "return") {
            self.composer_enter_down = true;
        }
        if matches!(
            key.key.as_str(),
            "control" | "ctrl" | "shift" | "alt" | "cmd" | "super"
        ) {
            return;
        }
        let plain = !key.modifiers.control
            && !key.modifiers.alt
            && !key.modifiers.platform
            && !key.modifiers.function;
        let enter = matches!(key.key.as_str(), "enter" | "return")
            && !key.modifiers.alt
            && !key.modifiers.platform
            && !key.modifiers.function
            && (!key.modifiers.shift || key.modifiers.control);
        let confirm_key = enter
            || matches!(
                self.keymap.action_for(key),
                Some(Action::RunShell | Action::SendApplication)
            );
        if confirming {
            if let Some(pending) = self.pending_run.as_ref() {
                let valid = pending.editor == self.editor
                    && pending.context_generation == self.input_context.generation()
                    && self.editor.read(cx).value().as_ref() == pending.draft
                    && self.session.input_allowed();
                if confirm_key && valid && self.visible {
                    if pending.released {
                        let pending = self.pending_run.take().unwrap();
                        self.submit_text(pending.text, pending.consume, window, cx);
                    }
                    // A held first chord cannot acknowledge its own warning.
                    cx.stop_propagation();
                    return;
                }
            }
            self.pending_run = None;
            self.notice = None;
            cx.notify();
            if confirm_key {
                cx.stop_propagation();
                return;
            }
        }
        if self.completion_is_current(window, cx) && plain {
            match key.key.as_str() {
                "tab" => {
                    self.move_completion(!key.modifiers.shift, window, cx);
                    cx.stop_propagation();
                }
                "enter" | "return" if !key.modifiers.shift => {
                    self.accept_completion(window, cx);
                    cx.stop_propagation();
                }
                _ => {}
            }
        }
    }

    pub(super) fn composer_key_up(
        &mut self,
        event: &KeyUpEvent,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        let physical = if event.keystroke.key == "return" {
            "enter"
        } else {
            event.keystroke.key.as_str()
        };
        self.composer_workflow
            .owned_keys
            .retain(|key| key != physical);
        self.interrupt.swallowed.retain(|key| key != physical);
        self.composer_workflow
            .key_latch
            .release(&event.keystroke.key);
        self.interrupt.key_latch.release(&event.keystroke.key);
        if matches!(event.keystroke.key.as_str(), "enter" | "return") {
            self.composer_enter_down = false;
            if let Some(pending) = &mut self.pending_run {
                pending.released = true;
            }
        }
    }

    pub(super) fn insert_newline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editor.focus_handle(cx).is_focused(window) {
            return;
        }
        self.editor.update(cx, |state, cx| {
            if state.marked_text_range(window, cx).is_none() {
                state.replace_text_in_range(None, "\n", window, cx);
            }
        });
        self.dismiss_completion();
        cx.notify();
    }

    pub(super) fn complete_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = command_editor::submission_text(&self.editor, window, cx) else {
            return;
        };
        let cursor = self.editor.read(cx).cursor();
        if self.move_completion(true, window, cx) {
            return;
        }
        if !self.candidates.is_empty() {
            self.dismiss_completion();
        }
        let line_prefix = text[..cursor].rsplit('\n').next().unwrap_or("");
        if line_prefix.trim().is_empty() {
            window.dispatch_action(Box::new(edit::Indent), cx);
            return;
        }
        if self.completion_rx.is_some() {
            return;
        }
        self.pump_session(cx);
        let completion_context = self.input_context.local_shell_ready();
        let provider = self
            .input_context
            .ready()
            .then(|| {
                self.completion_providers
                    .for_context(self.input_context.id())
            })
            .flatten();
        if !completion_context && provider.is_none() {
            self.notice = Some("Native completion is available with terminal focus. This receiver has no configured composer completion provider; no text was sent.".into());
            cx.notify();
            return;
        }
        self.completion_context = self.input_context.generation();
        self.completion_source = if provider.is_some() {
            format!("Provider: {}", self.input_context.id())
        } else {
            "Local suggestions (not native shell completion)".into()
        };
        let context_id = self.input_context.id().to_owned();
        let directory = completion_context
            .then(|| self.document.directory().map(PathBuf::from))
            .flatten();
        let shell_path = completion_context
            .then(|| self.shell_metadata.path().map(ToOwned::to_owned))
            .flatten();
        let history = self
            .document
            .blocks()
            .iter()
            .rev()
            .take(500)
            .map(|block| block.input.clone())
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>();
        let shell = self.shell;
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        self.completion_generation = self.completion_generation.wrapping_add(1);
        let generation = self.completion_generation;
        self.completion_invalidated = false;
        self.completion_rx = Some(rx);
        std::thread::spawn(move || {
            let candidates = if let Some(provider) = provider {
                provider
                    .complete(generation, &context_id, &text, cursor)
                    .map_err(|error| error.to_string())
            } else {
                Ok(completion::suggest(
                    &text,
                    cursor,
                    directory.as_deref(),
                    shell_path.as_deref(),
                    &history,
                    shell,
                ))
            };
            let _ = tx.send((generation, text, cursor, candidates));
        });
    }

    pub(super) fn apply_completion(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(candidate) = self.candidates.get(index).cloned() else {
            return;
        };
        let valid = self.completion_is_current(window, cx);
        if valid {
            let range = self.completion_text[..candidate.range.start]
                .encode_utf16()
                .count()
                ..self.completion_text[..candidate.range.end]
                    .encode_utf16()
                    .count();
            self.editor.update(cx, |state, cx| {
                if state.marked_text_range(window, cx).is_none() {
                    state.replace_text_in_range(Some(range), &candidate.replacement, window, cx);
                }
                state.focus(window, cx);
            });
        }
        self.dismiss_completion();
        cx.notify();
    }

    pub(super) fn completion_is_current(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.candidates.is_empty()
            || !self.editor.focus_handle(cx).is_focused(window)
            || self.completion_context != self.input_context.generation()
        {
            return false;
        }
        let expected_text = self.completion_text.clone();
        let expected_cursor = self.completion_cursor;
        self.editor.update(cx, |state, cx| {
            state.value().as_ref() == expected_text
                && state.cursor() == expected_cursor
                && state.marked_text_range(window, cx).is_none()
        })
    }

    pub(super) fn dismiss_completion(&mut self) {
        if self.completion_rx.is_some() {
            self.completion_invalidated = true;
        }
        self.candidates.clear();
        self.completion_bounds.clear();
        self.completion_index = 0;
        self.completion_scroll.scroll_to_item(0);
        self.completion_text.clear();
        self.completion_cursor = 0;
        if self.notice.as_deref().is_some_and(|notice| {
            notice.starts_with("Local suggestions")
                || notice.starts_with("Provider:")
                || notice.starts_with("No completion")
        }) {
            self.notice = None;
        }
    }

    pub(super) fn accept_completion(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.completion_is_current(window, cx) {
            return false;
        }
        let index = self.completion_index;
        self.apply_completion(index, window, cx);
        true
    }

    pub(super) fn move_completion(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.completion_is_current(window, cx) {
            return false;
        }
        self.completion_index =
            next_completion_index(self.completion_index, self.candidates.len(), forward);
        self.completion_scroll.scroll_to_item(self.completion_index);
        cx.notify();
        true
    }

    pub(super) fn move_completion_row(
        &mut self,
        down: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.completion_is_current(window, cx) {
            return false;
        }
        let points = self
            .completion_bounds
            .iter()
            .map(|bounds| {
                bounds.map(|b| {
                    let center = b.center();
                    (f32::from(center.x), f32::from(center.y))
                })
            })
            .collect::<Vec<_>>();
        self.completion_index = vertical_completion_index(self.completion_index, &points, down);
        self.completion_scroll.scroll_to_item(self.completion_index);
        cx.notify();
        true
    }

    pub(super) fn open_reverse_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pending_run = None;
        self.dismiss_completion();
        let editor = self.editor.clone();
        let enabled = self.session.input_allowed();
        let directory = self
            .input_context
            .shell_ready()
            .then(|| self.document.directory().map(ToOwned::to_owned))
            .flatten();
        let kind = match (self.input_context.shell_ready(), self.input_context.kind()) {
            (true, kea_app::terminal::context::ReceiverKind::Posix) => InputKind::Posix,
            (true, kea_app::terminal::context::ReceiverKind::PowerShell) => InputKind::PowerShell,
            _ => InputKind::Application,
        };
        self.reverse_search.update(cx, |search, cx| {
            search.set_target(editor, enabled, cx);
            search.open(directory, kind, window, cx);
        });
        cx.notify();
    }

    pub(super) fn toggle_blocks(&mut self, cx: &mut Context<Self>) {
        self.show_blocks = !self.show_blocks;
        self.document_ui.page_start = None;
        self.document_scroll.scroll_to_bottom();
        cx.notify();
    }
}

fn next_completion_index(current: usize, len: usize, forward: bool) -> usize {
    if len == 0 {
        return 0;
    }
    if forward {
        (current + 1) % len
    } else if current == 0 {
        len - 1
    } else {
        current - 1
    }
}

fn vertical_completion_index(current: usize, points: &[Option<(f32, f32)>], down: bool) -> usize {
    let Some(Some((x, y))) = points.get(current) else {
        return next_completion_index(current, points.len(), down);
    };
    points
        .iter()
        .enumerate()
        .filter_map(|(index, point)| {
            let (px, py) = (*point)?;
            let dy = if down { py - y } else { y - py };
            (dy > 1.).then_some((index, dy, (px - x).abs()))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.2.total_cmp(&b.2)))
        .map_or_else(
            || next_completion_index(current, points.len(), down),
            |(index, _, _)| index,
        )
}

#[cfg(test)]
#[path = "../../tests/unit/app/composer.rs"]
mod tests;
