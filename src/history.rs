//! 应用级撤销时钟。
//!
//! 钢琴卷帘的音符历史与工程快照历史共享同一个单调序号，用于在统一的撤销栈里排序。
//! 序号通过内部可变性分配，调用方只需持有 `Rc<HistoryClock>` 即可共享。

use std::cell::Cell;

/// 单调递增的撤销序号源，并携带“编辑器刚写入”的一次性标记。
#[derive(Debug)]
pub struct HistoryClock {
    next: Cell<u64>,
    editor_write: Cell<bool>,
}

impl HistoryClock {
    /// 创建时钟；首次 `next()` 返回 1。
    pub fn new() -> Self {
        Self {
            next: Cell::new(0),
            editor_write: Cell::new(false),
        }
    }

    /// 返回严格递增的序号，从 1 开始，永不返回 0。
    pub fn next(&self) -> u64 {
        let value = self.next.get().saturating_add(1);
        self.next.set(value);
        value
    }

    /// 标记编辑器刚写入过；标记粘滞，直到被 `take_editor_write` 取走。
    pub fn mark_editor_write(&self) {
        self.editor_write.set(true);
    }

    /// 取走编辑器写入标记；无标记时返回 false。
    pub fn take_editor_write(&self) -> bool {
        self.editor_write.replace(false)
    }
}

impl Default for HistoryClock {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::HistoryClock;

    #[test]
    fn history_clock_next_is_monotonic_and_skips_zero() {
        let clock = HistoryClock::new();
        let first = clock.next();
        assert!(first >= 1, "首次序号必须 >= 1，实际 {first}");
        let mut prev = first;
        for _ in 0..16 {
            let value = clock.next();
            assert!(value > prev, "序号必须严格递增：{prev} -> {value}");
            prev = value;
        }
    }

    #[test]
    fn history_clock_editor_write_flag_is_sticky_until_taken() {
        let clock = HistoryClock::new();
        assert!(!clock.take_editor_write(), "初始取标记应为 false");
        clock.mark_editor_write();
        assert!(clock.take_editor_write(), "标记后第一次取应为 true");
        assert!(!clock.take_editor_write(), "取走后再次取应为 false");
    }
}
