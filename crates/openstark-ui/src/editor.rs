//! 编辑器视图（阶段 0 验证）：
//! - 大文件虚拟化滚动验证（gpui-component 代码编辑器，行级虚拟化）
//! - IME 组合输入验证（`EntityInputHandler` 已由 `EditorState` 实现，
//!   平台 `WM_IME_COMPOSITION` 通过 `replace_and_mark_text_in_range` 进入）

use gpui::prelude::*;
use gpui::{Context, Entity, IntoElement, Render, Window, div};
use gpui_component::input::{Editor, EditorState};

/// 生成指定行数的大文件文本：每行含行号与一段可变长度的内容。
pub fn synthetic_large_file(lines: usize) -> String {
    let mut text = String::with_capacity(lines * 48);
    for i in 0..lines {
        text.push_str(&format!(
            "    // line {i:06} lorem ipsum dolor sit amet consectetur adipiscing elit\n"
        ));
    }
    text
}

/// 编辑器验证视图：包装 gpui-component 的代码编辑器。
pub struct EditorView {
    state: Entity<EditorState>,
}

impl EditorView {
    /// 创建编辑器视图。
    pub fn new(state: Entity<EditorState>) -> Self {
        Self { state }
    }

    /// 编辑器状态句柄（供测试读取内容、可见行范围与滚动偏移）。
    pub fn state(&self) -> &Entity<EditorState> {
        &self.state
    }
}

impl Render for EditorView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        // Input 对多行输入默认 h_auto，需要显式撑满父容器
        div()
            .size_full()
            .child(Editor::new(&self.state).size_full())
    }
}

#[cfg(test)]
mod tests {
    use super::{EditorView, synthetic_large_file};
    use gpui::{AppContext as _, EntityInputHandler as _, TestAppContext};
    use gpui_component::RopeExt as _;
    use gpui_component::input::EditorState;
    use std::time::{Duration, Instant};

    fn init_theme(cx: &mut TestAppContext) {
        cx.update(gpui_component::init);
    }

    /// 100,000 行大文件：首屏绘制在 200ms 内，视口只覆盖少量行。
    #[gpui::test]
    fn large_file_first_frame_is_virtualized(cx: &mut TestAppContext) {
        init_theme(cx);
        let text = synthetic_large_file(100_000);
        assert!(text.len() > 5 * 1024 * 1024, "10 万行应超过 5MB");

        let mut state_slot = None;
        let (view, cx) = cx.add_window_view(|window, cx| {
            let state = cx.new(|cx| {
                EditorState::new(window, cx)
                    .language("plaintext")
                    .default_value(text)
            });
            state_slot = Some(state.clone());
            EditorView::new(state)
        });
        let state = state_slot.unwrap();

        let start = Instant::now();
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        let first_frame = start.elapsed();
        assert!(
            first_frame < Duration::from_millis(200),
            "10 万行首屏绘制超过 200ms: {first_frame:?}"
        );

        state.read_with(cx, |state, _| {
            let visible = state.visible_row_range().expect("editor must lay out");
            assert!(
                visible.len() > 5,
                "编辑区应撑满窗口高度，实际只渲染 {visible:?}"
            );
            assert!(visible.len() < 200, "视口应只渲染少量行，实际 {visible:?}");
            assert_eq!(visible.start, 0);
            assert_eq!(state.text().lines_len(), 100_001);
        });
        let _ = view;
    }

