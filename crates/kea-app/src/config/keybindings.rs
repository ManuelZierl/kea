//! Configurable semantic actions. Ordinary text input/navigation stay with the editor.
use anyhow::{Context as _, Result};
use gpui::{KeyBinding, Keystroke, NoAction};
use serde::Deserialize;
use std::{
    collections::HashMap,
    env, fs,
    io::Write as _,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Deserialize)]
pub enum Action {
    Copy,
    Cut,
    Paste,
    Undo,
    Redo,
    SelectAll,
    Find,
    CopyDocument,
    FocusEditor,
    Interrupt,
    RunShell,
    SendApplication,
    Newline,
    Complete,
    ReverseSearch,
    ToggleBlocks,
    PreviousEvent,
    NextEvent,
    BackFiveSeconds,
    ForwardFiveSeconds,
    PlayPause,
    GoLive,
    Quit,
    SelectTerminalText,
    NewTerminal,
    CloseTerminal,
    NextTerminal,
    PreviousTerminal,
    MoveTerminalLeft,
    MoveTerminalRight,
    ComposerActions,
    SplitComposer,
    MergeComposer,
    NextComposer,
    PreviousComposer,
    SendSelection,
    UndoComposerLayout,
    RedoComposerLayout,
}

impl Action {
    const ALL: [Self; 38] = [
        Self::Copy,
        Self::Cut,
        Self::Paste,
        Self::Undo,
        Self::Redo,
        Self::SelectAll,
        Self::Find,
        Self::CopyDocument,
        Self::FocusEditor,
        Self::Interrupt,
        Self::RunShell,
        Self::SendApplication,
        Self::Newline,
        Self::Complete,
        Self::ReverseSearch,
        Self::ToggleBlocks,
        Self::PreviousEvent,
        Self::NextEvent,
        Self::BackFiveSeconds,
        Self::ForwardFiveSeconds,
        Self::PlayPause,
        Self::GoLive,
        Self::Quit,
        Self::SelectTerminalText,
        Self::NewTerminal,
        Self::CloseTerminal,
        Self::NextTerminal,
        Self::PreviousTerminal,
        Self::MoveTerminalLeft,
        Self::MoveTerminalRight,
        Self::ComposerActions,
        Self::SplitComposer,
        Self::MergeComposer,
        Self::NextComposer,
        Self::PreviousComposer,
        Self::SendSelection,
        Self::UndoComposerLayout,
        Self::RedoComposerLayout,
    ];

    fn config_name(self) -> &'static str {
        match self {
            Self::Copy => "copy",
            Self::Cut => "cut",
            Self::Paste => "paste",
            Self::Undo => "undo",
            Self::Redo => "redo",
            Self::SelectAll => "select_all",
            Self::Find => "find",
            Self::CopyDocument => "copy_document",
            Self::FocusEditor => "focus_editor",
            Self::Interrupt => "interrupt",
            Self::RunShell => "run_shell",
            Self::SendApplication => "send_application",
            Self::Newline => "newline",
            Self::Complete => "complete",
            Self::ReverseSearch => "reverse_search",
            Self::ToggleBlocks => "toggle_blocks",
            Self::PreviousEvent => "previous_event",
            Self::NextEvent => "next_event",
            Self::BackFiveSeconds => "back_5s",
            Self::ForwardFiveSeconds => "forward_5s",
            Self::PlayPause => "play_pause",
            Self::GoLive => "go_live",
            Self::Quit => "quit",
            Self::SelectTerminalText => "select_terminal_text",
            Self::NewTerminal => "new_terminal",
            Self::CloseTerminal => "close_terminal",
            Self::NextTerminal => "next_terminal",
            Self::PreviousTerminal => "previous_terminal",
            Self::MoveTerminalLeft => "move_terminal_left",
            Self::MoveTerminalRight => "move_terminal_right",
            Self::ComposerActions => "composer_actions",
            Self::SplitComposer => "split_composer",
            Self::MergeComposer => "merge_composer",
            Self::NextComposer => "next_composer",
            Self::PreviousComposer => "previous_composer",
            Self::SendSelection => "send_selection",
            Self::UndoComposerLayout => "undo_composer_layout",
            Self::RedoComposerLayout => "redo_composer_layout",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        let name = name.trim().to_ascii_lowercase().replace('-', "_");
        let canonical = match name.as_str() {
            "execute" | "submit" => "run_shell",
            "send_text" => "send_application",
            "direct" | "toggle_direct" | "toggle_input_target" => "toggle_blocks",
            "previous" => "previous_event",
            "next" => "next_event",
            "back_five_seconds" => "back_5s",
            "forward_five_seconds" => "forward_5s",
            "play" => "play_pause",
            "live" => "go_live",
            other => other,
        };
        Self::ALL
            .into_iter()
            .find(|action| action.config_name() == canonical)
    }

