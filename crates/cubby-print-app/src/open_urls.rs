use std::ffi::OsString;
use std::future::poll_fn;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};

/// Filters CLI arguments passed to `cubby-print-app` on launch, stripping macOS LaunchServices
/// process serial number arguments (`-psn_*`) and empty strings.
pub fn parse_cli_paths<I>(args: I) -> Vec<PathBuf>
where
    I: IntoIterator<Item = OsString>,
{
    args.into_iter()
        .filter(|arg| {
            if arg.is_empty() {
                return false;
            }
            if let Some(s) = arg.to_str() {
                if s.starts_with("-psn_") {
                    return false;
                }
            }
            true
        })
        .map(PathBuf::from)
        .collect()
}

/// Decodes incoming macOS `application:openURLs:` strings (`file://...`) into local filesystem
/// paths, ignoring non-`file://` URLs, non-local hosts, malformed percent-escapes, and NUL bytes.
pub fn parse_open_urls(urls: &[String]) -> Vec<PathBuf> {
    urls.iter().filter_map(|u| parse_file_url(u)).collect()
}

fn parse_file_url(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    let scheme_len = "file://".len();
    if trimmed
        .as_bytes()
        .get(..scheme_len)
        .is_none_or(|prefix| !prefix.eq_ignore_ascii_case(b"file://"))
    {
        return None;
    }
    let rest = &trimmed[scheme_len..];

    // Strip optional query string or fragment before decoding path bytes.
    let without_query = rest.split_once('?').map(|(head, _)| head).unwrap_or(rest);
    let without_fragment = without_query
        .split_once('#')
        .map(|(head, _)| head)
        .unwrap_or(without_query);

    const LOCALHOST_PREFIX: &[u8] = b"localhost/";
    let encoded_path = if without_fragment.starts_with('/') {
        without_fragment
    } else if without_fragment
        .as_bytes()
        .get(..LOCALHOST_PREFIX.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(LOCALHOST_PREFIX))
        && without_fragment.len() > LOCALHOST_PREFIX.len()
    {
        // Safe to slice at `"localhost".len()` because the ASCII prefix matched byte-for-byte.
        &without_fragment["localhost".len()..]
    } else {
        // Reject remote hosts such as `file://remote-host/etc/passwd`.
        return None;
    };

    let decoded = percent_decode_utf8(encoded_path)?;
    if decoded.is_empty() || decoded.as_bytes().contains(&0) {
        return None;
    }

    Some(PathBuf::from(decoded))
}

fn percent_decode_utf8(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = hex_nibble(bytes[i + 1])?;
            let lo = hex_nibble(bytes[i + 2])?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[derive(Default)]
struct OpenUrlQueueInner {
    pending: Vec<PathBuf>,
    waker: Option<Waker>,
}

/// Zero-dependency async queue bridging `Application::on_open_urls` (which runs on the macOS
/// AppKit delegate without `&mut App`) into the GPUI foreground task loop.
#[derive(Clone, Default)]
pub struct OpenUrlQueue {
    inner: Arc<Mutex<OpenUrlQueueInner>>,
}

impl OpenUrlQueue {
    pub fn new() -> Self {
        Self::default()
    }

    /// Parses and enqueues incoming macOS URLs, waking any waiting consumer immediately.
    pub fn push_urls(&self, urls: &[String]) {
        let paths = parse_open_urls(urls);
        if paths.is_empty() {
            return;
        }
        let waker = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.pending.extend(paths);
            guard.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    /// Drains any paths that arrived during cold launch before the window opened.
    pub fn drain_now(&self) -> Vec<PathBuf> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut guard.pending)
    }

    /// Waits asynchronously until at least one path is available and drains the full batch.
    pub async fn next_batch(&self) -> Vec<PathBuf> {
        let inner = self.inner.clone();
        poll_fn(move |cx| {
            let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
            if !guard.pending.is_empty() {
                return Poll::Ready(std::mem::take(&mut guard.pending));
            }
            guard.waker = Some(cx.waker().clone());
            Poll::Pending
        })
        .await
    }
}

/// Shared window-delivery helper for both `main.rs` and headless GPUI tests: appends `paths` to
/// the currently active `PrintBatchApp` window (activating it) or opens a fresh window via
/// `open_window` if the previous window was closed.
pub fn deliver_open_paths<F>(
    active_window: &std::cell::RefCell<
        Option<(gpui_kit::AnyWindowHandle, gpui_kit::WeakEntity<crate::PrintBatchApp>)>,
    >,
    paths: Vec<PathBuf>,
    cx: &mut gpui_kit::App,
    open_window: F,
) where
    F: FnOnce(
        Vec<PathBuf>,
        &mut gpui_kit::App,
    ) -> (gpui_kit::AnyWindowHandle, gpui_kit::Entity<crate::PrintBatchApp>),
{
    if paths.is_empty() {
        return;
    }

    let current = active_window.borrow().clone();
    if let Some((handle, weak_view)) = current {
        if let Some(view) = weak_view.upgrade() {
            let updated = handle.update(cx, |_, window, cx| {
                view.update(cx, |app, cx| {
                    app.add_paths(&paths, window, cx);
                });
                window.activate_window();
            });
            if updated.is_ok() {
                cx.activate(true);
                return;
            }
        }
    }

    let (handle, view) = open_window(paths, cx);
    *active_window.borrow_mut() = Some((handle, view.downgrade()));
    cx.activate(true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_open_urls_handles_spaces_unicode_localhost_mixed_case_and_rejects_bad_inputs() {
        let urls = vec![
            "file:///Users/teacher/My%20Lesson%20%231.pdf".to_string(),
            "File://LocalHost/Users/teacher/%E5%A4%A9%E6%B0%94.png?foo=bar#baz".to_string(),
            "https://example.com/a.pdf".to_string(),
            "file://other-host/etc/passwd".to_string(),
            // Multibyte UTF-8 host straddling byte offset 10 must not panic.
            "file://myhostab天/a.pdf".to_string(),
            "file://天气天气/a.pdf".to_string(),
            "file:///Users/teacher/bad%00.pdf".to_string(),
            "file:///Users/teacher/truncated%2".to_string(),
            "file:///Users/teacher/invalid%ZZ.pdf".to_string(),
        ];

        let paths = parse_open_urls(&urls);
        assert_eq!(
            paths,
            vec![
                PathBuf::from("/Users/teacher/My Lesson #1.pdf"),
                PathBuf::from("/Users/teacher/天气.png"),
            ]
        );
    }

    #[test]
    fn parse_cli_paths_strips_macos_psn_and_empty_args() {
        let paths = parse_cli_paths([
            OsString::from("-psn_0_987654"),
            OsString::from(""),
            OsString::from("/tmp/a.pdf"),
            OsString::from("/tmp/b.docx"),
        ]);
        assert_eq!(
            paths,
            vec![PathBuf::from("/tmp/a.pdf"), PathBuf::from("/tmp/b.docx")]
        );
    }

    #[test]
    fn open_url_queue_buffers_cold_launch_paths_before_drain() {
        let queue = OpenUrlQueue::new();
        queue.push_urls(&[
            "file:///tmp/first%20file.pdf".to_string(),
            "https://ignored.example/x.pdf".to_string(),
        ]);
        queue.push_urls(&["file:///tmp/second.png".to_string()]);

        assert_eq!(
            queue.drain_now(),
            vec![
                PathBuf::from("/tmp/first file.pdf"),
                PathBuf::from("/tmp/second.png"),
            ]
        );
        assert!(queue.drain_now().is_empty());
    }
}
