use super::*;
use gpui::TestAppContext;
use gpui_component::Root;

struct EmptyView;

impl gpui::Render for EmptyView {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        gpui::div()
    }
}

#[gpui::test]
fn component_composition_is_not_a_submittable_command(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        register_languages();
    });
    let window = cx.add_window(|window, cx| {
        let view = cx.new(|_| EmptyView);
        Root::new(view, window, cx)
    });
    window
        .update(cx, |_, window, cx| {
            let editor = new_draft(
                Some(ShellFlavor::Posix),
                &Settings::default(),
                "",
                window,
                cx,
            );
            editor.update(cx, |state, cx| {
                state.focus(window, cx);
                state.replace_and_mark_text_in_range(None, "日本", None, window, cx);
                assert!(state.marked_text_range(window, cx).is_some());
            });
            assert!(submission_text(&editor, window, cx).is_none());
            editor.update(cx, |state, cx| {
                state.replace_text_in_range(None, "日本語", window, cx)
            });
            assert_eq!(
                submission_text(&editor, window, cx).as_deref(),
                Some("日本語")
            );
        })
        .unwrap();
}

#[gpui::test]
fn component_replaces_utf16_ranges_without_a_keycode_approximation(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        register_languages();
    });
    let window = cx.add_window(|window, cx| {
        let view = cx.new(|_| EmptyView);
        Root::new(view, window, cx)
    });
    window
        .update(cx, |_, window, cx| {
            let editor = new_draft(None, &Settings::default(), "a😀ö", window, cx);
            editor.update(cx, |state, cx| {
                state.replace_text_in_range(Some(1..3), "ä", window, cx);
                assert_eq!(state.value().as_ref(), "aäö");
                let mut adjusted = None;
                assert_eq!(
                    state
                        .text_for_range(1..2, &mut adjusted, window, cx)
                        .as_deref(),
                    Some("ä")
                );
            });
            let fresh = new_draft(None, &Settings::default(), "", window, cx);
            assert!(fresh.read(cx).value().is_empty());
            assert_ne!(fresh.entity_id(), editor.entity_id());
            let plain = Settings {
                syntax_highlighting: false,
                line_numbers: true,
                ..Settings::default()
            };
            let editor = new_draft(
                Some(ShellFlavor::Posix),
                &plain,
                "not highlighted",
                window,
                cx,
            );
            assert_eq!(editor.read(cx).value().as_ref(), "not highlighted");
        })
        .unwrap();
}

#[gpui::test]
fn additive_selection_copy_is_ordered_and_selected_send_is_safe(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        register_languages();
    });
    let window = cx.add_window(|window, cx| {
        let view = cx.new(|_| EmptyView);
        Root::new(view, window, cx)
    });
    window
        .update(cx, |_, window, cx| {
            let editor = new_draft(None, &Settings::default(), "zero 😀 one two", window, cx);
            editor.update(cx, |state, cx| {
                state.focus(window, cx);
                state.add_selection(0..4, cx);
                state.add_selection(10..13, cx);
                assert_eq!(
                    state.selected_texts(),
                    vec!["zero".to_string(), "one".to_string()]
                );
            });
            assert!(selected_text_for_submission(&editor, window, cx).is_none());
            editor.update(cx, |state, cx| state.clear_multiple_selections(window, cx));
            assert_eq!(
                selected_text_for_submission(&editor, window, cx).as_deref(),
                Some("one")
            );
        })
        .unwrap();
}

#[gpui::test]
fn multi_range_unicode_replacement_is_one_undo_step(cx: &mut TestAppContext) {
    let result = undo_redo_after(cx, |window, cx| {
        let editor = new_draft(None, &Settings::default(), "zero 😀 one", window, cx);
        editor.update(cx, |state, cx| {
            state.add_selection(10..13, cx);
            state.add_selection(0..4, cx);
            state.replace_text_in_range(None, "🦜", window, cx);
            assert_eq!(state.selected_ranges(), vec![4..4, 14..14]);
        });
        editor
    });
    assert_eq!(
        result,
        (
            "🦜 😀 🦜".into(),
            "zero 😀 one".into(),
            "🦜 😀 🦜".into(),
            0
        )
    );
}