    fn settings_label(self) -> &'static str {
        match self {
            Self::Copy => "Copy selection",
            Self::Cut => "Cut selection",
            Self::Paste => "Paste",
            Self::Undo => "Undo",
            Self::Redo => "Redo",
            Self::SelectAll => "Select all",
            Self::Find => "Find in editor",
            Self::CopyDocument => "Copy history / visible terminal",
            Self::FocusEditor => "Switch terminal ⇄ composer",
            Self::Interrupt => "Interrupt child from composer",
            Self::RunShell => "Submit to terminal",
            Self::SendApplication => "Submit to terminal (legacy alias)",
            Self::Newline => "Insert newline (Enter is editor-native)",
            Self::Complete => "Complete draft",
            Self::ReverseSearch => "Search submitted input",
            Self::ToggleBlocks => "Toggle command blocks",
            Self::PreviousEvent => "Previous history event",
            Self::NextEvent => "Next history event",
            Self::BackFiveSeconds => "Back five seconds",
            Self::ForwardFiveSeconds => "Forward five seconds",
            Self::PlayPause => "Play / pause history",
            Self::GoLive => "Return to live",
            Self::Quit => "Quit Kea",
            Self::SelectTerminalText => "Select terminal text",
            Self::NewTerminal => "New local terminal",
            Self::CloseTerminal => "Close current terminal",
            Self::NextTerminal => "Next terminal",
            Self::PreviousTerminal => "Previous terminal",
            Self::MoveTerminalLeft => "Move terminal left",
            Self::MoveTerminalRight => "Move terminal right",
            Self::ComposerActions => "Composer actions",
            Self::SplitComposer => "Split composer at marker or cursor",
            Self::MergeComposer => "Merge with previous section",
            Self::NextComposer => "Next composer section",
            Self::PreviousComposer => "Previous composer section",
            Self::SendSelection => "Send selected text (preserve section)",
            Self::UndoComposerLayout => "Undo draft tab change (split, merge, close)",
            Self::RedoComposerLayout => "Redo draft tab change",
        }
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct Shortcut {
    key: String,
    shift: bool,
    alt: bool,
    control: bool,
    platform: bool,
}

impl Shortcut {
    fn parse(value: &str) -> Result<Self> {
        let text = value.trim().to_ascii_lowercase();
        let key = Keystroke::parse(&text)
            .map_err(|error| anyhow::anyhow!("invalid shortcut `{text}`: {error}"))?;
        Ok(Self::from_keystroke(&key))
    }
    fn from_keystroke(key: &Keystroke) -> Self {
        Self {
            key: if key.key == "return" {
                "enter".into()
            } else {
                key.key.to_ascii_lowercase()
            },
            shift: key.modifiers.shift,
            alt: key.modifiers.alt,
            control: key.modifiers.control,
            platform: key.modifiers.platform,
        }
    }
    fn specification(&self) -> String {
        let mut parts = Vec::new();
        if self.platform {
            parts.push("cmd");
        }
        if self.control {
            parts.push("ctrl");
        }
        if self.alt {
            parts.push("alt");
        }
        if self.shift {
            parts.push("shift");
        }
        parts.push(&self.key);
        parts.join("-")
    }
    fn display(&self) -> String {
        self.specification()
            .split('-')
            .map(|part| match part {
                "cmd" => "Cmd".into(),
                "ctrl" => "Ctrl".into(),
                "alt" => "Alt".into(),
                "shift" => "Shift".into(),
                "enter" => "Enter".into(),
                "space" => "Space".into(),
                other => other.to_ascii_uppercase(),
            })
            .collect::<Vec<String>>()
            .join("+")
    }
}

#[derive(Clone, Copy)]
enum Platform {
    Mac,
    Other,
}
impl Platform {
    fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::Mac
        } else {
            Self::Other
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keymap {
    bindings: HashMap<Action, Vec<Shortcut>>,
    previous_draft: Vec<Shortcut>,
    next_draft: Vec<Shortcut>,
    focus_terminal: Vec<Shortcut>,
}

impl Keymap {
    /// Normalize a captured physical shortcut using the same parser as config.
    pub fn captured_shortcut(key: &Keystroke) -> Result<String> {
        let text = Shortcut::from_keystroke(key).specification();
        Shortcut::parse(&text).map(|shortcut| shortcut.specification())
    }

    pub fn path() -> Option<PathBuf> {
        config_path()
    }

    pub fn parse(text: &str) -> Result<Self> {
        Self::parse_overrides(Platform::current(), text)
    }

    /// Complete, stable settings rows, including composer-only bindings.
    pub fn settings_entries(&self) -> Vec<(&'static str, &'static str, String)> {
        let format = |shortcuts: &[Shortcut]| {
            if shortcuts.is_empty() {
                "none".to_string()
            } else {
                shortcuts
                    .iter()
                    .map(Shortcut::specification)
                    .collect::<Vec<_>>()
                    .join(", ")
            }
        };
        let mut entries = vec![
            (
                "focus_editor",
                Action::FocusEditor.settings_label(),
                format(&self.bindings[&Action::FocusEditor]),
            ),
            (
                "focus_terminal",
                "Focus terminal (from composer only)",
                format(&self.focus_terminal),
            ),
            (
                "previous_draft",
                "Previous submitted draft",
                format(&self.previous_draft),
            ),
            (
                "next_draft",
                "Next draft / restore scratch",
                format(&self.next_draft),
            ),
        ];
        entries.extend(
            Action::ALL
                .into_iter()
                .filter(|a| *a != Action::FocusEditor)
                .map(|action| {
                    (
                        action.config_name(),
                        action.settings_label(),
                        format(&self.bindings[&action]),
                    )
                }),
        );
        entries
    }

    pub fn to_config(&self) -> String {
        let mut text = String::from("# Kea keybindings. Restart Kea to activate changes.\n");
        for (name, _, shortcuts) in self.settings_entries() {
            text.push_str(&format!("{name} = {shortcuts}\n"));
        }
        text
    }

    /// Atomically replace a complete validated snapshot; a failed write preserves
    /// the previous file. Installing bindings remains a startup operation.
    pub fn save_to(&self, path: &Path) -> Result<()> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", parent.display()))?;
        let mut temporary = tempfile::Builder::new()
            .prefix(".keybindings-")
            .tempfile_in(parent)?;
        temporary
            .write_all(self.to_config().as_bytes())
            .context("cannot write keybindings")?;
        temporary
            .as_file()
            .sync_all()
            .context("cannot flush keybindings")?;
        temporary
            .persist(path)
            .map_err(|error| error.error)
            .with_context(|| format!("cannot replace {}", path.display()))?;
        Ok(())
    }

    pub fn load() -> (Self, Option<String>) {
        let Some(path) = config_path() else {
            return (Self::defaults_for(Platform::current()), None);
        };
        match fs::read_to_string(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                // Manual acceptance A3: users had to hand-create the config
                // directory and file before they could remap anything. Leave a
                // commented starting point behind instead. Never overwrite.
                if let Err(error) = ensure_default_file(&path, DEFAULT_KEYBINDINGS_CONF) {
                    return (
                        Self::defaults_for(Platform::current()),
                        Some(format!(
                            "Keybindings {} unavailable: {error}. Using OS/editor defaults.",
                            path.display()
                        )),
                    );
                }
                (Self::defaults_for(Platform::current()), None)
            }
            result => match result
                .map_err(anyhow::Error::from)
                .and_then(|text| Self::parse_overrides(Platform::current(), &text))
            {
                Ok(keymap) => (keymap, None),
                Err(error) => (
                    Self::defaults_for(Platform::current()),
                    Some(format!(
                        "Keybindings {} ignored: {error}. Using OS/editor defaults.",
                        path.display()
                    )),
                ),
            },
        }
    }

