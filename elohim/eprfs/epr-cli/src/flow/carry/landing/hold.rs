//! Holding a stop of this process while a ref move runs.
//!
//! Until a move starts, a signal ends this process at once and nothing has moved. From then on the ref
//! may be at the candidate already, so the process stays until the move has answered and the landing is
//! recorded, and only then ends as one that was stopped. A `KILL` cannot be held.

use std::io::Write;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{mpsc, Arc};

use tokio::signal::unix::{signal, SignalKind};

/// The signals a person, a terminal that closes or a supervisor ends a command with.
const HELD: [(&str, u8); 3] = [("SIGHUP", 1), ("SIGINT", 2), ("SIGTERM", 15)];
const NOTICE: &str =
    "is held: the ref may be moving. This ends once the move has answered and a landing \
    is recorded";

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
    let [hangup, interrupt, terminate] =
        HELD.map(|(_, number)| signal(SignalKind::from_raw(number.into())));
    let (mut hangup, mut interrupt, mut terminate) = match (hangup, interrupt, terminate) {
        (Ok(hangup), Ok(interrupt), Ok(terminate)) => (hangup, interrupt, terminate),
        (Err(error), ..) | (_, Err(error), _) | (.., Err(error)) => {
            return drop(tell.send(Err(error)));
        }
    };
    if tell.send(Ok(())).is_err() {
        return;
    }
    loop {
        let (name, number) = tokio::select! {
            _ = hangup.recv() => HELD[0],
            _ = interrupt.recv() => HELD[1],
            _ = terminate.recv() => HELD[2],
        };
        // Only the first counts, and it is set before anything is said: the terminal may be gone.
        let _ = first.compare_exchange(0, number, Ordering::SeqCst, Ordering::SeqCst);
        let _ = writeln!(std::io::stderr(), "epr flow landing: {name} {NOTICE}.");
    }
}