#[gpui::test]
fn single_line_and_masked_fields_cannot_acquire_additive_edits(cx: &mut TestAppContext) {
    cx.update(gpui_component::init);
    cx.add_window(|window, cx| {
        for masked in [false, true] {
            let field = cx.new(|cx| {
                InputState::new(window, cx)
                    .masked(masked)
                    .default_value("abcd")
            });
            field.update(cx, |state, cx| {
                state.add_selection(0..1, cx);
                state.add_selection(2..3, cx);
                assert!(!state.has_multiple_selections());
                assert_eq!(state.value().as_ref(), "abcd");
            });
        }
        let view = cx.new(|_| EmptyView);
        Root::new(view, window, cx)
    });
}

#[gpui::test]
fn successful_fresh_draft_commits_exact_submission_for_recall(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        register_languages();
    });
    let window = cx.add_window(|window, cx| {
        let view = cx.new(|_| EmptyView);
        Root::new(view, window, cx)
    });
    window
        .update(cx, |_, window, cx| {
            let editor = new_draft(
                None,
                &Settings::default(),
                "prompt\nwith details",
                window,
                cx,
            );
            editor.update(cx, |state, cx| state.focus(window, cx));
            assert_eq!(
                submission_text(&editor, window, cx).as_deref(),
                Some("prompt\nwith details")
            );
            let fresh = new_draft(None, &Settings::default(), "", window, cx);
            fresh.update(cx, |state, cx| state.focus(window, cx));
            assert_eq!(submitted_history_len(cx), 1);
            assert!(navigate_submitted_drafts(
                HistoryDirection::Previous,
                window,
                cx
            ));
            assert_eq!(fresh.read(cx).value().as_ref(), "prompt\nwith details");
        })
        .unwrap();
}

#[gpui::test]
fn recall_navigates_all_submissions_not_just_the_last(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        register_languages();
    });
    let window = cx.add_window(|window, cx| {
        let view = cx.new(|_| EmptyView);
        Root::new(view, window, cx)
    });
    window
        .update(cx, |_, window, cx| {
            // Mimic two successful Runs: reading the focused draft stages the
            // submission candidate, and the empty fresh draft commits it.
            for submitted in ["echo one", "echo two"] {
                let editor = new_draft(None, &Settings::default(), submitted, window, cx);
                editor.update(cx, |state, cx| state.focus(window, cx));
                assert_eq!(
                    submission_text(&editor, window, cx).as_deref(),
                    Some(submitted)
                );
                let fresh = new_draft(None, &Settings::default(), "", window, cx);
                fresh.update(cx, |state, cx| state.focus(window, cx));
                let _ = editor;
            }
            assert_eq!(submitted_history_len(cx), 2);
            let composer = cx
                .default_global::<DraftRecallGlobal>()
                .current_editor
                .clone()
                .unwrap();
            assert!(navigate_submitted_drafts(
                HistoryDirection::Previous,
                window,
                cx
            ));
            assert_eq!(composer.read(cx).value().as_ref(), "echo two");
            assert!(navigate_submitted_drafts(
                HistoryDirection::Previous,
                window,
                cx
            ));
            assert_eq!(composer.read(cx).value().as_ref(), "echo one");
            assert!(navigate_submitted_drafts(
                HistoryDirection::Next,
                window,
                cx
            ));
            assert_eq!(composer.read(cx).value().as_ref(), "echo two");
            assert!(navigate_submitted_drafts(
                HistoryDirection::Next,
                window,
                cx
            ));
            assert_eq!(composer.read(cx).value().as_ref(), "");
        })
        .unwrap();
}

