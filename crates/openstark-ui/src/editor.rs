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

/// 大文件降级阈值：超过该字节数或行数时关闭语法高亮，避免解析阻塞。
pub const DEGRADE_BYTES: usize = 8 * 1024 * 1024;
/// 大文件降级行数阈值。
pub const DEGRADE_LINES: usize = 200_000;

/// 判断是否应按纯文本模式打开（大文件降级高亮）。
pub fn should_degrade_highlight(text: &str) -> bool {
    if text.len() > DEGRADE_BYTES {
        return true;
    }
    // 行数超限时也降级（逐行计数，找到阈值即停）
    text.bytes()
        .filter(|byte| *byte == b'\n')
        .take(DEGRADE_LINES)
        .count()
        >= DEGRADE_LINES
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

    /// 性能预算：10 万行首屏与逐键输入延迟，输出实测值供基准记录。
    #[gpui::test]
    fn performance_budget_measurements(cx: &mut TestAppContext) {
        init_theme(cx);
        let text = synthetic_large_file(100_000);
        let mut state_slot = None;
        let (view, vcx) = cx.add_window_view(|window, cx| {
            let state = cx.new(|cx| {
                EditorState::new(window, cx)
                    .language("plaintext")
                    .default_value(text)
            });
            state_slot = Some(state.clone());
            EditorView::new(state)
        });
        let state = state_slot.unwrap();
        vcx.update(|window, cx| {
            state.update(cx, |state, cx| state.focus(window, cx));
        });

        let start = Instant::now();
        vcx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        let first_frame = start.elapsed();
        assert!(
            first_frame < Duration::from_millis(200),
            "10 万行首屏超过 200ms: {first_frame:?}"
        );

        // 逐键输入 20 个字符，测平均每次按键的帧时间（含重绘）
        vcx.update(|window, cx| {
            state.update(cx, |state, cx| state.focus(window, cx));
            window.refresh();
            window.draw(cx).clear(cx);
        });
        let typing_start = Instant::now();
        vcx.simulate_input("abcdefghijklmnopqrst");
        let typing = typing_start.elapsed();
        let per_key = typing / 20;
        assert!(
            per_key < Duration::from_millis(16),
            "逐键输入延迟超过 16ms 帧预算: {per_key:?}"
        );
        state.read_with(vcx, |state, _| {
            assert!(
                state.value().as_ref().contains("abcdefghijklmnopqrst"),
                "输入未进入缓冲: {}",
                state.value()
            );
        });
        eprintln!(
            "[perf] 100k_lines_first_frame_ms={:.1} typing_per_key_ms={:.2}",
            first_frame.as_secs_f64() * 1000.0,
            per_key.as_secs_f64() * 1000.0
        );
        let _ = view;
    }
}

#[cfg(test)]
mod degrade_tests {
    use super::{DEGRADE_BYTES, should_degrade_highlight};

    #[test]
    fn small_text_keeps_highlight() {
        assert!(!should_degrade_highlight("class A {}\n"));
    }

    #[test]
    fn large_text_degrades() {
        let big = "a".repeat(DEGRADE_BYTES + 1);
        assert!(should_degrade_highlight(&big));
    }
}
