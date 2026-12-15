use super::*;

impl KeaView {
    pub(in crate::app) fn cancel_workflow(&mut self) {
        self.interrupt.cancel();
        self.composer_workflow.menu = None;
        // Keep physical-key ownership until release, even after changing sections.
    }

    pub(in crate::app) fn validate_workflow(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.validate_interrupt(window, cx);
        if !self.visible || !window.is_window_active() {
            self.cancel_workflow();
            self.composer_workflow.key_latch.clear();
            self.composer_workflow.owned_keys.clear();
            self.interrupt.key_latch.clear();
            self.interrupt.swallowed.clear();
            return;
        }
        let valid = self.composer_workflow.menu.as_ref().is_none_or(|menu| {
            menu.target == self.editor
                && self.editor.read(cx).value().as_ref() == menu.source
                && self.editor.read(cx).cursor() == menu.cursor
                && (menu.focus.is_focused(window)
                    || menu.value.focus_handle(cx).is_focused(window)
                    || menu
                        .preview_editors
                        .iter()
                        .any(|e| e.focus_handle(cx).contains_focused(window, cx)))
        });
        if !valid {
            self.composer_workflow.menu = None;
        }
    }

    pub(in crate::app) fn has_pending_sections(&self, cx: &App) -> bool {
        self.composer_workflow
            .sections
            .iter()
            .any(|editor| !editor.read(cx).value().is_empty())
    }

    pub(in crate::app) fn sync_composer_section(&mut self, cx: &mut Context<Self>) {
        let workflow = &mut self.composer_workflow;
        if workflow.sections[workflow.active] != self.editor {
            workflow.sections[workflow.active] = self.editor.clone();
            workflow.undo.clear();
            workflow.redo.clear();
            workflow.menu = None;
            workflow.subscriptions = observe_sections(&workflow.sections, cx);
        }
        command_editor::activate_section(&self.editor, cx);
    }

    pub(in crate::app) fn select_composer_section(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(editor) = self.composer_workflow.sections.get(index).cloned() else {
            return;
        };
        self.cancel_workflow();
        self.pending_run = None;
        self.dismiss_completion();
        self.composer_workflow.active = index;
        self.editor = editor;
        self.observe_composer(cx);
        cx.notify();
    }

    pub(in crate::app) fn navigate_composer(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.editor_available(window, cx) {
            return;
        }
        let count = self.composer_workflow.sections.len();
        let active = self.composer_workflow.active;
        let index = if forward {
            (active + 1) % count
        } else {
            (active + count - 1) % count
        };
        self.select_composer_section(index, cx);
        self.composer_workflow.scroll.scroll_to_item(index);
        self.focus_editor(window, cx);
    }

    pub(in crate::app) fn editor_available(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.visible
            && self.editor.focus_handle(cx).is_focused(window)
            && self.editor.update(cx, |state, cx| {
                state.marked_text_range(window, cx).is_none()
            })
    }

    fn snapshot_layout(&self, cx: &App) -> LayoutSnapshot {
        LayoutSnapshot {
            editors: self.composer_workflow.sections.clone(),
            values: self
                .composer_workflow
                .sections
                .iter()
                .map(|e| e.read(cx).value().to_string())
                .collect(),
            active: self.composer_workflow.active,
        }
    }

    fn install_layout(
        &mut self,
        editors: Vec<Entity<InputState>>,
        active: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.composer_workflow.sections = editors;
        self.composer_workflow.subscriptions =
            observe_sections(&self.composer_workflow.sections, cx);
        self.select_composer_section(active, cx);
        self.composer_workflow.scroll.scroll_to_item(active);
        self.focus_editor(window, cx);
        self.save_recovery(cx);
    }

    fn retain_layout_change(&mut self, before: LayoutSnapshot, cx: &App) {
        let after = self.snapshot_layout(cx);
        let workflow = &mut self.composer_workflow;
        workflow.redo.clear();
        workflow.undo.push(LayoutChange { before, after });
        while workflow.undo.len() > MAX_LAYOUT_HISTORY
            || workflow.undo.iter().map(LayoutChange::bytes).sum::<usize>()
                > MAX_LAYOUT_HISTORY_BYTES
        {
            workflow.undo.remove(0);
        }
    }

