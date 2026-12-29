//! Gives the Windows executable a main thread stack large enough to draw the window in a
//! debug build.

use std::env;

/// The main thread's stack, in bytes: 8 MB, as Linux and macOS give it.
const STACK: u32 = 8 * 1024 * 1024;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let windows = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    let msvc = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if windows && msvc {
        // The window is drawn on the main thread, whose stack Windows sizes from the
        // executable: 1 MB unless it says otherwise. A page of nested elements needs nearly
        // all of that in a debug build, where nothing is inlined. Tests don't show this:
        // their threads get 2 MB.
        println!("cargo:rustc-link-arg-bins=/STACK:{STACK}");
    }
}
