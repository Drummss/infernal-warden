//! Gives the Windows executable its icon and a main thread stack large enough to draw
//! the window in a debug build. GPUI's windows take the icon resource numbered 1 from the
//! executable, for the title bar and the taskbar, so this writes `assets/supervisor.ico`
//! into a compiled resource file and links it in, without needing a resource compiler.

use std::{env, fs, path::PathBuf};

/// Resource types, as Windows numbers them.
const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
/// `MOVEABLE | PURE | DISCARDABLE` for an icon image, and without `PURE` for its group.
const ICON_FLAGS: u16 = 0x1030;
const GROUP_FLAGS: u16 = 0x1020;
/// English (United States).
const LANGUAGE: u16 = 0x0409;
/// The main thread's stack, in bytes: 8 MB, as Linux and macOS give it.
const STACK: u32 = 8 * 1024 * 1024;

fn main() {
    println!("cargo:rerun-if-changed=assets/supervisor.ico");
    println!("cargo:rerun-if-changed=build.rs");
    let windows = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    let msvc = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if !(windows && msvc) {
        return;
    }
    // The window is drawn on the main thread, whose stack Windows sizes from the
    // executable: 1 MB unless it says otherwise. A page of nested elements needs nearly
    // all of that in a debug build, where nothing is inlined. Tests don't show this:
    // their threads get 2 MB.
    println!("cargo:rustc-link-arg-bins=/STACK:{STACK}");
    let icon = fs::read("assets/supervisor.ico").expect("read assets/supervisor.ico");
    let resources = resources(&icon);
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR")).join("supervisor-icon.res");
    fs::write(&out, resources).expect("write the icon resource");
    // The MSVC linker takes a compiled resource file as an input of its own.
    println!("cargo:rustc-link-arg-bins={}", out.display());
}

/// A `.res` file holding the images of the `.ico` file `icon` as icons 1 to n, and a group
/// of them numbered 1.
fn resources(icon: &[u8]) -> Vec<u8> {
    let word = |at: usize| u16::from_le_bytes([icon[at], icon[at + 1]]);
    let dword = |at: usize| u32::from_le_bytes(icon[at..at + 4].try_into().unwrap());
    assert!(
        word(0) == 0 && word(2) == 1,
        "assets/supervisor.ico isn't an icon"
    );
    let count = word(4);

    let mut file = Vec::new();
    // A resource file starts with an empty entry.
    entry(&mut file, 0, 0, 0, 0, &[]);
    let mut group = Vec::new();
    group.extend_from_slice(&0u16.to_le_bytes());
    group.extend_from_slice(&1u16.to_le_bytes());
    group.extend_from_slice(&count.to_le_bytes());
    for index in 0..count {
        let at = 6 + usize::from(index) * 16;
        let size = dword(at + 8) as usize;
        let offset = dword(at + 12) as usize;
        let id = index + 1;
        entry(
            &mut file,
            RT_ICON,
            id,
            ICON_FLAGS,
            LANGUAGE,
            &icon[offset..offset + size],
        );
        // The group's entry is the directory's, with the resource's number for its offset.
        group.extend_from_slice(&icon[at..at + 12]);
        group.extend_from_slice(&id.to_le_bytes());
    }
    entry(&mut file, RT_GROUP_ICON, 1, GROUP_FLAGS, LANGUAGE, &group);
    file
}

/// Appends a resource of numbered `kind` and `name` holding `data`, padded to four bytes.
fn entry(file: &mut Vec<u8>, kind: u16, name: u16, flags: u16, language: u16, data: &[u8]) {
    let mut header = Vec::with_capacity(32);
    header.extend_from_slice(&(data.len() as u32).to_le_bytes());
    header.extend_from_slice(&32u32.to_le_bytes());
    for number in [kind, name] {
        header.extend_from_slice(&0xFFFFu16.to_le_bytes());
        header.extend_from_slice(&number.to_le_bytes());
    }
    header.extend_from_slice(&0u32.to_le_bytes()); // data version
    header.extend_from_slice(&flags.to_le_bytes());
    header.extend_from_slice(&language.to_le_bytes());
    header.extend_from_slice(&0u32.to_le_bytes()); // version
    header.extend_from_slice(&0u32.to_le_bytes()); // characteristics
    file.extend_from_slice(&header);
    file.extend_from_slice(data);
    while !file.len().is_multiple_of(4) {
        file.push(0);
    }
}
