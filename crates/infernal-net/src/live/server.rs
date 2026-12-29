//! The collector's end of the live feed.

use std::{sync::Arc, thread};

use anyhow::{Context, Result};
use tokio::{
    io::AsyncWriteExt,
    net::windows::named_pipe::{NamedPipeServer, ServerOptions},
    sync::broadcast,
};

use super::{Activity, PIPE, VERSION, greeting};

/// How many batches a slow reader may fall behind before it misses some.
const BACKLOG: usize = 256;

/// The feed, for as long as this is kept.
pub struct Feed {
    lines: broadcast::Sender<Arc<str>>,
    /// Ends the pipe's thread when dropped.
    _stop: tokio::sync::oneshot::Sender<()>,
}

impl Feed {
    /// How many readers are connected. Nothing needs adding up while there are none.
    pub fn watchers(&self) -> usize {
        self.lines.receiver_count()
    }

    /// Sends `activity` to every reader connected now.
    pub fn send(&self, activity: &[Activity]) {
        if activity.is_empty() || self.watchers() == 0 {
            return;
        }
        let mut lines = String::new();
        for each in activity {
            lines.push_str(&each.line());
            lines.push('\n');
        }
        // An error only says the last reader just left.
        let _ = self.lines.send(lines.into());
    }
}

/// Opens the feed's pipe, which fails if another collector already serves it.
pub fn serve() -> Result<Feed> {
    serve_pipe(PIPE, VERSION)
}

/// Serves `name` with a feed that says it is of `version`.
pub(super) fn serve_pipe(name: &str, version: u32) -> Result<Feed> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .build()
        .context("starting the live feed")?;
    // Made here, so that a pipe that can't be opened is this call's error.
    let first = {
        let _entered = runtime.enter();
        listen(name, true).with_context(|| format!("opening {name}"))?
    };
    let (lines, _) = broadcast::channel(BACKLOG);
    let (stop, stopped) = tokio::sync::oneshot::channel();
    let name = name.to_owned();
    let sender = lines.clone();
    thread::Builder::new()
        .name(String::from("live feed"))
        .spawn(move || {
            runtime.block_on(async {
                tokio::select! {
                    _ = accept(first, &name, version, &sender) => {}
                    _ = stopped => {}
                }
            });
        })
        .context("starting the live feed's thread")?;
    Ok(Feed { lines, _stop: stop })
}

/// One end of the pipe waiting for a reader. Readers only read, and none come over the
/// network. Windows' own rules for a pipe let everyone on this computer read it.
fn listen(name: &str, first: bool) -> std::io::Result<NamedPipeServer> {
    ServerOptions::new()
        .first_pipe_instance(first)
        .access_inbound(false)
        .access_outbound(true)
        .reject_remote_clients(true)
        .create(name)
}

/// Hands each reader that connects the lines sent from then on.
async fn accept(
    mut waiting: NamedPipeServer,
    name: &str,
    version: u32,
    lines: &broadcast::Sender<Arc<str>>,
) {
    loop {
        if waiting.connect().await.is_err() {
            return;
        }
        // The next end is made before this one is handed over, so the pipe always
        // exists for a reader to find.
        let Ok(next) = listen(name, false) else {
            return;
        };
        let connected = std::mem::replace(&mut waiting, next);
        tokio::task::spawn(write(connected, version, lines.subscribe()));
    }
}

async fn write(mut pipe: NamedPipeServer, version: u32, mut lines: broadcast::Receiver<Arc<str>>) {
    let greeting = format!("{}\n", greeting(version));
    if pipe.write_all(greeting.as_bytes()).await.is_err() {
        return;
    }
    loop {
        match lines.recv().await {
            Ok(batch) => {
                if pipe.write_all(batch.as_bytes()).await.is_err() {
                    return;
                }
            }
            // A reader that fell behind misses what it couldn't keep up with.
            Err(broadcast::error::RecvError::Lagged(_)) => {}
            Err(broadcast::error::RecvError::Closed) => return,
        }
    }
}
