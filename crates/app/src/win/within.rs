//! 時間がかかる呼び出しから, 呼び出し元の待ち時間を切り離す.

use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

// rustyfilesの folder_view.rs より. 時間切れのスレッドは, 呼び出しが返ったら自分で終わる.
pub fn within<T: Send + 'static>(
    limit: Duration,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let started = Instant::now();
    let (send, receive) = mpsc::channel();
    thread::Builder::new().name("tana-within".into()).spawn(move || {
        let _ = send.send(work());
    }).ok()?;
    receive.recv_timeout(limit.saturating_sub(started.elapsed())).ok()
}
