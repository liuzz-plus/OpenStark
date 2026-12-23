//! 全局动作与快捷键注册。

use gpui::{App, KeyBinding, actions};

use crate::settings::{ShortcutAction, ShortcutSettings};

actions!(
    openstark,
    [
        SaveFile,
        CloseTab,
        NextTab,
        PrevTab,
        ToggleSidebar,
        CommandPalette,
        QuickOpen,
        OpenSettings,
        GitCommitWindow,
        ToggleFocusMode,
        NewFile,
        OpenFolder,
        FindInFiles,
        NewTerminal,
        FindReferences,
        FormatDocument,
        RenameSymbol,
        ToggleSplitEditor,
        ToggleBlame,
    ]
);

/// 注册全局快捷键（使用默认按键串）。
///
/// 无上下文限定且后注册，因此优先于编辑器内置的同键绑定。
pub fn bind_keys(cx: &mut App) {
    bind_with(cx, &ShortcutSettings::default());
}

/// 按设置中的按键串绑定全局快捷键；解析失败的按键回退到默认值。
pub fn bind_with(cx: &mut App, shortcuts: &ShortcutSettings) {
    let defaults = ShortcutSettings::default();
    let mut bindings = Vec::with_capacity(ShortcutAction::ALL.len());

    macro_rules! bind_action {
        ($action:expr, $unit:expr) => {{
            let configured = shortcuts.get($action).trim();
            let fallback = defaults.get($action).trim();
            let keystroke = if configured.is_empty() {
                fallback
            } else {
                configured
            };
            match KeyBinding::load(keystroke, Box::new($unit), None, false, None, cx) {
                Ok(binding) => bindings.push(binding),
                Err(_) => {
                    if let Ok(binding) =
                        KeyBinding::load(fallback, Box::new($unit), None, false, None, cx)
                    {
                        bindings.push(binding);
                    }
                }
            }
        }};
    }

    bind_action!(ShortcutAction::Save, SaveFile);
    bind_action!(ShortcutAction::CloseTab, CloseTab);
    bind_action!(ShortcutAction::NextTab, NextTab);
    bind_action!(ShortcutAction::PrevTab, PrevTab);
    bind_action!(ShortcutAction::ToggleSidebar, ToggleSidebar);
    bind_action!(ShortcutAction::CommandPalette, CommandPalette);
    bind_action!(ShortcutAction::QuickOpen, QuickOpen);
    bind_action!(ShortcutAction::OpenSettings, OpenSettings);
    bind_action!(ShortcutAction::GitCommit, GitCommitWindow);
    bind_action!(ShortcutAction::ToggleFocusMode, ToggleFocusMode);
    bind_action!(ShortcutAction::NewFile, NewFile);
    bind_action!(ShortcutAction::OpenFolder, OpenFolder);
    bind_action!(ShortcutAction::NewTerminal, NewTerminal);
    bind_action!(ShortcutAction::FindReferences, FindReferences);
    bind_action!(ShortcutAction::FormatDocument, FormatDocument);
    bind_action!(ShortcutAction::RenameSymbol, RenameSymbol);

    // 固定快捷键（不进入设置页改键列表）
    for (key, unit) in [
        (
            "ctrl-alt-s",
            Box::new(ToggleSplitEditor) as Box<dyn gpui::Action>,
        ),
        ("ctrl-alt-b", Box::new(ToggleBlame) as Box<dyn gpui::Action>),
    ] {
        if let Ok(binding) = KeyBinding::load(key, unit, None, false, None, cx) {
            bindings.push(binding);
        }
    }

    cx.bind_keys(bindings);
}

/// 运行时应用修改后的快捷键：给每个动作的新按键绑定动作，并对旧按键（默认值与之前配置）绑 NoAction 以禁用。
pub fn rebind_shortcuts(shortcuts: &ShortcutSettings, cx: &mut App) {
    use gpui::NoAction;
    let defaults = ShortcutSettings::default();
    let mut bindings = Vec::new();
    macro_rules! rebind {
        ($action:expr, $unit:expr) => {{
            let new_key = shortcuts.get($action).trim();
            let default_key = defaults.get($action).trim();
            if !new_key.is_empty() {
                if let Ok(binding) =
                    KeyBinding::load(new_key, Box::new($unit), None, false, None, cx)
                {
                    bindings.push(binding);
                }
            }
            if !default_key.is_empty()
                && default_key != new_key
                && let Ok(binding) =
                    KeyBinding::load(default_key, Box::new(NoAction {}), None, false, None, cx)
            {
                bindings.push(binding);
            }
        }};
    }
    rebind!(ShortcutAction::Save, SaveFile);
    rebind!(ShortcutAction::CloseTab, CloseTab);
    rebind!(ShortcutAction::NextTab, NextTab);
    rebind!(ShortcutAction::PrevTab, PrevTab);
    rebind!(ShortcutAction::ToggleSidebar, ToggleSidebar);
    rebind!(ShortcutAction::CommandPalette, CommandPalette);
    rebind!(ShortcutAction::QuickOpen, QuickOpen);
    rebind!(ShortcutAction::OpenSettings, OpenSettings);
    rebind!(ShortcutAction::GitCommit, GitCommitWindow);
    rebind!(ShortcutAction::ToggleFocusMode, ToggleFocusMode);
    rebind!(ShortcutAction::NewFile, NewFile);
    rebind!(ShortcutAction::OpenFolder, OpenFolder);
    rebind!(ShortcutAction::NewTerminal, NewTerminal);
    rebind!(ShortcutAction::FindReferences, FindReferences);
    rebind!(ShortcutAction::FormatDocument, FormatDocument);
    rebind!(ShortcutAction::RenameSymbol, RenameSymbol);
    cx.bind_keys(bindings);
}
