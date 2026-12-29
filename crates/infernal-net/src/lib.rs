//! Watches which programs on this computer send what over the network.
//!
//! Windows reports every connection, send and receive with the process behind it, every
//! DNS lookup with its answers, and every program starting, through Event Tracing for
//! Windows. [`Capture`] subscribes to all three and hands them on as [`Event`]s. Nothing
//! here needs a driver, but starting a trace session needs administrator rights.
//!
//! [`live`] carries what is happening now from the program that captures to any that
//! want to show it.

#[cfg(windows)]
mod capture;
mod dns;
mod event;
pub mod live;
#[cfg(windows)]
mod process;
#[cfg(windows)]
mod services;

#[cfg(windows)]
pub use capture::Capture;
pub use event::{Action, Event, Launch, Lookup, Protocol, Traffic};
#[cfg(windows)]
pub use process::image_path;
#[cfg(windows)]
pub use services::hosted;
