//! Window-level ownership. Terminal/composer state remains inside each KeaView.
use super::*;
use gpui_component::{
    button::{Button, ButtonVariants as _},
    input::{Input, InputEvent},
    ActiveTheme as _, Disableable as _, IconName, Selectable as _, Sizable as _, TitleBar,
    WindowExt as _,
};
use kea_app::{
    tabs::{TabId, Tabs, MAX_TERMINALS},
    tmux::{self, TmuxHost, TmuxSession},
};
use std::rc::Rc;
use std::{
    cell::RefCell,
    sync::mpsc::{self, Sender},
    time::Duration,
};

mod held_keys;
use held_keys::HeldWorkflowKeys;

pub(super) enum WorkspaceEvent {
    Action(Action),
    MoveDraft(DraftMove),
    SettingsChanged(Settings, settings_window::SettingsChange),
}
impl EventEmitter<WorkspaceEvent> for KeaView {}

/// Move a composer draft's text to another terminal tab. Only text moves:
/// editors, pending submissions and recall state stay per tab.
pub(super) struct DraftMove {
    pub target: TabId,
    pub label: String,
    pub editor: Entity<InputState>,
    pub text: String,
}

#[derive(Clone)]
enum TerminalBacking {
    Process,
    /// The exact session (id + server identity) this tab attached to.
    Tmux {
        session: TmuxSession,
    },
}

struct TerminalTab {
    view: Entity<KeaView>,
    title: String,
    backing: TerminalBacking,
    last_focus: InitialFocus,
    _events: Subscription,
    _changes: Subscription,
}

struct TmuxHistoryResult {
    tab: TabId,
    title: String,
    text: Result<tmux::TmuxHistory, String>,
}

struct TmuxUiResult {
    generation: u64,
    notice: Option<String>,
    sessions: Result<Vec<TmuxSession>, String>,
}

pub(super) struct KeaRoot {
    tabs: Tabs<TerminalTab>,
    keymap: Keymap,
    settings: Settings,
    focus: FocusHandle,
    scroll: ScrollHandle,
    preview: Option<TabPreview>,
    dragged_tab: Option<WeakEntity<DraggedTab>>,
    pub(super) notice: Option<String>,
    pub(super) update_notice: Option<String>,
    pub(super) close_allowed: bool,
    close_when_empty: bool,
    settings_generation: u64,
    window_handle: AnyWindowHandle,
    _activation: Subscription,
    held_keys: Option<HeldWorkflowKeys>,
    pub(super) update_available: Option<update::UpdateInfo>,
    pub(super) update_staged: Option<update::StagedUpdate>,
    pub(super) update_rx: Option<Receiver<update::WorkerResult>>,
    pub(super) update_action: Option<updater::UpdateAction>,
    _update_poll: Task<()>,
    tmux_open: bool,
    tmux_loading: bool,
    tmux_notice: Option<String>,
    tmux_sessions: Vec<TmuxSession>,
    tmux_generation: u64,
    tmux_tx: Sender<TmuxUiResult>,
    history_tx: Sender<TmuxHistoryResult>,
    history_loading: Option<TabId>,
    _tmux_pump: Task<()>,
    tmux_host: TmuxHost,
    tmux_host_input: Entity<InputState>,
    tmux_show_ssh: bool,
    _tmux_host_events: Subscription,
}

use super::tab_preview::TabPreview;

#[derive(Clone)]
struct DraggedTab {
    order: Vec<TabId>,
    id: TabId,
    label: String,
    source: WeakEntity<KeaRoot>,
}
impl Render for DraggedTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3()
            .py_1()
            .bg(cx.theme().background)
            .child(self.label.clone())
    }
}

#[derive(Default)]
struct WindowRegistry {
    roots: Vec<WeakEntity<KeaRoot>>,
}

impl Global for WindowRegistry {}

#[derive(Default)]
struct SharedWorkspaceSettings {
    snapshot: Option<(Settings, settings_window::SettingsChange)>,
    generation: u64,
}

impl Global for SharedWorkspaceSettings {}

impl KeaRoot {
    pub(super) fn register(entity: &Entity<Self>, cx: &mut App) {
        let registry = cx.default_global::<WindowRegistry>();
        registry.roots.retain(|root| root.upgrade().is_some());
        if !registry
            .roots
            .iter()
            .any(|root| root.entity_id() == entity.entity_id())
        {
            registry.roots.push(entity.downgrade());
        }
        let initial_settings = entity.read(cx).settings.clone();
        let shared = cx.default_global::<SharedWorkspaceSettings>();
        if shared.snapshot.is_none() {
            shared.snapshot = Some((
                initial_settings.clone(),
                settings_window::SettingsChange::Appearance(initial_settings.appearance),
            ));
        }
    }

    fn other_windows(&self, current: EntityId, cx: &App) -> Vec<(Entity<KeaRoot>, usize)> {
        cx.try_global::<WindowRegistry>()
            .into_iter()
            .flat_map(|registry| registry.roots.iter())
            .filter_map(|root| root.upgrade())
            .filter(|root| root.entity_id() != current)
            .enumerate()
            .map(|(index, root)| (root, index + 1))
            .collect()
    }