    fn defaults_for(platform: Platform) -> Self {
        let modifier = if matches!(platform, Platform::Mac) {
            "cmd"
        } else {
            "ctrl"
        };
        let mut bindings = HashMap::new();
        for (action, key) in [
            (Action::Copy, "c"),
            (Action::Cut, "x"),
            (Action::Paste, "v"),
            (Action::Undo, "z"),
            (Action::Redo, "shift-z"),
            (Action::SelectAll, "a"),
            (Action::Find, "f"),
            (Action::FocusEditor, "l"),
        ] {
            bindings.insert(
                action,
                vec![Shortcut::parse(&format!("{modifier}-{key}")).unwrap()],
            );
        }
        if matches!(platform, Platform::Other) {
            bindings
                .get_mut(&Action::Redo)
                .unwrap()
                .push(Shortcut::parse("ctrl-y").unwrap());
        }
        // Clipboard paste via Ctrl+Shift+V works in the composer and, through
        // the terminal key handler, as explicit terminal paste. Plain Ctrl+V
        // stays ordinary child input while the live terminal owns the keyboard.
        bindings
            .get_mut(&Action::Paste)
            .unwrap()
            .push(Shortcut::parse("ctrl-shift-v").unwrap());
        for (action, key) in [
            (Action::CopyDocument, "f10"),
            (Action::RunShell, "ctrl-enter"),
            (Action::SendApplication, "ctrl-shift-enter"),
            (Action::Complete, "tab"),
            (Action::ReverseSearch, "ctrl-r"),
            (Action::ToggleBlocks, "ctrl-shift-space"),
            (Action::PreviousEvent, "f6"),
            (Action::NextEvent, "f7"),
            (Action::BackFiveSeconds, "shift-f6"),
            (Action::ForwardFiveSeconds, "shift-f7"),
            (Action::PlayPause, "f8"),
            (Action::GoLive, "f9"),
            (
                Action::Interrupt,
                if matches!(platform, Platform::Mac) {
                    "ctrl-c"
                } else {
                    "ctrl-shift-c"
                },
            ),
            (
                Action::Quit,
                if matches!(platform, Platform::Mac) {
                    "cmd-q"
                } else {
                    "ctrl-shift-q"
                },
            ),
            (Action::SelectTerminalText, "f4"),
            (Action::NewTerminal, "ctrl-shift-t"),
            (Action::CloseTerminal, "ctrl-shift-w"),
            (Action::NextTerminal, "ctrl-tab"),
            (Action::PreviousTerminal, "ctrl-shift-tab"),
            (Action::MoveTerminalLeft, "ctrl-shift-pageup"),
            (Action::MoveTerminalRight, "ctrl-shift-pagedown"),
            (Action::ComposerActions, "ctrl-."),
            (Action::SplitComposer, "ctrl-shift-s"),
            (Action::NextComposer, "alt-pagedown"),
            (Action::PreviousComposer, "alt-pageup"),
        ] {
            bindings.insert(action, vec![Shortcut::parse(key).unwrap()]);
        }
        bindings.insert(Action::Newline, Vec::new());
        for action in [
            Action::MergeComposer,
            Action::SendSelection,
            Action::UndoComposerLayout,
            Action::RedoComposerLayout,
        ] {
            bindings.insert(action, Vec::new());
        }
        Self {
            bindings,
            previous_draft: vec![Shortcut::parse("ctrl-up").unwrap()],
            next_draft: vec![Shortcut::parse("ctrl-down").unwrap()],
            focus_terminal: vec![Shortcut::parse(&format!("{modifier}-shift-l")).unwrap()],
        }
    }

