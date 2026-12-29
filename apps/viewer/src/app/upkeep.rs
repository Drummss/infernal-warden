//! What keeps the app going between looks at the history: recording without installing,
//! later versions, what is remembered between runs, and starting at sign-in.

#[cfg(test)]
mod tests;

use std::{rc::Rc, sync::Arc, time::Duration};

use gpui_kit::{App, Context, Task};

use super::Viewer;
use crate::{prefs::Prefs, recording::Recorder, startup::Startup, updates::Updates};

/// How often a later version is looked for, when the person has allowed it.
const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// How long a collector started here has to begin recording before it is said to have
/// failed.
pub(super) const RECORDING_PATIENCE: Duration = Duration::from_secs(8);

/// Starts the app again.
pub type Restart = Rc<dyn Fn(&mut App)>;

/// What is known of later versions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Update {
    /// Nobody has looked.
    Unknown,
    Checking,
    /// This copy is the latest.
    Current,
    /// The later version there is.
    Available(String),
    /// That version is being downloaded and put in place.
    Installing(String),
    /// Why looking or installing failed.
    Failed(String),
}

impl Viewer {
    /// Remembers `prefs` between runs, and welcomes a first run.
    pub fn remembering(mut self, prefs: Prefs) -> Self {
        self.prefs = Some(prefs);
        self
    }

    /// Offers to record through `recorder` while the collector isn't installed.
    pub fn recording(mut self, recorder: Arc<dyn Recorder>) -> Self {
        self.recorder = Some(recorder);
        self
    }

    /// Offers later versions from `updates`, and looks for one now and each day if the
    /// person has allowed that.
    pub fn updating(mut self, updates: Arc<dyn Updates>, cx: &mut Context<Self>) -> Self {
        self.updates = Some(updates);
        self.watch_updates = Some(Self::watch_updates(cx));
        self
    }

    /// Has `restart` start the app again once a later version is in place.
    pub fn restarting(mut self, restart: Restart) -> Self {
        self.restart = Some(restart);
        self
    }

    /// Offers to start at sign-in through `startup`, and shows whether it does.
    pub fn starting(mut self, startup: Arc<dyn Startup>, cx: &mut Context<Self>) -> Self {
        self.startup = Some(startup);
        self.read_startup(None, cx);
        self
    }

    /// Whether this is a first run with nothing installed and nothing recording, which
    /// is met with a welcome instead of empty pages.
    pub(super) fn welcoming(&self) -> bool {
        let fresh = self.prefs.as_ref().is_some_and(|prefs| !prefs.welcomed);
        let bare = matches!(
            &self.components,
            Some(Ok(components)) if components.collector.is_none() && components.viewer.is_none()
        );
        fresh && bare && !self.live_connected
    }

    /// Notes that the welcome has been answered.
    pub(super) fn welcomed(&mut self, cx: &mut Context<Self>) {
        if let Some(prefs) = &mut self.prefs {
            prefs.welcomed = true;
            prefs.save();
        }
        cx.notify();
    }

    /// Whether a later version is looked for without being asked.
    pub(super) fn checks_updates(&self) -> bool {
        self.prefs
            .as_ref()
            .is_some_and(|prefs| prefs.checks_updates)
    }

    /// Allows or stops looking for a later version unasked. Allowed, it looks at once.
    pub(super) fn set_checks_updates(&mut self, allowed: bool, cx: &mut Context<Self>) {
        let Some(prefs) = &mut self.prefs else {
            return;
        };
        prefs.checks_updates = allowed;
        prefs.save();
        if self.updates.is_some() {
            self.watch_updates = Some(Self::watch_updates(cx));
        }
        cx.notify();
    }

    fn watch_updates(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                let looked = this.update(cx, |this, cx| {
                    if this.checks_updates() {
                        this.check_updates(cx);
                    }
                });
                if looked.is_err() {
                    break;
                }
                cx.background_executor().timer(CHECK_EVERY).await;
            }
        })
    }

    /// Looks for a later version, unless that or an install is under way.
    pub(super) fn check_updates(&mut self, cx: &mut Context<Self>) {
        let Some(updates) = self.updates.clone() else {
            return;
        };
        if self.update_task.is_some() {
            return;
        }
        self.update = Update::Checking;
        self.update_task = Some(cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { updates.check() })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.update_task = None;
                this.update = match found {
                    Ok(Some(version)) => Update::Available(version),
                    Ok(None) => Update::Current,
                    Err(error) => Update::Failed(format!("{error:#}")),
                };
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Downloads the later version found and puts it in place, then starts the app
    /// again.
    pub(super) fn install_update(&mut self, cx: &mut Context<Self>) {
        let (Some(updates), Update::Available(version)) = (self.updates.clone(), &self.update)
        else {
            return;
        };
        if self.update_task.is_some() {
            return;
        }
        self.update = Update::Installing(version.clone());
        self.update_task = Some(cx.spawn(async move |this, cx| {
            let installed = cx
                .background_executor()
                .spawn(async move { updates.install() })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.update_task = None;
                match installed {
                    Ok(()) => {
                        if let Some(restart) = this.restart.clone() {
                            restart(cx);
                        }
                    }
                    Err(error) => this.update = Update::Failed(format!("{error:#}")),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Starts a collector that isn't installed, or stops it. Windows asks for
    /// administrator rights before one starts.
    pub(super) fn record(&mut self, start: bool, cx: &mut Context<Self>) {
        let Some(recorder) = self.recorder.clone() else {
            return;
        };
        if self.record_task.is_some() {
            return;
        }
        self.record_problem = None;
        self.record_task = Some(cx.spawn(async move |this, cx| {
            let asked = recorder.clone();
            let done = cx
                .background_executor()
                .spawn(async move { if start { asked.start() } else { asked.stop() } })
                .await;
            if done.is_ok() && start {
                // The live feed says when it records. One that hasn't begun by now has
                // most likely given up, and says why where it was told to.
                cx.background_executor().timer(RECORDING_PATIENCE).await;
            }
            let _ = this.update(cx, |this, cx| {
                this.record_task = None;
                match done {
                    Err(error) => this.record_problem = Some(format!("{error:#}")),
                    Ok(()) if start && !this.live_connected => {
                        this.record_problem = Some(recorder.problem().unwrap_or_else(|| {
                            String::from("The collector started, and isn't recording.")
                        }));
                    }
                    Ok(()) => {}
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Asks whether the app starts at sign-in, after changing that to `change` if there
    /// is one.
    pub(super) fn read_startup(&mut self, change: Option<bool>, cx: &mut Context<Self>) {
        let Some(startup) = self.startup.clone() else {
            return;
        };
        if change.is_some() {
            self.startup_problem = None;
        }
        self.startup_task = Some(cx.spawn(async move |this, cx| {
            let (changed, starts) = cx
                .background_executor()
                .spawn(async move {
                    let changed = match change {
                        Some(enabled) => startup.set(enabled),
                        None => Ok(()),
                    };
                    (changed, startup.enabled())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.startup_task = None;
                if let Err(error) = changed {
                    this.startup_problem = Some(format!("{error:#}"));
                }
                this.starts = Some(starts);
                cx.notify();
            });
        }));
    }
}