    pub(in crate::app) fn split_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editor_available(window, cx) {
            return;
        }
        let text = self.editor.read(cx).value();
        let cursor = self.editor.read(cx).cursor();
        if let Some(plan) = EditPlan::split(&text, cursor) {
            self.apply_composer_split(plan, window, cx);
        } else {
            self.notice = Some(
                "This draft exceeds the 256 KiB editor-action limit; it was not changed.".into(),
            );
            cx.notify();
        }
    }

    pub(in crate::app) fn apply_composer_plan(
        &mut self,
        plan: EditPlan,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.apply_composer_plan_at(plan, 0, window, cx);
    }

    pub(in crate::app) fn apply_composer_split(
        &mut self,
        plan: EditPlan,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.apply_composer_plan_at(plan, 1, window, cx);
    }

    fn apply_composer_plan_at(
        &mut self,
        plan: EditPlan,
        active_offset: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.editor_available(window, cx)
            || !plan.is_current(&self.editor.read(cx).value(), self.editor.read(cx).cursor())
        {
            self.notice =
                Some("The draft changed; open composer actions again. Nothing was applied.".into());
            cx.notify();
            return;
        }
        let new_count = self.composer_workflow.sections.len() - 1 + plan.sections.len();
        if plan.sections.is_empty() || new_count > workflow::MAX_SECTIONS {
            self.notice = Some("At most 32 draft tabs are allowed. Nothing was changed.".into());
            cx.notify();
            return;
        }
        self.pending_run = None;
        self.dismiss_completion();
        command_editor::cancel_submission_candidate(cx);
        if plan.sections.len() == 1 {
            self.editor.update(cx, |state, cx| {
                state.replace_text_in_range(
                    Some(0..plan.source.encode_utf16().count()),
                    &plan.sections[0],
                    window,
                    cx,
                );
            });
        } else {
            let before = self.snapshot_layout(cx);
            if before.bytes().saturating_mul(2)
                + plan.sections.iter().map(String::len).sum::<usize>()
                > MAX_LAYOUT_HISTORY_BYTES
            {
                self.notice = Some(
                    "The structural-undo budget is full for this draft. Nothing was changed."
                        .into(),
                );
                cx.notify();
                return;
            }
            let mut editors = self.composer_workflow.sections.clone();
            let index = self.composer_workflow.active;
            let replacements = plan
                .sections
                .iter()
                .map(|text| command_editor::new_draft(self.shell, &self.settings, text, window, cx))
                .collect::<Vec<_>>();
            if active_offset == 1 {
                replacements[1].update(cx, |state, cx| {
                    state.set_cursor_position(
                        gpui_component::input::Position::default(),
                        window,
                        cx,
                    );
                });
            }
            editors.splice(index..index + 1, replacements);
            self.install_layout(editors, index + active_offset, window, cx);
            self.retain_layout_change(before, cx);
        }
        self.composer_workflow.menu = None;
        cx.notify();
    }

    pub(in crate::app) fn merge_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editor_available(window, cx) || self.composer_workflow.active == 0 {
            return;
        }
        let before = self.snapshot_layout(cx);
        let index = self.composer_workflow.active;
        let merged = format!("{}\n{}", before.values[index - 1], before.values[index]);
        if merged.len() > workflow::MAX_ACTION_BYTES
            || before.bytes().saturating_mul(2) + merged.len() > MAX_LAYOUT_HISTORY_BYTES
        {
            self.notice =
                Some("Merged text exceeds the editor-action budget. Nothing was changed.".into());
            cx.notify();
            return;
        }
        command_editor::cancel_submission_candidate(cx);
        let mut editors = before.editors.clone();
        let replacement =
            command_editor::new_draft(self.shell, &self.settings, &merged, window, cx);
        editors.splice(index - 1..index + 1, [replacement]);
        self.install_layout(editors, index - 1, window, cx);
        self.retain_layout_change(before, cx);
    }

    pub(in crate::app) fn undo_composer_layout(
        &mut self,
        redo: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.editor_available(window, cx) {
            return;
        }
        let workflow = &mut self.composer_workflow;
        let stack = if redo {
            &mut workflow.redo
        } else {
            &mut workflow.undo
        };
        let Some(change) = stack.last() else { return };
        let expected = if redo { &change.before } else { &change.after };
        if !expected.matches(&workflow.sections, cx) {
            self.notice = Some("Undo intervening text edits first. Composer layout undo will not discard edited text.".into());
            cx.notify();
            return;
        }
        let change = stack.pop().unwrap();
        let target = if redo { &change.after } else { &change.before };
        self.install_layout(target.editors.clone(), target.active, window, cx);
        if redo {
            self.composer_workflow.undo.push(change);
        } else {
            self.composer_workflow.redo.push(change);
        }
    }

    pub(in crate::app) fn clear_composer_layout_history(&mut self) {
        self.composer_workflow.undo.clear();
        self.composer_workflow.redo.clear();
    }

    /// How to reopen a closed draft tab, naming the configured shortcut.
    fn reopen_hint(&self) -> String {
        match self.keymap.label_or(Action::UndoComposerLayout, "") {
            shortcut if !shortcut.is_empty() => {
                format!("Undo draft tab change ({shortcut}) reopens it.")
            }
            _ => format!(
                "Actions ({}) → Undo draft tab change reopens it.",
                self.keymap.label(Action::ComposerActions)
            ),
        }
    }

    /// Returns a notice when the submitted tab was closed, for the caller to
    /// show after reporting the submission result.
    pub(in crate::app) fn finish_section_submission(
        &mut self,
        submitted: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        // Only a completed PTY write reaches here. Never wait for child completion.
        self.clear_composer_layout_history();
        let index = self.composer_workflow.active;
        let mut editors = self.composer_workflow.sections.clone();
        if editors.len() == 1 || self.settings.submitted_draft == SubmittedDraft::Keep {
            // The tab stays; its fresh draft's first Undo restores the text.
            editors[index] = command_editor::draft_after_submission(
                self.shell,
                &self.settings,
                submitted,
                window,
                cx,
            );
            self.install_layout(editors, index, window, cx);
            return None;
        }
        // Close the submitted tab and continue with the one that takes its
        // place (or the previous one at the end). Structural undo reopens it
        // with its text; nothing is ever re-sent.
        let before = self.snapshot_layout(cx);
        editors.remove(index);
        let next = index.min(editors.len() - 1);
        self.install_layout(editors, next, window, cx);
        if before.bytes().saturating_mul(2) <= MAX_LAYOUT_HISTORY_BYTES {
            self.retain_layout_change(before, cx);
            Some(format!(
                "Sent; the draft tab closed. {}",
                self.reopen_hint()
            ))
        } else {
            Some("Sent; the draft tab closed. Recall the text with submitted-draft history.".into())
        }
    }

    /// Insert an empty draft tab after the active one and focus it.
    pub(in crate::app) fn add_composer_section(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.composer_workflow.sections.len() >= workflow::MAX_SECTIONS {
            self.notice = Some("At most 32 draft tabs are allowed. Nothing was changed.".into());
            cx.notify();
            return;
        }
        // Never let creating an empty draft look like a completed submission.
        command_editor::cancel_submission_candidate(cx);
        let before = self.snapshot_layout(cx);
        let index = self.composer_workflow.active + 1;
        let mut editors = before.editors.clone();
        editors.insert(
            index,
            command_editor::new_draft(self.shell, &self.settings, "", window, cx),
        );
        self.install_layout(editors, index, window, cx);
        self.retain_layout_change(before, cx);
    }

    /// Close a draft tab without sending it. Structural undo reopens it.
    pub(in crate::app) fn close_composer_section(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let count = self.composer_workflow.sections.len();
        if count < 2 || index >= count {
            return;
        }
        let before = self.snapshot_layout(cx);
        if before.bytes().saturating_mul(2) > MAX_LAYOUT_HISTORY_BYTES {
            // Closing must stay reversible; never drop a large draft silently.
            self.notice = Some(
                "These drafts are too large to reopen after closing. Nothing was closed; merge or clear the draft first."
                    .into(),
            );
            cx.notify();
            return;
        }
        command_editor::cancel_submission_candidate(cx);
        let active = self.composer_workflow.active;
        let mut editors = before.editors.clone();
        editors.remove(index);
        let next = if index < active {
            active - 1
        } else {
            active.min(editors.len() - 1)
        };
        self.install_layout(editors, next, window, cx);
        self.retain_layout_change(before, cx);
        self.notice = Some(format!(
            "Draft tab closed; nothing was sent. {}",
            self.reopen_hint()
        ));
        cx.notify();
    }

    /// Ask the window to move the active draft's text to another terminal tab.
    pub(in crate::app) fn request_draft_move(
        &mut self,
        target: kea_app::tabs::TabId,
        cx: &mut Context<Self>,
    ) {
        if !self.visible {
            return;
        }
        let Some((_, label)) = self
            .draft_move_targets
            .iter()
            .find(|(id, _)| *id == target)
            .cloned()
        else {
            return;
        };
        self.composer_workflow.move_open = false;
        let editor = self.editor.clone();
        let text = editor.read(cx).value().to_string();
        cx.emit(WorkspaceEvent::MoveDraft(tabs::DraftMove {
            target,
            label,
            editor,
            text,
        }));
    }

    /// Receive a moved draft while this terminal tab is hidden. The text gets a
    /// new editor owned only by this tab; it is selected when the tab is shown.
    pub(in crate::app) fn receive_moved_draft(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        if self.composer_workflow.sections.len() >= workflow::MAX_SECTIONS {
            return Err("The target terminal already has 32 draft tabs. Nothing was moved.");
        }
        let editor = command_editor::detached_draft(self.shell, &self.settings, text, window, cx);
        self.composer_workflow.sections.push(editor.clone());
        self.composer_workflow.subscriptions =
            observe_sections(&self.composer_workflow.sections, cx);
        self.clear_composer_layout_history();
        self.composer_workflow.reveal = Some(editor);
        self.save_recovery(cx);
        cx.notify();
        Ok(())
    }

    /// Remove a draft that now lives in another terminal tab. Structural undo
    /// is cleared: reopening it here would duplicate the moved text.
    pub(in crate::app) fn complete_draft_move(
        &mut self,
        editor: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self
            .composer_workflow
            .sections
            .iter()
            .position(|section| section == editor)
        else {
            return;
        };
        command_editor::cancel_submission_candidate(cx);
        let active = self.composer_workflow.active;
        let mut editors = self.composer_workflow.sections.clone();
        editors.remove(index);
        if editors.is_empty() {
            editors.push(command_editor::new_draft(
                self.shell,
                &self.settings,
                "",
                window,
                cx,
            ));
        }
        let next = if index < active {
            active - 1
        } else {
            active.min(editors.len() - 1)
        };
        self.clear_composer_layout_history();
        self.install_layout(editors, next, window, cx);
    }

    /// Select a draft that was moved here while the tab was hidden.
    pub(in crate::app) fn reveal_moved_draft(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.composer_workflow.reveal.take() else {
            return;
        };
        if let Some(index) = self
            .composer_workflow
            .sections
            .iter()
            .position(|section| *section == editor)
        {
            self.select_composer_section(index, cx);
            self.composer_workflow.scroll.scroll_to_item(index);
        }
    }

    pub(in crate::app) fn send_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editor_available(window, cx) {
            return;
        }
        let selected = command_editor::selected_text_for_submission(&self.editor, window, cx);
        if let Some(text) = selected {
            self.request_submission(text, false, window, cx);
        } else if self.editor.read(cx).has_multiple_selections() {
            self.notice = Some("Select a single range to send. Nothing was sent.".into());
            cx.notify();
        }
    }
}

impl KeaView {
    pub(super) fn reorder_draft(
        &mut self,
        order: &[Entity<InputState>],
        from: usize,
        to: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if from == to
            || from >= order.len()
            || to >= order.len()
            || order != self.composer_workflow.sections
            || !self.visible
            || self.editor.update(cx, |state, cx| {
                state.marked_text_range(window, cx).is_some()
            })
        {
            return;
        }
        let before = self.snapshot_layout(cx);
        if before.bytes().saturating_mul(2) > MAX_LAYOUT_HISTORY_BYTES {
            self.notice = Some("Drafts exceed the undo limit. Order unchanged.".into());
            cx.notify();
            return;
        }
        let mut editors = order.to_vec();
        let moved = editors.remove(from);
        editors.insert(to, moved);
        let Some(active) = editors.iter().position(|editor| editor == &self.editor) else {
            return;
        };
        command_editor::cancel_submission_candidate(cx);
        self.composer_workflow.move_open = false;
        self.install_layout(editors, active, window, cx);
        self.retain_layout_change(before, cx);
    }
}