#[gpui::test]
fn failed_send_or_edit_as_new_is_not_misclassified_as_submission(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        register_languages();
    });
    let window = cx.add_window(|window, cx| {
        let view = cx.new(|_| EmptyView);
        Root::new(view, window, cx)
    });
    window
        .update(cx, |_, window, cx| {
            let editor = new_draft(None, &Settings::default(), "not sent", window, cx);
            editor.update(cx, |state, cx| state.focus(window, cx));
            assert_eq!(
                submission_text(&editor, window, cx).as_deref(),
                Some("not sent")
            );
            assert_eq!(submitted_history_len(cx), 0);

            let edited = new_draft(None, &Settings::default(), "historical block", window, cx);
            edited.update(cx, |state, cx| state.focus(window, cx));
            assert_eq!(submitted_history_len(cx), 0);
            assert!(!navigate_submitted_drafts(
                HistoryDirection::Previous,
                window,
                cx
            ));
        })
        .unwrap();
}

#[gpui::test]
fn terminal_tabs_preserve_independent_recall_and_scratch(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        register_languages();
    });
    let window = cx.add_window(|window, cx| {
        let view = cx.new(|_| EmptyView);
        Root::new(view, window, cx)
    });
    window
        .update(cx, |_, window, cx| {
            let a = new_draft(None, &Settings::default(), "submitted A", window, cx);
            a.update(cx, |state, cx| state.focus(window, cx));
            assert_eq!(
                submission_text(&a, window, cx).as_deref(),
                Some("submitted A")
            );
            let a = new_draft(None, &Settings::default(), "", window, cx);
            a.update(cx, |state, cx| {
                state.focus(window, cx);
                state.replace_text_in_range(None, "scratch A", window, cx);
            });
            assert!(navigate_submitted_drafts(
                HistoryDirection::Previous,
                window,
                cx
            ));
            activate_tab_history(1, cx);
            let b = new_draft(None, &Settings::default(), "draft B", window, cx);
            b.update(cx, |state, cx| state.focus(window, cx));
            assert_eq!(submitted_history_len(cx), 0);
            assert!(!navigate_submitted_drafts(
                HistoryDirection::Previous,
                window,
                cx
            ));
            // Reading a candidate is not a successful send; switching discards it.
            assert_eq!(submission_text(&b, window, cx).as_deref(), Some("draft B"));
            activate_tab_history(2, cx);
            let c = new_draft(None, &Settings::default(), "", window, cx);
            assert_eq!(submitted_history_len(cx), 0);
            assert!(c.read(cx).value().is_empty());
            activate_tab_history(0, cx);
            a.update(cx, |state, cx| state.focus(window, cx));
            assert_eq!(submitted_history_len(cx), 1);
            assert_eq!(a.read(cx).value().as_ref(), "submitted A");
            assert!(navigate_submitted_drafts(
                HistoryDirection::Next,
                window,
                cx
            ));
            assert_eq!(a.read(cx).value().as_ref(), "scratch A");
            activate_tab_history(1, cx);
            assert_eq!(submitted_history_len(cx), 0);
            assert_eq!(b.read(cx).value().as_ref(), "draft B");
            forget_tab_history(0, cx);
            assert!(!cx
                .default_global::<DraftRecallGlobal>()
                .inactive
                .contains_key(&0));
        })
        .unwrap();
}

#[gpui::test]
fn interleaved_tabs_share_one_persistence_writer(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        register_languages();
    });
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("drafts.txt");
    let window = cx.add_window(|window, cx| {
        let view = cx.new(|_| EmptyView);
        Root::new(view, window, cx)
    });
    window
        .update(cx, |_, window, cx| {
            // As at startup: the seed entries are what the file already holds.
            std::fs::write(&path, "old\n").unwrap();
            set_history_persistence(path.clone(), vec!["old".into()], cx);
            for (id, text) in [(0, "A"), (1, "B"), (0, "C")] {
                activate_tab_history(id, cx);
                let draft = new_draft(None, &Settings::default(), text, window, cx);
                draft.update(cx, |state, cx| state.focus(window, cx));
                assert_eq!(submission_text(&draft, window, cx).as_deref(), Some(text));
                new_draft(None, &Settings::default(), "", window, cx);
            }
            cx.default_global::<DraftRecallGlobal>().persisted.flush();
            assert_eq!(
                crate::editor::history::load_history_file(&path).unwrap(),
                vec!["old", "A", "B", "C"]
            );
            assert_eq!(submitted_history_len(cx), 3); // old, A, C; B belongs to tab 1
            activate_tab_history(1, cx);
            assert_eq!(submitted_history_len(cx), 2); // old, B
        })
        .unwrap();
}