    fn parse_overrides(platform: Platform, text: &str) -> Result<Self> {
        let mut keymap = Self::defaults_for(platform);
        for (number, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or_default().trim();
            if line.is_empty() {
                continue;
            }
            let (name, value) = line
                .split_once('=')
                .with_context(|| format!("line {} needs action = shortcut", number + 1))?;
            let values = if value.trim().eq_ignore_ascii_case("none") {
                vec![]
            } else {
                value
                    .split(',')
                    .map(Shortcut::parse)
                    .collect::<Result<Vec<_>>>()?
            };
            match name.trim().to_ascii_lowercase().replace('-', "_").as_str() {
                "previous_draft" => keymap.previous_draft = values,
                "next_draft" => keymap.next_draft = values,
                "focus_terminal" => keymap.focus_terminal = values,
                _ => {
                    let action = Action::parse(name)
                        .with_context(|| format!("unknown action `{}`", name.trim()))?;
                    keymap.bindings.insert(action, values);
                }
            }
        }

        let mut seen: HashMap<Shortcut, String> = HashMap::new();
        for action in Action::ALL {
            for shortcut in &keymap.bindings[&action] {
                if let Some(previous) = seen.insert(shortcut.clone(), action.config_name().into()) {
                    anyhow::bail!(
                        "{} is assigned to both {} and {}",
                        shortcut.display(),
                        previous,
                        action.config_name()
                    );
                }
            }
        }
        for (name, shortcuts) in [
            ("previous_draft", &keymap.previous_draft),
            ("next_draft", &keymap.next_draft),
            ("focus_terminal", &keymap.focus_terminal),
        ] {
            for shortcut in shortcuts {
                // `focus_terminal` acts only while the composer owns focus, while
                // `focus_editor` is the terminal escape that now toggles back from
                // the composer. Sharing one chord (e.g. Ctrl+L both ways) is an
                // intentional single switch key across disjoint focus contexts,
                // not an ambiguous double binding.
                if name == "focus_terminal"
                    && keymap.bindings[&Action::FocusEditor].contains(shortcut)
                {
                    continue;
                }
                if let Some(previous) = seen.insert(shortcut.clone(), name.into()) {
                    anyhow::bail!(
                        "{} is assigned to both {} and {}",
                        shortcut.display(),
                        previous,
                        name
                    );
                }
            }
        }
        Ok(keymap)
    }