    /// 滚到底部：可见行范围跳到尾部，滚动偏移稳定。
    #[gpui::test]
    fn large_file_scrolls_to_bottom(cx: &mut TestAppContext) {
        init_theme(cx);
        let text = synthetic_large_file(100_000);
        let mut state_slot = None;
        let (_view, cx) = cx.add_window_view(|window, cx| {
            let state = cx.new(|cx| {
                EditorState::new(window, cx)
                    .language("plaintext")
                    .default_value(text)
            });
            state_slot = Some(state.clone());
            EditorView::new(state)
        });
        let state = state_slot.unwrap();
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });

        let line_height = state.read_with(cx, |state, _| state.line_height().unwrap());
        let content_height = state.read_with(cx, |state, _| state.content_height_f64());
        assert!(content_height > 1_000_000., "内容高度应反映 10 万行");

        // 模拟滚到底：直接把滚动偏移设置为负的内容高度（编辑器用负数表示向下滚动）
        cx.update(|window, cx| {
            state.update(cx, |state, cx| {
                state.set_scroll_y_f64(-content_height, cx);
            });
            window.refresh();
            window.draw(cx).clear(cx);
        });

        state.read_with(cx, |state, _| {
            let visible = state.visible_row_range().expect("laid out");
            assert!(visible.end > 99_000, "应滚到文件尾部附近: {visible:?}");
            assert!(visible.start > 98_000, "顶部行应接近尾部: {visible:?}");
        });

        // 再滚回顶部
        cx.update(|window, cx| {
            state.update(cx, |state, cx| {
                state.set_scroll_y_f64(0.0, cx);
            });
            window.refresh();
            window.draw(cx).clear(cx);
        });
        state.read_with(cx, |state, _| {
            let visible = state.visible_row_range().unwrap();
            assert_eq!(visible.start, 0);
        });

        // 滚动一屏（30 行）仍小于一帧预算量级
        let start = Instant::now();
        for _ in 0..30 {
            cx.update(|window, cx| {
                state.update(cx, |state, cx| {
                    state.scroll_by_y_f64(-f64::from(f32::from(line_height)) * 10.0, cx);
                });
                window.refresh();
                window.draw(cx).clear(cx);
            });
        }
        let elapsed = start.elapsed();
        assert!(elapsed < Duration::from_secs(10));
    }

    /// IME 组合输入：预编辑文本通过 marked range 进入，提交后替换为最终文本。
    #[gpui::test]
    fn ime_composition_commits_chinese_text(cx: &mut TestAppContext) {
        init_theme(cx);
        let mut state_slot = None;
        let (_view, cx) = cx.add_window_view(|window, cx| {
            let state = cx.new(|cx| {
                EditorState::new(window, cx)
                    .language("plaintext")
                    .default_value("")
            });
            state_slot = Some(state.clone());
            EditorView::new(state)
        });
        let state = state_slot.unwrap();
        cx.update(|window, cx| {
            state.update(cx, |state, cx| {
                state.focus(window, cx);
            });
            window.refresh();
            window.draw(cx).clear(cx);
        });

        // 模拟微软拼音：n -> ni -> 你，提交后 unmark
        cx.update(|window, cx| {
            state.update(cx, |state, cx| {
                state.replace_and_mark_text_in_range(None, "n", None, window, cx);
                state.replace_and_mark_text_in_range(None, "ni", None, window, cx);
                state.replace_and_mark_text_in_range(None, "你", None, window, cx);
                state.unmark_text(window, cx);
                state.replace_text_in_range(None, "好", window, cx);
            });
        });
        state.read_with(cx, |state, _| {
            assert_eq!(state.value().as_ref(), "你好");
        });

        // 预编辑中途取消：不留下残留文本
        cx.update(|window, cx| {
            state.update(cx, |state, cx| {
                state.replace_and_mark_text_in_range(None, "hao", None, window, cx);
                state.replace_and_mark_text_in_range(None, "", None, window, cx);
                state.unmark_text(window, cx);
            });
        });
        state.read_with(cx, |state, _| {
            assert_eq!(state.value().as_ref(), "你好");
        });
    }

    /// 通过 gpui 的模拟键盘输入走 `EntityInputHandler`，验证 ASCII 进入缓冲。
    #[gpui::test]
    fn simulated_typing_reaches_editor(cx: &mut TestAppContext) {
        init_theme(cx);
        let mut state_slot = None;
        let (_view, vcx) = cx.add_window_view(|window, cx| {
            let state = cx.new(|cx| EditorState::new(window, cx).language("plaintext"));
            state_slot = Some(state.clone());
            EditorView::new(state)
        });
        let state = state_slot.unwrap();
        vcx.update(|window, cx| {
            state.update(cx, |state, cx| state.focus(window, cx));
            window.refresh();
            window.draw(cx).clear(cx);
        });
        vcx.simulate_input("hello");
        state.read_with(vcx, |state, _| {
            assert_eq!(state.value().as_ref(), "hello");
        });
    }
}
