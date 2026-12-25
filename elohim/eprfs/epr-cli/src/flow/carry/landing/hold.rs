//! Holding a stop of this process while a ref move runs.
//!
//! Until a move starts, a signal ends this process at once and nothing has moved. From then on the ref
//! may be at the candidate already, so the process stays until the move has answered and the landing is
//! recorded, and only then ends as one that was stopped. A move that still runs is told to stop at once: it
//! moves nothing when it has not committed yet, and finishes when it has. A `KILL` cannot be held.

use std::future::poll_fn;
use std::io::Write;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{mpsc, Arc};
use std::task::Poll;

use tokio::signal::unix::{signal, SignalKind};

/// The signals a person, a terminal that closes or a supervisor ends a command with.
const HELD: [(&str, u8); 4] = [
    ("SIGHUP", 1),
    ("SIGINT", 2),
    ("SIGQUIT", 3),
    ("SIGTERM", 15),
];
const NOTICE: &str =
    "is held: the ref may be moving. A move that still runs is told to stop. This ends once it has \
    answered and a landing is recorded";

/// From [`Held::start`] on, none of [`HELD`] ends this process any more: the handlers stay for as long as
/// it lives, so whoever starts this ends soon after.
pub(super) struct Held(Arc<AtomicU8>);

impl Held {
    /// Returns once every signal is held, or why one cannot be.
    pub(super) fn start() -> std::io::Result<Self> {
        let first = Arc::new(AtomicU8::new(0));
        let (tell, told) = mpsc::channel();
        let heard = Arc::clone(&first);
        std::thread::Builder::new()
            .name("landing-signals".into())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                match runtime {
                    Ok(runtime) => runtime.block_on(listen(&heard, &tell)),
                    // Nobody waits any more when this cannot be told.
                    Err(error) => drop(tell.send(Err(error))),
                }
            })?;
        told.recv()
            .map_err(|_| std::io::Error::other("the listener for signals ended"))??;
        Ok(Self(first))
    }

    /// The first signal that was held, by its name and number.
    pub(super) fn signal(&self) -> Option<(&'static str, u8)> {
        let first = self.0.load(Ordering::SeqCst);
        HELD.into_iter().find(|(_, number)| *number == first)
    }
}

async fn listen(first: &AtomicU8, tell: &mpsc::Sender<std::io::Result<()>>) {
    let held: std::io::Result<Vec<_>> = HELD
        .into_iter()
        .map(|(_, number)| signal(SignalKind::from_raw(number.into())))
        .collect();
    let mut held = match held {
        Ok(held) => held,
        Err(error) => return drop(tell.send(Err(error))),
    };
    if tell.send(Ok(())).is_err() {
        return;
    }
    loop {
        let (name, number) = poll_fn(|cx| {
            let heard = held.iter_mut().position(|one| one.poll_recv(cx).is_ready());
            heard.map_or(Poll::Pending, |at| Poll::Ready(HELD[at]))
        })
        .await;
        // Only the first counts, and it is set before anything is said: the terminal may be gone.
        let _ = first.compare_exchange(0, number, Ordering::SeqCst, Ordering::SeqCst);
        let _ = writeln!(std::io::stderr(), "epr flow landing: {name} {NOTICE}.");
    }
}