    pub fn action_for(&self, key: &Keystroke) -> Option<Action> {
        let shortcut = Shortcut::from_keystroke(key);
        Action::ALL
            .into_iter()
            .find(|action| self.bindings[action].contains(&shortcut))
    }
    pub fn label(&self, action: Action) -> String {
        self.bindings
            .get(&action)
            .and_then(|v| v.first())
            .map_or_else(|| "unbound".into(), Shortcut::display)
    }
    pub fn label_or(&self, action: Action, fallback: &str) -> String {
        self.bindings
            .get(&action)
            .and_then(|v| v.first())
            .map_or_else(|| fallback.into(), Shortcut::display)
    }

    pub fn install(&self, cx: &mut gpui::App) {
        cx.bind_keys(self.gpui_bindings());
        let previous = self.previous_draft.clone();
        let next = self.next_draft.clone();
        let subscription = cx.intercept_keystrokes(move |event, window, cx| {
            if event.keystroke.key == "escape" && cx.stop_active_drag(window) {
                cx.stop_propagation();
                return;
            }
            let shortcut = Shortcut::from_keystroke(&event.keystroke);
            let direction = if previous.contains(&shortcut) {
                Some(crate::editor::command::HistoryDirection::Previous)
            } else if next.contains(&shortcut) {
                Some(crate::editor::command::HistoryDirection::Next)
            } else {
                None
            };
            if direction.is_some_and(|direction| {
                crate::editor::command::navigate_submitted_drafts(direction, window, cx)
            }) {
                cx.stop_propagation();
            }
        });
        crate::editor::command::retain_history_interceptor(subscription, cx);
    }

