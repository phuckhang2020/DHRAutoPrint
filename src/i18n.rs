//! Ngôn ngữ cho thông báo từ backend (tiếng Việt mặc định, tiếng Anh tuỳ chọn).

use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

#[cfg(test)]
thread_local! {
    /// Cho phép test đổi ngôn ngữ mà không ảnh hưởng các test chạy song song.
    pub static TEST_ENGLISH: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

pub fn set_english(english: bool) {
    ENGLISH.store(english, Ordering::Relaxed);
}

pub fn is_english() -> bool {
    #[cfg(test)]
    if let Some(english) = TEST_ENGLISH.with(|value| value.get()) {
        return english;
    }
    ENGLISH.load(Ordering::Relaxed)
}

/// Mã ngôn ngữ hiện tại cho script Excel.
pub fn code() -> &'static str {
    if is_english() { "en" } else { "vi" }
}

/// `tr!("chuỗi tiếng Việt {x}", "English text {x}", args...)` trả về `String`
/// theo ngôn ngữ hiện tại, với cú pháp như `format!`.
#[macro_export]
macro_rules! tr {
    ($vi:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if $crate::i18n::is_english() {
            format!($en $(, $arg)*)
        } else {
            format!($vi $(, $arg)*)
        }
    };
}