    fn base(
        keymap: Keymap,
        settings: Settings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let update_poll = cx.spawn_in(window, async move |this, cx| loop {
            Timer::after(std::time::Duration::from_millis(250)).await;
            let disconnected = cx
                .update(|window, cx| {
                    this.update(cx, |this, cx| this.poll_update(window, cx))
                        .is_err()
                })
                .unwrap_or(true);
            if disconnected {
                break;
            }
        });
        let (tmux_tx, tmux_rx) = mpsc::channel::<TmuxUiResult>();
        let (history_tx, history_rx) = mpsc::channel::<TmuxHistoryResult>();
        let tmux_pump = cx.spawn_in(window, async move |this, cx| loop {
            Timer::after(Duration::from_millis(50)).await;
            let disconnected = cx
                .update(|window, cx| {
                    this.update(cx, |this, cx| {
                        let mut changed = false;
                        while let Ok(result) = history_rx.try_recv() {
                            this.show_tmux_history(result, window, cx);
                            changed = true;
                        }
                        while let Ok(result) = tmux_rx.try_recv() {
                            if result.generation != this.tmux_generation {
                                continue;
                            }
                            this.tmux_loading = false;
                            match result.sessions {
                                Ok(sessions) => {
                                    this.tmux_sessions = sessions;
                                    this.tmux_notice = result.notice;
                                }
                                Err(error) => {
                                    this.tmux_sessions.clear();
                                    this.tmux_notice = Some(error);
                                }
                            }
                            changed = true;
                        }
                        if changed {
                            cx.notify();
                        }
                    })
                    .is_err()
                })
                .unwrap_or(true);
            if disconnected {
                break;
            }
        });
        let tmux_host_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("SSH alias or user@host"));
        let tmux_host_events =
            cx.subscribe_in(&tmux_host_input, window, |this, _, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) && this.tmux_open {
                    this.connect_tmux_ssh(window, cx);
                }
            });
        Self {
            tabs: Tabs::default(),
            keymap,
            settings,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            preview: None,
            dragged_tab: None,
            notice: None,
            update_notice: None,
            close_allowed: false,
            close_when_empty: false,
            settings_generation: 0,
            window_handle: window.window_handle(),
            _activation: cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    if let Some(id) = this.tabs.active_id() {
                        command_editor::activate_tab_history(id.0, cx);
                        if let Some(tab) = this.tabs.get(id) {
                            let editor = tab.view.read(cx).editor.clone();
                            command_editor::activate_section(&editor, cx);
                        }
                    }
                }
                cx.notify();
            }),
            held_keys: None,
            update_available: None,
            update_staged: None,
            update_rx: None,
            update_action: None,
            _update_poll: update_poll,
            tmux_open: false,
            tmux_loading: false,
            tmux_notice: None,
            tmux_sessions: Vec::new(),
            tmux_generation: 0,
            tmux_tx,
            history_tx,
            history_loading: None,
            _tmux_pump: tmux_pump,
            tmux_host: TmuxHost::default(),
            tmux_host_input,
            tmux_show_ssh: false,
            _tmux_host_events: tmux_host_events,
        }
    }

    pub(super) fn new(view: Entity<KeaView>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let keymap = view.read(cx).keymap.clone();
        let settings = view.read(cx).settings.clone();
        let initial_focus = if view.read(cx).focus.is_focused(window) {
            InitialFocus::Terminal
        } else {
            InitialFocus::Editor
        };
        let mut root = Self::base(keymap, settings, window, cx);
        let title = terminal_title(view.read(cx).shell, view.read(cx).session.is_running());
        root.attach(
            view,
            title.into(),
            TerminalBacking::Process,
            initial_focus,
            window,
            cx,
        );
        if root.settings.check_for_updates {
            root.begin_update_check(false, cx);
        }
        root
    }

    fn from_tab(
        id: TabId,
        mut tab: TerminalTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let keymap = tab.view.read(cx).keymap.clone();
        let settings = tab.view.read(cx).settings.clone();
        let mut root = Self::base(keymap, settings, window, cx);
        (tab._events, tab._changes) = Self::observe_tab(id, &tab.view, window, cx);
        assert!(
            root.tabs.insert_existing(id, tab, 0).is_ok(),
            "new window starts with an empty tab strip"
        );
        if let Some(tab) = root.tabs.active() {
            tab.view.update(cx, |view, cx| {
                view.visible = true;
                view.terminal_bounds = None;
                view.rebind_window(window, cx);
                cx.notify();
            });
        }
        root
    }

    fn attach(
        &mut self,
        view: Entity<KeaView>,
        title: String,
        backing: TerminalBacking,
        last_focus: InitialFocus,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = self.tabs.next_id();
        let (events, changes) = Self::observe_tab(id, &view, window, cx);
        let tab = TerminalTab {
            view,
            title,
            backing,
            last_focus,
            _events: events,
            _changes: changes,
        };
        assert!(
            self.tabs.insert(tab).is_ok(),
            "terminal capacity checked before spawning"
        );
        self.reveal_active();
    }

    fn observe_tab(
        id: TabId,
        view: &Entity<KeaView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Subscription, Subscription) {
        let events = cx.subscribe_in(
            view,
            window,
            move |this, _, event, window, cx| match event {
                WorkspaceEvent::Action(action) if this.tabs.active_id() == Some(id) => {
                    this.invoke_action(*action, window, cx);
                }
                WorkspaceEvent::MoveDraft(request)
                    if this.tabs.active_id() == Some(id) && request.target != id =>
                {
                    this.move_draft(id, request, window, cx);
                }
                WorkspaceEvent::SettingsChanged(settings, change) => {
                    this.settings = settings.clone();
                    let shared = cx.default_global::<SharedWorkspaceSettings>();
                    shared.snapshot = Some((settings.clone(), *change));
                    shared.generation = shared.generation.wrapping_add(1);
                    this.settings_generation = shared.generation;
                    let others: Vec<_> = this
                        .tabs
                        .iter()
                        .filter(|(other, _)| *other != id)
                        .map(|(_, tab)| tab.view.clone())
                        .collect();
                    for other in others {
                        other.update(cx, |view, cx| {
                            view.apply_shared_settings(settings.clone(), *change, window, cx);
                        });
                    }
                    cx.notify();
                }
                _ => {}
            },
        );
        (events, cx.observe(view, |_, _, cx| cx.notify()))
    }

    fn at_terminal_limit(&self, cx: &Context<Self>) -> bool {
        self.tabs.len()
            + self
                .other_windows(cx.entity().entity_id(), cx)
                .iter()
                .map(|(root, _)| root.read(cx).tabs.len())
                .sum::<usize>()
            >= MAX_TERMINALS
    }

    fn sync_shared_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let snapshot = cx
            .try_global::<SharedWorkspaceSettings>()
            .and_then(|shared| {
                (shared.generation > self.settings_generation)
                    .then(|| shared.snapshot.clone())
                    .flatten()
                    .map(|(settings, change)| (settings, change, shared.generation))
            });
        let Some((settings, change, generation)) = snapshot else {
            return;
        };
        self.settings = settings.clone();
        self.settings_generation = generation;
        let views: Vec<_> = self.tabs.iter().map(|(_, tab)| tab.view.clone()).collect();
        for view in views {
            view.update(cx, |view, cx| {
                view.apply_shared_settings(settings.clone(), change, window, cx);
            });
        }
        cx.notify();
    }

    fn take_tab(&mut self, id: TabId, cx: &mut Context<Self>) -> Option<TerminalTab> {
        let tab = self.tabs.remove(id)?;
        tab.view.update(cx, |view, cx| {
            view.visible = false;
            view.cancel_workflow();
            view.scroll_capture = None;
            view.composer_enter_down = false;
            view.pending_insertion = None;
            view.pending_run = None;
            view.dismiss_completion();
            view.terminal_gesture = None;
            view.terminal_gesture_bounds = None;
            view.terminal_selection_scroll_at = None;
            cx.notify();
        });
        if let Some(active) = self.tabs.active() {
            active.view.update(cx, |view, cx| {
                view.visible = true;
                view.terminal_bounds = None;
                cx.notify();
            });
        }
        if self.tabs.is_empty() {
            self.close_when_empty = true;
        }
        cx.notify();
        Some(tab)
    }

    fn accept_tab(
        &mut self,
        id: TabId,
        mut tab: TerminalTab,
        slot: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), TerminalTab> {
        if self.tabs.is_full() || slot > self.tabs.len() || self.tabs.get(id).is_some() {
            return Err(tab);
        }
        if self.tabs.active_id().is_some() {
            self.suspend_active(window, cx);
        }
        (tab._events, tab._changes) = Self::observe_tab(id, &tab.view, window, cx);
        self.tabs.insert_existing(id, tab, slot)?;
        self.close_when_empty = false;
        command_editor::activate_tab_history(id.0, cx);
        if let Some(tab) = self.tabs.get(id) {
            tab.view.update(cx, |view, cx| {
                view.visible = true;
                view.terminal_bounds = None;
                view.rebind_window(window, cx);
                cx.notify();
            });
        }
        self.focus_selected(window, cx);
        Ok(())
    }

    fn receive_from_window_now(
        &mut self,
        source: WeakEntity<KeaRoot>,
        id: TabId,
        slot: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.tabs.is_full() || self.tabs.get(id).is_some() || window.has_active_dialog(cx) {
            return false;
        }
        let Some(tab) = source
            .update(cx, |source, cx| source.take_tab(id, cx))
            .ok()
            .flatten()
        else {
            return false;
        };
        match self.accept_tab(id, tab, slot.min(self.tabs.len()), window, cx) {
            Ok(()) => true,
            Err(tab) => {
                let _ = source.update(cx, |source, cx| {
                    if source.tabs.insert_existing(id, tab, 0).is_ok() {
                        if let Some(tab) = source.tabs.get(id) {
                            tab.view.update(cx, |view, cx| {
                                view.visible = true;
                                cx.notify();
                            });
                        }
                        cx.notify();
                    }
                });
                false
            }
        }
    }

    fn schedule_receive_from_window(
        &mut self,
        source: WeakEntity<KeaRoot>,
        id: TabId,
        slot: usize,
        cx: &mut Context<Self>,
    ) {
        let target = cx.entity().downgrade();
        let handle = self.window_handle;
        cx.defer(move |cx| {
            let _ = handle.update(cx, move |_, window, cx| {
                let _ = target.update(cx, |target, cx| {
                    target.receive_from_window_now(source, id, slot, window, cx);
                });
            });
        });
    }

    fn move_to_existing_window(&mut self, target: Entity<KeaRoot>, cx: &mut Context<Self>) {
        let Some(id) = self.tabs.active_id() else {
            return;
        };
        let source = cx.entity().downgrade();
        target.update(cx, |target, cx| {
            target.schedule_receive_from_window(source, id, target.tabs.len(), cx);
        });
        self.notice = None;
        cx.notify();
    }

    fn move_to_new_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.tabs.active_id() else {
            return;
        };
        self.detach_tab(id, window, cx);
    }

    fn detach_tab(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(slot) = self.tabs.iter().position(|(key, _)| key == id) else {
            return;
        };
        if self.tabs.active_id() == Some(id) {
            self.suspend_active(window, cx);
        }
        let Some(tab) = self.take_tab(id, cx) else {
            return;
        };
        let settings = self.settings.clone();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1050.), px(780.)),
                cx,
            ))),
            window_min_size: Some(size(px(760.), px(500.))),
            titlebar: Some(TitlebarOptions {
                title: Some("Kea".into()),
                ..TitleBar::title_bar_options()
            }),
            window_decorations: cfg!(target_os = "linux").then_some(WindowDecorations::Client),
            app_id: Some("kea".into()),
            ..Default::default()
        };
        let pending = Rc::new(RefCell::new(Some(tab)));
        let pending_for_window = pending.clone();
        if let Err(error) = cx.open_window(options, move |window, cx| {
            rendering::apply_appearance(&settings, window, cx);
            let tab = pending_for_window
                .borrow_mut()
                .take()
                .expect("window callback runs at most once");
            let app = cx.new(|cx| KeaRoot::from_tab(id, tab, window, cx));
            KeaRoot::register(&app, cx);
            app.update(cx, |root, cx| root.focus_selected(window, cx));
            let weak = app.downgrade();
            window.on_window_should_close(cx, move |window, cx| {
                weak.update(cx, |root, cx| root.should_close(window, cx))
                    .unwrap_or(true)
            });
            cx.new(|cx| Root::new(app, window, cx))
        }) {
            let tab = pending
                .borrow_mut()
                .take()
                .expect("failed window retains the tab");
            let _ = self.accept_tab(id, tab, slot, window, cx);
            self.notice = Some(format!("Could not create window: {error:#}"));
        } else {
            self.focus_selected(window, cx);
        }
    }

    // On pointer-grabbing backends a release outside the window still comes
    // to the source. Only a live terminal drag may detach, never a draft drag.
    fn outside_release(
        &mut self,
        event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = self.dragged_tab.take().and_then(|weak| weak.upgrade()) else {
            return;
        };
        let drag = drag.read(cx).clone();
        if !cx.has_active_drag()
            || !window.is_window_active()
            || window.has_active_dialog(cx)
            || !self.tabs.iter().map(|(id, _)| id).eq(drag.order)
            || Bounds::new(Point::default(), window.viewport_size()).contains(&event.position)
        {
            return;
        }
        let point = window.bounds().origin + event.position;
        let mut destination = None;
        for (root, _) in self.other_windows(cx.entity().entity_id(), cx) {
            let handle = root.read(cx).window_handle;
            let Ok(bounds) = handle.update(cx, |_, other, _| other.bounds()) else {
                return;
            };
            if !bounds.contains(&point) {
                continue;
            }
            let target = root.read(cx);
            let local = point - bounds.origin;
            let strip = target.scroll.bounds();
            if destination.is_some() || !strip.contains(&local) {
                return;
            }
            let Some(widths) = (0..target.tabs.len())
                .map(|i| {
                    target
                        .scroll
                        .bounds_for_item(i)
                        .map(|b| f32::from(b.size.width))
                })
                .collect::<Option<Vec<_>>>()
            else {
                return;
            };
            let x = f32::from(local.x - strip.left() - target.scroll.offset().x);
            let Some(slot) = kea_app::tabs::drag_slot_external(&widths, x) else {
                return;
            };
            destination = Some((root, slot));
        }
        cx.stop_active_drag(window);
        cx.stop_propagation();
        self.preview = None;
        if let Some((root, slot)) = destination {
            root.update(cx, |root, cx| {
                root.schedule_receive_from_window(drag.source, drag.id, slot, cx)
            });
        } else {
            self.detach_tab(drag.id, window, cx);
        }
    }

    fn move_draft(
        &mut self,
        source: TabId,
        request: &DraftMove,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let DraftMove {
            target,
            label,
            editor,
            text,
        } = request;
        let (Some(source_tab), Some(target_tab)) = (self.tabs.get(source), self.tabs.get(*target))
        else {
            return;
        };
        let source_view = source_tab.view.clone();
        let target_view = target_tab.view.clone();
        let received =
            target_view.update(cx, |view, cx| view.receive_moved_draft(text, window, cx));
        source_view.update(cx, |view, cx| {
            match received {
                Ok(()) => {
                    view.complete_draft_move(editor, window, cx);
                    view.notice = Some(format!("Moved the draft to {label}. Nothing was sent."));
                }
                Err(message) => view.notice = Some(message.into()),
            }
            cx.notify();
        });
    }

    fn reveal_active(&self) {
        if let Some(index) = self
            .tabs
            .iter()
            .position(|(id, _)| Some(id) == self.tabs.active_id())
        {
            self.scroll.scroll_to_item(index);
        }
    }

    fn suspend_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.tabs.active_id() else {
            return;
        };
        let tab = self.tabs.get_mut(id).expect("active tab exists");
        tab.last_focus = if tab.view.read(cx).focus.is_focused(window) {
            InitialFocus::Terminal
        } else {
            InitialFocus::Editor
        };
        self.held_keys = Some(tab.view.update(cx, |view, cx| {
            let held = HeldWorkflowKeys::take(view);
            view.visible = false;
            view.scroll_capture = None;
            view.cancel_workflow();
            view.pending_run = None;
            view.composer_enter_down = false;
            view.dismiss_completion();
            view.terminal_gesture = None;
            view.terminal_gesture_bounds = None;
            view.terminal_selection_scroll_at = None;
            cx.notify();
            held
        }));
    }

    fn focus_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.tabs.active_id() {
            command_editor::activate_tab_history(id.0, cx);
        }
        if let Some(tab) = self.tabs.active() {
            let held = self.held_keys.take();
            tab.view.update(cx, |view, cx| {
                if let Some(held) = held {
                    held.restore(view);
                }
                view.visible = true;
                view.reveal_moved_draft(cx);
                // A hidden terminal keeps its last nonzero dimensions. Re-entering
                // layout resizes only this session using its actual canvas.
                view.terminal_bounds = None;
                if tab.last_focus == InitialFocus::Terminal {
                    window.focus(&view.focus);
                } else {
                    view.focus_editor(window, cx);
                }
                cx.notify();
            });
        } else {
            window.focus(&self.focus);
        }
        self.reveal_active();
        cx.notify();
    }

    fn workflow_key_up(&mut self, event: &KeyUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(held) = &mut self.held_keys {
            held.release(&event.keystroke.key);
        }
        // The tab bar and dialogs are outside KeaView's key-up ancestry. A
        // release there must still retire ownership, or the next press sticks.
        // When KeaView already handled this release, repeating it is harmless.
        if let Some(tab) = self.tabs.active() {
            tab.view.update(cx, |view, cx| {
                view.composer_key_up(event, window, cx);
            });
        }
    }

    fn activate(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) || self.tabs.get(id).is_none() {
            return;
        }
        if self.tabs.active_id() != Some(id) {
            self.suspend_active(window, cx);
            self.tabs.activate(id);
        }
        self.focus_selected(window, cx);
    }

    fn new_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
            return;
        }
        if self.at_terminal_limit(cx) {
            self.notice = Some(format!(
                "At most {MAX_TERMINALS} terminals can be open. Close one before opening another."
            ));
            cx.notify();
            return;
        }
        // Never repeat the startup command (which might be SSH or an arbitrary
        // program), nor reuse its --record path. New tabs are fresh local shells.
        let startup::SpawnedTerminal {
            session,
            shell,
            token,
            bootstrap,
            native_insertion,
        } = match startup::spawn_terminal(
            Vec::new(),
            None,
            self.settings.powershell_native_insertion,
        ) {
            Ok(value) => value,
            Err(error) => {
                self.notice = Some(format!("Could not open terminal: {error:#}"));
                cx.notify();
                return;
            }
        };
        self.suspend_active(window, cx);
        command_editor::activate_tab_history(self.tabs.next_id().0, cx);
        let document = Document::from_recording(session.recording());
        let focus = if shell.is_some() {
            InitialFocus::Editor
        } else {
            InitialFocus::Terminal
        };
        let view = cx.new(|cx| {
            let mut view = KeaView::new(
                session,
                document,
                shell,
                self.keymap.clone(),
                self.settings.clone(),
                focus,
                None,
                window,
                cx,
            );
            view.set_marker_auth(kea_app::shell::token::live_auth(token));
            view.bootstrap_file = bootstrap;
            view.native_insertion = native_insertion;
            view
        });
        view.update(cx, |view, cx| view.save_recovery(cx));
        let label = terminal_title(shell, true);
        self.attach(
            view,
            label.into(),
            TerminalBacking::Process,
            focus,
            window,
            cx,
        );
        self.notice = None;
        self.focus_selected(window, cx);
    }

    /// Read the active tmux tab's pane history off the UI thread.
    fn request_tmux_history(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.tabs.active_id() else {
            return;
        };
        let Some(TerminalBacking::Tmux { session }) = self.tabs.get(id).map(|tab| &tab.backing)
        else {
            return;
        };
        let session = session.clone();
        if self.history_loading.is_some() {
            self.notice = Some("Another tmux history read is still running.".into());
            cx.notify();
            return;
        }
        self.history_loading = Some(id);
        let tx = self.history_tx.clone();
        let title = format!(
            "tmux history · {} on {}",
            session.name(),
            session.host().label()
        );
        std::thread::spawn(move || {
            let text = tmux::capture_history(&session).map_err(|error| format!("{error:#}"));
            let _ = tx.send(TmuxHistoryResult {
                tab: id,
                title,
                text,
            });
        });
        cx.notify();
    }

    fn show_tmux_history(
        &mut self,
        result: TmuxHistoryResult,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.history_loading = None;
        // A result for a tab that is no longer shown is dropped, not misattributed.
        if self.tabs.active_id() != Some(result.tab) {
            self.notice = Some(format!(
                "{} finished after you switched tabs; open it again from that tab.",
                result.title
            ));
            return;
        }
        match result.text {
            Ok(history) => {
                let title = result.title.clone();
                let opened = text_viewer::open(
                    result.title,
                    text_viewer::TextSource::Tmux {
                        truncated: history.truncated,
                    },
                    history.text,
                    window,
                    cx,
                );
                if !opened {
                    self.notice = Some(format!(
                        "{title} is ready, but another dialog is open; close it and read the history again."
                    ));
                }
            }
            Err(error) => self.notice = Some(format!("Could not read tmux history: {error}")),
        }
    }

    fn next_tmux_generation(&mut self) -> u64 {
        self.tmux_generation = self.tmux_generation.saturating_add(1);
        self.tmux_generation
    }

    fn refresh_tmux(&mut self, cx: &mut Context<Self>) {
        if self.tmux_loading {
            return;
        }
        let generation = self.next_tmux_generation();
        let tx = self.tmux_tx.clone();
        let host = self.tmux_host.clone();
        self.tmux_loading = true;
        self.tmux_sessions.clear();
        self.tmux_notice = None;
        std::thread::spawn(move || {
            let sessions = tmux::list_sessions_on(&host).map_err(|error| {
                format!(
                    "Could not list tmux sessions on {}: {error:#}",
                    host.label()
                )
            });
            let _ = tx.send(TmuxUiResult {
                generation,
                notice: None,
                sessions,
            });
        });
        cx.notify();
    }

    fn toggle_tmux_manager(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tmux_open = !self.tmux_open;
        if self.tmux_open {
            if !self.tmux_loading {
                if let Some(TerminalTab {
                    backing: TerminalBacking::Tmux { session },
                    ..
                }) = self.tabs.active()
                {
                    let host = session.host();
                    self.tmux_host = host.clone();
                    // The SSH row must agree with the host shown in the header;
                    // a local tab never keeps a previous host's text around.
                    self.tmux_show_ssh = host.destination().is_some();
                    let destination = host.destination().unwrap_or_default().to_owned();
                    self.tmux_host_input
                        .update(cx, |input, cx| input.set_value(destination, window, cx));
                }
            }
            self.refresh_tmux(cx);
        } else {
            if self.tmux_host_input.focus_handle(cx).is_focused(window) {
                self.focus_selected(window, cx);
            }
            cx.notify();
        }
    }

    fn connect_tmux_ssh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tmux_loading
            || self.tmux_host_input.update(cx, |input, cx| {
                input.marked_text_range(window, cx).is_some()
            })
        {
            return;
        }
        let destination = self.tmux_host_input.read(cx).value();
        match TmuxHost::ssh(destination.trim()) {
            Ok(host) => {
                self.tmux_host = host;
                self.refresh_tmux(cx);
            }
            Err(error) => {
                self.tmux_notice = Some(error.to_string());
                cx.notify();
            }
        }
    }

    fn open_tmux_session(
        &mut self,
        tmux_session: TmuxSession,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.has_active_dialog(cx)
            || self.tmux_loading
            || tmux_session.host() != &self.tmux_host
        {
            return;
        }
        if self.at_terminal_limit(cx) {
            self.tmux_notice = Some(format!(
                "At most {MAX_TERMINALS} terminals can be open. Close one before attaching tmux."
            ));
            cx.notify();
            return;
        }
        let command = match tmux::attach_command(&tmux_session) {
            Ok(command) => command,
            Err(error) => {
                self.tmux_notice = Some(format!("Could not attach tmux: {error:#}"));
                cx.notify();
                return;
            }
        };
        // Spawning only starts the guarded tmux client. Its stale-session
        // branch reports an error and exits; Kea must not infer a successful
        // persistent attach from spawn returning.
        let startup::SpawnedTerminal {
            session,
            shell,
            token,
            bootstrap,
            native_insertion,
        } = match startup::spawn_terminal(command, None, self.settings.powershell_native_insertion)
        {
            Ok(value) => value,
            Err(error) => {
                self.tmux_notice = Some(format!(
                    "Could not attach tmux session {}: {error:#}",
                    tmux_session.name()
                ));
                cx.notify();
                return;
            }
        };

        self.suspend_active(window, cx);
        command_editor::activate_tab_history(self.tabs.next_id().0, cx);
        let document = Document::from_recording(session.recording());
        let focus = InitialFocus::Terminal;
        let view = cx.new(|cx| {
            let mut view = KeaView::new(
                session,
                document,
                shell,
                self.keymap.clone(),
                self.settings.clone(),
                focus,
                None,
                window,
                cx,
            );
            view.set_marker_auth(kea_app::shell::token::live_auth(token));
            view.bootstrap_file = bootstrap;
            view.native_insertion = native_insertion;
            view
        });
        view.update(cx, |view, cx| view.save_recovery(cx));
        let title = if tmux_session.host().destination().is_some() {
            format!(
                "tmux · {} · {}",
                tmux_session.host().label(),
                tmux_session.name()
            )
        } else {
            format!("tmux · {}", tmux_session.name())
        };
        let backing = TerminalBacking::Tmux {
            session: tmux_session.clone(),
        };
        self.attach(view, title, backing, focus, window, cx);
        self.tmux_open = false;
        self.tmux_notice = None;
        self.focus_selected(window, cx);
    }

    fn kill_tmux_session(&mut self, tmux_session: TmuxSession, cx: &mut Context<Self>) {
        if self.tmux_loading || tmux_session.host() != &self.tmux_host {
            return;
        }
        let generation = self.next_tmux_generation();
        let tx = self.tmux_tx.clone();
        let name = tmux_session.name().to_string();
        let host = tmux_session.host().clone();
        self.tmux_loading = true;
        std::thread::spawn(move || {
            let (notice, sessions) = match tmux::kill_session(&tmux_session) {
                Ok(()) => match tmux::list_sessions_on(&host) {
                    Ok(sessions) => (
                        Some(format!("Killed tmux session {name}.")),
                        Ok(sessions),
                    ),
                    Err(error) => (
                        None,
                        Err(format!(
                            "Killed tmux session {name}, but could not refresh the session list: {error:#}"
                        )),
                    ),
                },
                Err(error) => (
                    None,
                    Err(format!("Could not kill tmux session {name}: {error:#}")),
                ),
            };
            let _ = tx.send(TmuxUiResult {
                generation,
                notice,
                sessions,
            });
        });
        cx.notify();
    }

    fn request_kill_tmux(
        &mut self,
        tmux_session: TmuxSession,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.has_active_dialog(cx) {
            return;
        }
        let name = format!("{} on {}", tmux_session.name(), tmux_session.host().label());
        let weak = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _, _| {
            let weak = weak.clone();
            let tmux_session = tmux_session.clone();
            dialog
                .title(format!("Kill tmux session {name}?"))
                .child(
                    "This ends the persistent tmux session for every attached client. Closing a Kea tmux tab only detaches Kea and does not do this.",
                )
                .confirm()
                .on_ok(move |_, _, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.kill_tmux_session(tmux_session.clone(), cx);
                    });
                    true
                })
        });
    }

    fn needs_confirmation(tab: &TerminalTab, cx: &App) -> bool {
        let view = tab.view.read(cx);
        view.session.is_running()
            || view.has_pending_sections(cx)
            || (!view.session.recording().events().is_empty() && !view.session.persistence_active())
    }

    fn close_tab(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
            return;
        }
        let Some(tab) = self.tabs.get(id) else {
            return;
        };
        if !Self::needs_confirmation(tab, cx) {
            self.remove_tab(id, window, cx);
            return;
        }
        let (title, message) = match &tab.backing {
            TerminalBacking::Process => (
                format!("Close {}?", tab.title),
                if tab.view.read(cx).settings.draft_recovery {
                    "Closing ends this terminal's process and discards its unsent draft and its recovery snapshot. Saved recordings remain on disk. Other terminals keep running.".to_string()
                } else {
                    "Closing ends this terminal's process and discards its draft and temporary history. Draft recovery is disabled. Saved recordings remain on disk. Other terminals keep running.".to_string()
                },
            ),
            TerminalBacking::Tmux { session } => {
                let (name, host) = (session.name(), session.host().label());
                (
                    format!("Detach from tmux session {name} on {host}?"),
                    format!(
                        "Closing ends only this Kea tmux client. The persistent tmux session {name} on {host} keeps running and can be attached again from the tmux manager."
                    ),
                )
            }
        };
        let weak = cx.entity().downgrade();
        let restore = weak.clone();
        window.open_dialog(cx, move |dialog, _, _| {
            let weak = weak.clone();
            let restore = restore.clone();
            dialog
                .title(title.clone())
                .child(message.clone())
                .confirm()
                .on_ok(move |_, window, cx| {
                    let _ = weak.update(cx, |this, cx| this.remove_tab(id, window, cx));
                    true
                })
                .on_close(move |_, window, cx| {
                    let restore = restore.clone();
                    window.defer(cx, move |window, cx| {
                        let _ = restore.update(cx, |this, cx| this.focus_selected(window, cx));
                    });
                })
        });
    }

    fn remove_tab(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.tabs.active_id() == Some(id);
        if selected {
            self.suspend_active(window, cx);
        }
        // Drop the view's pump/subscriptions and PTY, not merely its UI element.
        if let Some(tab) = self.tabs.remove(id) {
            command_editor::remove_recovery(tab.view.read(cx).recovery_id, cx);
            command_editor::forget_tab_history(id.0, cx);
            if selected {
                self.focus_selected(window, cx);
            }
            cx.notify();
        }
    }

    fn release_window_drafts(&self, cx: &mut App) {
        for (id, tab) in self.tabs.iter() {
            command_editor::forget_tab_history(id.0, cx);
            command_editor::remove_recovery(tab.view.read(cx).recovery_id, cx);
        }
    }

    pub(super) fn should_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.close_allowed
            || !self
                .tabs
                .iter()
                .any(|(_, tab)| Self::needs_confirmation(tab, cx))
        {
            self.release_window_drafts(cx);
            return true;
        }
        self.request_close_window(window, cx);
        false
    }

    fn request_close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
            return;
        }
        if !self
            .tabs
            .iter()
            .any(|(_, tab)| Self::needs_confirmation(tab, cx))
        {
            self.close_allowed = true;
            self.release_window_drafts(cx);
            window.remove_window();
            return;
        }
        let has_tmux = self
            .tabs
            .iter()
            .any(|(_, tab)| matches!(&tab.backing, TerminalBacking::Tmux { .. }));
        let recovery = self
            .tabs
            .iter()
            .any(|(_, tab)| tab.view.read(cx).settings.draft_recovery);
        let message = if has_tmux {
            if recovery {
                "All Kea terminal client processes will end and unsent drafts/recovery snapshots will be discarded. Attached tmux sessions keep running; kill them explicitly from the tmux manager if that is what you intend."
            } else {
                "All Kea terminal client processes will end and drafts/temporary history will be discarded; draft recovery is disabled. Attached tmux sessions keep running; kill them explicitly from the tmux manager if that is what you intend."
            }
        } else {
            if recovery {
                "All terminal processes will end. Unsent drafts and recovery snapshots will be discarded; saved recordings remain on disk."
            } else {
                "All terminal processes will end. Drafts and temporary session history will be discarded; draft recovery is disabled. Saved recordings remain on disk."
            }
        };
        let weak = cx.entity().downgrade();
        let restore = weak.clone();
        window.open_dialog(cx, move |dialog, _, _| {
            let weak = weak.clone();
            let restore = restore.clone();
            dialog
                .title("Close all terminals in this window?")
                .child(message)
                .confirm()
                .on_ok(move |_, window, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.close_allowed = true;
                        this.release_window_drafts(cx);
                    });
                    window.defer(cx, |window, _| window.remove_window());
                    true
                })
                .on_close(move |_, window, cx| {
                    let restore = restore.clone();
                    window.defer(cx, move |window, cx| {
                        let _ = restore.update(cx, |this, cx| {
                            if !this.close_allowed {
                                this.focus_selected(window, cx);
                            }
                        });
                    });
                })
        });
    }

    fn invoke_action(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
            return;
        }
        match action {
            Action::NewTerminal => self.new_terminal(window, cx),
            Action::CloseTerminal => {
                if let Some(id) = self.tabs.active_id() {
                    self.close_tab(id, window, cx);
                }
            }
            Action::NextTerminal | Action::PreviousTerminal => {
                if let Some(id) = self.tabs.adjacent(action == Action::NextTerminal) {
                    self.activate(id, window, cx);
                }
            }
            Action::MoveTerminalLeft | Action::MoveTerminalRight => {
                self.tabs.move_active(action == Action::MoveTerminalRight);
                self.reveal_active();
                cx.notify();
            }
            Action::Quit => self.request_close_window(window, cx),
            _ => {}
        }
    }
}