    /// The child owns ordinary terminal input, but `focus_editor` is Kea's explicit
    /// configurable host escape and single switch key: from the live terminal it
    /// focuses the composer, and from the composer the same chord returns to the
    /// terminal. Without it, submitting a draft strands a keyboard-only user in
    /// the terminal. It is the only Kea accelerator reserved while the terminal
    /// owns input; the reverse `focus_terminal` shortcut acts only from composer
    /// focus and never steals child keys. Users whose child needs Ctrl/Cmd+L can
    /// remap or unbind it.
    pub fn gpui_bindings(&self) -> Vec<KeyBinding> {
        let defaults = Self::defaults_for(Platform::current());
        let mut result = vec![
            KeyBinding::new("tab", NoAction, Some("KeaTerminal")),
            KeyBinding::new("shift-tab", NoAction, Some("KeaTerminal")),
        ];
        for action in [
            Action::Copy,
            Action::Cut,
            Action::Paste,
            Action::Undo,
            Action::Redo,
            Action::SelectAll,
            Action::Find,
        ] {
            for shortcut in &defaults.bindings[&action] {
                result.push(KeyBinding::new(
                    &shortcut.specification(),
                    NoAction,
                    Some("Kea > Input"),
                ));
            }
        }
        // Install masks before active bindings: the configured focus escape must
        // win even when it reuses a default shortcut belonging to another action.
        for keymap in [&defaults, self] {
            for (action, shortcuts) in &keymap.bindings {
                if *action == Action::FocusEditor {
                    continue;
                }
                for shortcut in shortcuts {
                    result.push(KeyBinding::new(
                        &shortcut.specification(),
                        NoAction,
                        Some("KeaTerminal"),
                    ));
                }
            }
        }
        for action in Action::ALL {
            let contexts: &[&str] = match action {
                Action::RunShell | Action::SendApplication | Action::Newline | Action::Complete => {
                    &["KeaCommand > Input"]
                }
                Action::ComposerActions
                | Action::SplitComposer
                | Action::MergeComposer
                | Action::NextComposer
                | Action::PreviousComposer
                | Action::SendSelection
                | Action::UndoComposerLayout
                | Action::RedoComposerLayout => &["KeaCommand > Input"],
                Action::FocusEditor => &["Kea > Input", "KeaChrome", "KeaTerminal"],
                Action::SelectTerminalText => &["Kea > Input", "KeaChrome"],
                Action::NewTerminal
                | Action::CloseTerminal
                | Action::NextTerminal
                | Action::PreviousTerminal
                | Action::MoveTerminalLeft
                | Action::MoveTerminalRight => &["KeaCommand > Input", "KeaChrome"],
                Action::ReverseSearch => &[
                    "KeaCommand > Input",
                    "KeaReverseSearch",
                    "KeaReverseSearch > Input",
                ],
                _ => &["Kea > Input", "KeaChrome"],
            };
            for shortcut in &self.bindings[&action] {
                for context in contexts {
                    result.push(KeyBinding::new(
                        &shortcut.specification(),
                        Invoke { action },
                        Some(context),
                    ));
                }
            }
        }
        // In composer focus the switch action always targets the owned terminal.
        // The explicit one-way alternative is not an accelerator in child focus.
        for shortcut in &self.focus_terminal {
            result.push(KeyBinding::new(
                &shortcut.specification(),
                Invoke {
                    action: Action::FocusEditor,
                },
                Some("KeaCommand > Input"),
            ));
        }
        result
    }
}

#[derive(gpui::Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace=kea,no_json)]
pub struct Invoke {
    pub action: Action,
}

