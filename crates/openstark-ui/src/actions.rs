//! 全局动作与快捷键注册。

use gpui::{App, KeyBinding, actions};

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
    ]
);

/// 注册全局快捷键。
///
/// 无上下文限定且后注册，因此优先于编辑器内置的同键绑定。
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-s", SaveFile, None),
        KeyBinding::new("ctrl-w", CloseTab, None),
        KeyBinding::new("ctrl-tab", NextTab, None),
        KeyBinding::new("ctrl-shift-tab", PrevTab, None),
        KeyBinding::new("ctrl-b", ToggleSidebar, None),
        KeyBinding::new("ctrl-shift-p", CommandPalette, None),
        KeyBinding::new("ctrl-p", QuickOpen, None),
        KeyBinding::new("ctrl-,", OpenSettings, None),
        KeyBinding::new("ctrl-shift-k", GitCommitWindow, None),
        KeyBinding::new("ctrl-shift-f", ToggleFocusMode, None),
        KeyBinding::new("ctrl-n", NewFile, None),
        KeyBinding::new("ctrl-o", OpenFolder, None),
        KeyBinding::new("ctrl-shift-backtick", NewTerminal, None),
    ]);
}
