//! Log capture for the unit tests that check what the advisor logs.
//!
//! tracing caches, once for the whole process, whether a call site is enabled.
//! A subscriber set with `set_default` covers only its own thread, so a call
//! site that another test reaches first can be cached as disabled, and the
//! capturing test then sees none of its own lines. One global subscriber sees
//! every thread and writes each thread's lines to that thread's buffer.

use std::cell::RefCell;
use std::io;
use std::sync::Once;

thread_local! {
    static LINES: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

struct ThreadLines;

impl io::Write for ThreadLines {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        // A line logged while the thread exits has no buffer left; drop it.
        let _ = LINES.try_with(|lines| lines.borrow_mut().extend_from_slice(buf));
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Starts a capture on this thread and drops what the thread logged before.
pub(super) fn start() {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_ansi(false)
            .with_writer(|| ThreadLines)
            .finish();
        tracing::subscriber::set_global_default(subscriber)
            .expect("the unit tests set no other global subscriber");
    });
    // A call site first reached before the install can still be cached as
    // disabled. This is tracing-core's `rebuild_interest_cache`.
    tracing::callsite::rebuild_interest_cache();
    LINES.with(|lines| lines.borrow_mut().clear());
}

/// The lines this thread logged since `start`.
pub(super) fn take() -> String {
    let bytes = LINES.with(|lines| std::mem::take(&mut *lines.borrow_mut()));
    String::from_utf8(bytes).unwrap_or_default()
}