pub(crate) fn config_path() -> Option<PathBuf> {
    if let Some(path) = env::var_os("KEA_KEYBINDINGS") {
        return Some(path.into());
    }
    if cfg!(target_os = "windows") {
        return env::var_os("APPDATA")
            .map(PathBuf::from)
            .map(|p| p.join("Kea/keybindings.conf"));
    }
    if cfg!(target_os = "macos") {
        return env::var_os("HOME")
            .map(PathBuf::from)
            .map(|p| p.join("Library/Application Support/Kea/keybindings.conf"));
    }
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .map(|p| p.join(".config"))
        })
        .map(|p| p.join("kea/keybindings.conf"))
}

/// Commented starting point written next to `settings.conf` when neither file
/// exists yet. Every line is a comment, so a fresh file behaves exactly like
/// built-in defaults; uncomment a line to override it. Restart Kea after
/// editing for now.
const DEFAULT_KEYBINDINGS_CONF: &str = r#"# Kea keybindings: one `action = shortcut, ...` per line, `#` starts a comment.
# Shortcuts look like ctrl-l, ctrl-shift-enter, alt-up or f10. `none` unbinds.
# Unknown actions or ambiguous shortcuts fall back to defaults with a warning.
# focus_editor = ctrl-l
#   Single switch key: terminal -> composer, and composer -> terminal.
# focus_terminal = ctrl-shift-l
#   Explicit composer -> terminal alternative; never reserved while a TUI owns input.
# run_shell = ctrl-enter
# send_application = ctrl-shift-enter
# previous_draft = ctrl-up
# next_draft = ctrl-down
# reverse_search = ctrl-r
# composer_actions = ctrl-.
# split_composer = ctrl-shift-s
# next_composer = alt-pagedown
# previous_composer = alt-pageup
# merge_composer = none
# send_selection = none
# undo_composer_layout = none
# redo_composer_layout = none
# copy_document = f10
# select_terminal_text = f4
# new_terminal = ctrl-shift-t
# close_terminal = ctrl-shift-w
# next_terminal = ctrl-tab
# previous_terminal = ctrl-shift-tab
# move_terminal_left = ctrl-shift-pageup
# move_terminal_right = ctrl-shift-pagedown
"#;

/// Starting point for `settings.conf`, kept next to the keybindings file.
pub(crate) const DEFAULT_SETTINGS_CONF: &str = r#"# Kea settings: one `key = value` per line, `#` starts a comment.
# post_submit_focus = editor
# theme = system
# soft_wrap = true
# show_blocks = false
# persist_history = false
#   Keep submitted drafts across restarts. The history file is plaintext and
#   owner-only on Unix. Submissions can contain secrets; persistence is opt-in.
# history_persistence = false
#   Separate Ctrl-R search history persistence; takes effect on next launch.
#   Explicit named memories persist independently of this setting.
# draft_recovery = false
#   Autosave unsent drafts for crash/restart recovery. Plaintext and opt-in.
# shift_mouse_selects_locally = true
#   Shift owns local selection gestures while the child reports mouse input.
#   Set false to forward them; the Select text button remains available.
# animate_logo = true
#   Set false to keep the decorative composer bird still while typing.
# confirm_ctrl_c = false
# composer_suggestions = true
# composer_action_prefix = ::
# check_for_updates = true
#   On supported Windows builds, check GitHub Releases once at startup.
#   Set false to keep startup fully offline; manual checks remain available.
# powershell_native_insertion = false
#   Opt in to the scoped PSReadLine multiline insertion adapter. It requires
#   a matching request/acknowledgement; failures keep the composer draft.
"#;

/// Create the config directory and write a default file when nothing exists
/// yet. Returns `true` when the file was created. Existing files are never
/// touched; any other failure is reported so callers can fall back visibly.
pub(crate) fn ensure_default_file(path: &std::path::Path, template: &str) -> std::io::Result<bool> {
    if path.exists() {
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // `create_new` keeps this a no-op when another Kea instance wins the race.
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(mut file) => {
            use std::io::Write as _;
            file.write_all(template.as_bytes())?;
            Ok(true)
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
#[path = "../../tests/unit/config/keybindings.rs"]
mod tests;