#[gpui::test]
fn closed_recall_contexts_do_not_accumulate(cx: &mut TestAppContext) {
    cx.update(|cx| {
        for id in 0..1000 {
            activate_tab_history(id, cx);
            forget_tab_history(id, cx);
        }
        activate_tab_history(1000, cx);
        assert!(cx.default_global::<DraftRecallGlobal>().inactive.is_empty());
    });
}

struct DraftView(Entity<InputState>);

impl gpui::Render for DraftView {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        use gpui::{ParentElement as _, Styled as _};
        gpui::div()
            .size_full()
            .child(gpui_component::input::Input::new(&self.0))
    }
}

/// Render the draft so that Undo/Redo travel the real action-dispatch path.
fn undo_redo_after(
    cx: &mut TestAppContext,
    make: impl FnOnce(&mut Window, &mut App) -> Entity<InputState> + 'static,
) -> (String, String, String, usize) {
    cx.update(|cx| {
        gpui_component::init(cx);
        register_languages();
    });
    let mut draft = None;
    let window = cx.add_window(|window, cx| {
        let editor = make(window, cx);
        draft = Some(editor.clone());
        let view = cx.new(|_| DraftView(editor));
        Root::new(view, window, cx)
    });
    let draft = draft.unwrap();
    let value = |cx: &mut TestAppContext| {
        window
            .update(cx, |_, _, cx| draft.read(cx).value().to_string())
            .unwrap()
    };
    window
        .update(cx, |_, window, cx| {
            draft.update(cx, |s, cx| s.focus(window, cx))
        })
        .unwrap();
    cx.run_until_parked();
    let initial = value(cx);
    window
        .update(cx, |_, window, cx| {
            window.dispatch_action(Box::new(gpui_component::input::Undo), cx)
        })
        .unwrap();
    cx.run_until_parked();
    let undone = value(cx);
    let history = window
        .update(cx, |_, _, cx| submitted_history_len(cx))
        .unwrap();
    window
        .update(cx, |_, window, cx| {
            window.dispatch_action(Box::new(gpui_component::input::Redo), cx)
        })
        .unwrap();
    cx.run_until_parked();
    (initial, undone, value(cx), history)
}

#[gpui::test]
fn undo_in_fresh_draft_restores_submitted_text_without_resubmitting(cx: &mut TestAppContext) {
    let (initial, undone, redone, history) = undo_redo_after(cx, |window, cx| {
        // Mirror the host: history is committed explicitly before the fresh
        // draft is created, which clears the submission candidate.
        record_submission("swallowed ö😀", cx);
        draft_after_submission(None, &Settings::default(), "swallowed ö😀", window, cx)
    });
    assert_eq!(initial, "");
    assert_eq!(undone, "swallowed ö😀");
    // Restoring is an edit of the current draft, never another submission.
    assert_eq!(history, 1);
    assert_eq!(redone, "");
}

#[gpui::test]
fn non_submitted_drafts_start_without_undo_history(cx: &mut TestAppContext) {
    let (initial, undone, _, history) = undo_redo_after(cx, |window, cx| {
        new_draft(None, &Settings::default(), "edit as new", window, cx)
    });
    assert_eq!(initial, "edit as new");
    assert_eq!(undone, "edit as new");
    assert_eq!(history, 0);
}

#[gpui::test]
fn leading_space_submissions_are_recallable_but_not_persisted(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        register_languages();
    });
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("drafts.txt");
    cx.update(|cx| {
        set_history_persistence(path.clone(), Vec::new(), cx);
        record_submission("kept", cx);
        record_submission(" export TOKEN=secret", cx);
        assert_eq!(submitted_history_len(cx), 2);
        cx.default_global::<DraftRecallGlobal>().persisted.flush();
    });
    assert_eq!(
        crate::editor::history::load_history_file(&path).unwrap(),
        vec!["kept"]
    );
}