impl Render for KeaRoot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_shared_settings(window, cx);
        if self.close_when_empty && self.tabs.is_empty() {
            self.close_when_empty = false;
            window.defer(cx, |window, _| window.remove_window());
        }
        if !window.is_window_active() {
            self.held_keys = None;
        }
        let active = self.tabs.active_id();
        let order: Vec<_> = self.tabs.iter().map(|(id, _)| id).collect();
        if !cx.has_active_drag()
            || !window.is_window_active()
            || self
                .preview
                .as_ref()
                .is_some_and(|p| p.offsets.len() != order.len())
        {
            self.preview = None;
        }
        if let Some(preview) = &mut self.preview {
            preview.animate(&self.scroll, window);
        }
        let mut strip = div()
            .id("terminal-tabs")
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::outside_release))
            .flex()
            .items_center()
            .h(px(34.))
            .min_w_0()
            .flex_1()
            .overflow_x_scroll()
            .track_scroll(&self.scroll)
            .on_drag_move(
                cx.listener(|this, event: &gpui::DragMoveEvent<DraggedTab>, _, cx| {
                    let drag = event.drag(cx);
                    let pointer = event.event.position;
                    if !event.bounds.contains(&pointer) {
                        if this.preview.take().is_some() {
                            cx.notify();
                        }
                        return;
                    }
                    let same_strip = this
                        .tabs
                        .iter()
                        .map(|(id, _)| id)
                        .eq(drag.order.iter().copied());
                    let widths_len = if same_strip {
                        drag.order.len()
                    } else {
                        this.tabs.len()
                    };
                    let Some(widths) = (0..widths_len)
                        .map(|i| {
                            this.scroll
                                .bounds_for_item(i)
                                .map(|b| f32::from(b.size.width))
                        })
                        .collect::<Option<Vec<_>>>()
                    else {
                        return;
                    };
                    let x = f32::from(pointer.x - event.bounds.origin.x - this.scroll.offset().x);
                    let from = if same_strip {
                        let Some(from) = drag.order.iter().position(|id| *id == drag.id) else {
                            return;
                        };
                        from
                    } else {
                        // An external tab has no item in this strip. Treat the
                        // insertion slot as an appendable virtual item.
                        widths.len()
                    };
                    let Some(to) = (if same_strip {
                        kea_app::tabs::drag_slot(&widths, from, x)
                    } else {
                        kea_app::tabs::drag_slot_external(&widths, x)
                    }) else {
                        return;
                    };
                    let preview = this
                        .preview
                        .get_or_insert_with(|| TabPreview::new(from, widths));
                    preview.to = to;
                    cx.notify();
                }),
            )
            .on_drop(cx.listener(|this, drag: &DraggedTab, _window, cx| {
                if let Some(preview) = this.preview.take() {
                    let same_strip = this
                        .tabs
                        .iter()
                        .map(|(id, _)| id)
                        .eq(drag.order.iter().copied());
                    if same_strip && drag.order.get(preview.from) == Some(&drag.id) {
                        this.tabs.reorder(drag.id, drag.order[preview.to]);
                        this.reveal_active();
                    } else if !same_strip && drag.source.entity_id() != cx.entity().entity_id() {
                        this.schedule_receive_from_window(
                            drag.source.clone(),
                            drag.id,
                            preview.to,
                            cx,
                        );
                    }
                    cx.notify();
                }
            }));
        let mut labels = Vec::new();
        for (index, (id, tab)) in self.tabs.iter().enumerate() {
            let view = tab.view.read(cx);
            // Context ids are explicit receiver reports, not guessed host names.
            let context = view.input_context.id();
            let suffix = if !view.session.is_running() {
                " · ended"
            } else if view.session.is_frozen() {
                " · frozen"
            } else if !view.session.input_allowed() {
                " · history"
            } else {
                ""
            };
            // Always numbered: two tabs on one tmux session or one SSH context
            // must stay distinguishable, e.g. as draft move targets.
            let label = if !context.is_empty() && context != "local" {
                format!("{} {} · {context}{suffix}", tab.title, id.0 + 1)
            } else {
                format!("{} {}{suffix}", tab.title, id.0 + 1)
            };
            labels.push((id, label.clone()));
            let drag = DraggedTab {
                order: order.clone(),
                id,
                label: label.clone(),
                source: cx.entity().downgrade(),
            };
            strip = strip.child(
                div().flex_shrink_0().h_full().child(
                    div()
                        .id(("terminal-tab", id.0))
                        .relative()
                        .when_some(self.preview.as_ref(), |tab, p| {
                            tab.left(px(p.offsets[index]))
                                .when(index == p.from, |tab| tab.opacity(0.))
                        })
                        .flex()
                        .items_center()
                        .flex_shrink_0()
                        .h_full()
                        .px_1()
                        .border_b_2()
                        .border_color(if active == Some(id) {
                            cx.theme().primary
                        } else {
                            cx.theme().border
                        })
                        .on_drag(drag, |drag, _, _, cx| {
                            let ghost = cx.new(|_| drag.clone());
                            let _ = drag.source.update(cx, |root, _| {
                                root.dragged_tab = Some(ghost.downgrade());
                            });
                            ghost
                        })
                        .child(
                            Button::new(("activate-terminal", id.0))
                                .label(label)
                                .ghost()
                                .small()
                                .selected(active == Some(id))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.activate(id, window, cx)
                                })),
                        )
                        .child(
                            Button::new(("close-terminal", id.0))
                                .icon(IconName::Close)
                                .tooltip("Close terminal")
                                .ghost()
                                .small()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.close_tab(id, window, cx)
                                })),
                        ),
                ),
            );
        }
        if let Some(tab) = self.tabs.active() {
            // Draft move targets are the other terminal tabs, labelled as in the strip.
            let targets: Vec<_> = labels
                .into_iter()
                .filter(|(id, _)| Some(*id) != active)
                .collect();
            tab.view.update(cx, |view, cx| {
                if view.draft_move_targets != targets {
                    view.draft_move_targets = targets;
                    if view.draft_move_targets.is_empty() {
                        view.composer_workflow.move_open = false;
                    }
                    cx.notify();
                }
            });
        }
        let dialog_layer = Root::render_dialog_layer(window, cx);
        let update_control = update::supported().then(|| {
            let (label, tooltip, disabled, action) = match self.update_action {
                Some(updater::UpdateAction::Checking { .. }) => (
                    "Checking…".to_string(),
                    "Checking GitHub Releases for a newer Kea version".to_string(),
                    true,
                    0_u8,
                ),
                Some(updater::UpdateAction::Downloading) => (
                    "Updating…".to_string(),
                    "Downloading and verifying the Kea update".to_string(),
                    true,
                    0_u8,
                ),
                Some(updater::UpdateAction::Verifying) => (
                    "Verifying…".to_string(),
                    "Verifying the staged Kea update before restart".to_string(),
                    true,
                    0_u8,
                ),
                None if self.update_staged.is_some() => {
                    let staged = self.update_staged.as_ref().expect("checked above");
                    (
                        format!("Restart for v{}", staged.version),
                        format!("Restart Kea and install v{}", staged.version),
                        false,
                        2_u8,
                    )
                }
                None => match &self.update_available {
                    Some(info) => (
                        format!("Update v{}", info.version),
                        format!("Download and verify Kea v{}", info.version),
                        false,
                        1_u8,
                    ),
                    None => (
                        "Updates".to_string(),
                        "Check GitHub Releases for a newer Kea version".to_string(),
                        false,
                        0_u8,
                    ),
                },
            };
            Button::new("updates")
                .label(label)
                .tooltip(tooltip)
                .ghost()
                .small()
                .disabled(disabled)
                .on_click(cx.listener(move |this, _, window, cx| match action {
                    1 => this.begin_update_download(cx),
                    2 => this.request_update_restart(window, cx),
                    _ => this.begin_update_check(true, cx),
                }))
        });
        let body = if let Some(tab) = self.tabs.active() {
            div().flex_1().min_h_0().child(tab.view.clone())
        } else {
            div().flex_1().flex().items_center().justify_center().child(
                "No terminals open. Use + or the New terminal shortcut to open a local shell.",
            )
        };
        let other_windows = self.other_windows(cx.entity().entity_id(), cx);

        let tmux_manager = self.tmux_open.then(|| {
            let mut panel = div()
                .id("tmux-manager")
                // This floating panel covers the live terminal. Keep covered
                // pointer and wheel events in the manager instead of letting
                // them reach the terminal behind it; child buttons still
                // receive their own click events before this boundary.
                .occlude()
                .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                }))
                .on_scroll_wheel(cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                }))
                .absolute()
                .top(px(72.))
                .right(px(8.))
                .w(px(430.))
                .max_h(px(420.))
                .overflow_y_scroll()
                .p_3()
                .rounded_md()
                .border_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().background)
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .font_weight(FontWeight::BOLD)
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(if self.tmux_host.destination().is_some() {
                                    format!("SSH tmux · {}", self.tmux_host.label())
                                } else { "Local tmux sessions".into() }),
                        )
                        .child(Button::new("show-tmux-ssh")
                            .label("SSH…")
                            .tooltip("Manage tmux on an explicit SSH host")
                            .ghost().small()
                            .disabled(self.tmux_loading)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.tmux_show_ssh = true;
                                this.tmux_host_input.update(cx, |input, cx| input.focus(window, cx));
                                cx.notify();
                            })))
                        .child(
                            Button::new("refresh-tmux")
                                .label("Refresh")
                                .ghost()
                                .small()
                                .disabled(self.tmux_loading)
                                .on_click(cx.listener(|this, _, _, cx| this.refresh_tmux(cx))),
                        )
                        .child(
                            Button::new("close-tmux-manager")
                                .icon(IconName::Close)
                                .tooltip("Close tmux manager")
                                .ghost()
                                .small()
                                .on_click(cx.listener(|this, _, window, cx| this.toggle_tmux_manager(window, cx))),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("tmux is the source of truth. Closing a Kea tab detaches only Kea; Kill ends the persistent session for all clients."),
                );

            if self.tmux_show_ssh {
                panel = panel.child(div().flex().items_center().gap_2()
                    .child(div().flex_1().min_w_0().child(Input::new(&self.tmux_host_input).disabled(self.tmux_loading)))
                    .child(Button::new("connect-tmux-ssh").label("Connect").small()
                        .disabled(self.tmux_loading)
                        .on_click(cx.listener(|this, _, window, cx| this.connect_tmux_ssh(window, cx))))
                    .child(Button::new("local-tmux").label("Local").ghost().small()
                        .disabled(self.tmux_loading)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.tmux_host = TmuxHost::default();
                            this.refresh_tmux(cx);
                        }))))
                    .child(div().text_xs().text_color(cx.theme().muted_foreground)
                        .child("Uses your SSH config, keys/agent and known hosts. Connect runs a remote tmux query; no installation or host scanning."));
            }

            if let Some(notice) = &self.tmux_notice {
                panel = panel.child(
                    div()
                        .text_color(cx.theme().danger)
                        .child(notice.clone()),
                );
            }
            if self.tmux_loading {
                panel = panel.child(
                    div()
                        .py_2()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("Refreshing tmux sessions on {}…", self.tmux_host.label())),
                );
            } else if self.tmux_sessions.is_empty() && self.tmux_notice.is_none() {
                panel = panel.child(
                    div()
                        .py_2()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("No tmux sessions are running on {}.", self.tmux_host.label())),
                );
            } else {
                for (index, tmux_session) in self.tmux_sessions.clone().into_iter().enumerate() {
                    let open_session = tmux_session.clone();
                    let kill_session = tmux_session.clone();
                    let window_label = if tmux_session.windows() == 1 {
                        "window"
                    } else {
                        "windows"
                    };
                    let attached_label = if tmux_session.attached_clients() == 1 {
                        "client"
                    } else {
                        "clients"
                    };
                    panel = panel.child(
                        div()
                            .id(("tmux-session", index))
                            .flex()
                            .items_center()
                            .gap_2()
                            .py_2()
                            .px_2()
                            .rounded_md()
                            .border_1()
                            .border_color(cx.theme().border)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .font_weight(FontWeight::BOLD)
                                            .child(tmux_session.name().to_string()),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(format!(
                                                "{} {window_label} · {} attached {attached_label}",
                                                tmux_session.windows(),
                                                tmux_session.attached_clients()
                                            )),
                                    ),
                            )
                            .child(
                                Button::new(("open-tmux-session", index))
                                    .label("Open")
                                    .ghost()
                                    .small()
                                    .disabled(self.tabs.is_full())
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.open_tmux_session(open_session.clone(), window, cx);
                                    })),
                            )
                            .child(
                                Button::new(("kill-tmux-session", index))
                                    .label("Kill")
                                    .ghost()
                                    .small()
                                    .disabled(self.tmux_loading)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.request_kill_tmux(kill_session.clone(), window, cx);
                                    })),
                            ),
                    );
                }
            }
            panel
        });
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .key_context("KeaChrome")
            // A focusable ancestor would blur the composer on a suggestion's
            // mouse-down, dismissing its popup before the click can be accepted.
            // Only the empty workspace needs its own keyboard focus target.
            .when(self.tabs.is_empty(), |root| root.track_focus(&self.focus))
            .on_action(cx.listener(|this, action: &Invoke, window, cx| {
                this.invoke_action(action.action, window, cx)
            }))
            .on_key_up(cx.listener(Self::workflow_key_up))
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                TitleBar::new()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().font_weight(FontWeight::BOLD).child("Kea"))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(concat!("v", env!("CARGO_PKG_VERSION"))),
                             )
                              .children(update_control)
                            .child(
                                Button::new("move-terminal-new-window")
                                    .label("New window")
                                    .ghost()
                                    .small()
                                    .tooltip("Move the active terminal to a new Kea window")
                                    .disabled(self.tabs.active_id().is_none())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.move_to_new_window(window, cx);
                                    })),
                            )
                            .children(other_windows.iter().map(|(target, index)| {
                                let target = target.downgrade();
                                Button::new(("move-terminal-existing-window", *index))
                                    .label(format!("Move to window {index}"))
                                    .ghost()
                                    .small()
                                    .tooltip("Move the active terminal to this Kea window")
                                    .disabled(self.tabs.active_id().is_none())
                                    .on_click(cx.listener(move |this, _, _window, cx| {
                                        if let Some(target) = target.upgrade() {
                                            this.move_to_existing_window(target, cx);
                                        }
                                    }))
                            })),
                    )
                    .on_close_window(
                        cx.listener(|this, _, window, cx| this.request_close_window(window, cx)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(strip)
                    .when(
                        matches!(
                            self.tabs.active().map(|tab| &tab.backing),
                            Some(TerminalBacking::Tmux { .. })
                        ),
                        |bar| {
                            bar.child(
                                Button::new("tmux-history-button")
                                    .label(if self.history_loading == self.tabs.active_id() {
                                        "Reading history…"
                                    } else {
                                        "tmux history"
                                    })
                                    .tooltip(
                                        "Show this tmux pane's history (up to 50,000 lines) to select and copy",
                                    )
                                    .ghost()
                                    .small()
                                    .disabled(self.history_loading.is_some())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.request_tmux_history(cx)
                                    })),
                            )
                        },
                    )
                    .child(
                        Button::new("tmux-manager-button")
                            .label("tmux")
                            .tooltip("Manage tmux sessions (local or over SSH)")
                            .ghost()
                            .small()
                            .selected(self.tmux_open)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_tmux_manager(window, cx)
                            })),
                    )
                    .child(
                        Button::new("new-terminal")
                            .icon(IconName::Plus)
                            .ghost()
                            .small()
                            .tooltip(format!(
                                "New local terminal · {}",
                                self.keymap.label(Action::NewTerminal)
                            ))
                            .disabled(self.tabs.is_full())
                            .on_click(
                                cx.listener(|this, _, window, cx| this.new_terminal(window, cx)),
                            ),
                    ),
            )
            .children(self.update_notice.clone().map(|notice| {
                div()
                    .px_2()
                    .py_1()
                    .text_color(cx.theme().muted_foreground)
                    .child(notice)
            }))
            .children(self.notice.clone().map(|notice| {
                div()
                    .px_2()
                    .py_1()
                    .text_color(cx.theme().danger)
                    .child(notice)
            }))
            .child(body)
            .children(tmux_manager)
            .children(dialog_layer)
    }
}

fn terminal_title(shell: Option<ShellFlavor>, running: bool) -> &'static str {
    match (running, shell) {
        (false, _) => "Recording",
        (true, Some(ShellFlavor::PowerShell)) => "PowerShell",
        (true, Some(ShellFlavor::Posix)) => "Shell",
        (true, None) => "Terminal",
    }
}

#[cfg(test)]
#[path = "../../tests/unit/app/tab_keys.rs"]
mod tests;
