//! Finds the program a process is running.

// The Windows process calls need unsafe; each block says why it is sound.
#![allow(unsafe_code)]

use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};

use windows_sys::Win32::{
    Foundation::CloseHandle,
    Storage::FileSystem::{GetLogicalDrives, QueryDosDeviceW},
    System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    },
};

/// The longest path Windows gives back, in UTF-16 units.
const LONGEST: usize = 32_768;

/// The executable of the running process `pid`. `None` once it has exited, and for
/// processes Windows won't open: the kernel's own, and protected ones when not elevated.
pub fn image_path(pid: u32) -> Option<PathBuf> {
    // SAFETY: the call takes no pointers; a failure is a null handle, checked below.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return None;
    }
    let mut path = vec![0u16; LONGEST];
    let mut length = path.len() as u32;
    // SAFETY: `process` is open, and `path` is writable for the `length` units passed.
    let found = unsafe { QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut length) };
    // SAFETY: `process` came from `OpenProcess` above and is closed only here.
    unsafe { CloseHandle(process) };
    (found != 0).then(|| PathBuf::from(OsString::from_wide(&path[..length as usize])))
}

/// The drives of this computer, by the names the kernel has for them.
///
/// The kernel reports a starting process's executable under its own name for the
/// volume, such as `\Device\HarddiskVolume3\Windows\notepad.exe`. These are the
/// drives as they were when it was made: one mounted later isn't known.
pub(crate) struct Volumes {
    /// A kernel name such as `\Device\HarddiskVolume3`, and its drive, such as `C:`.
    drives: Vec<(String, String)>,
}

impl Volumes {
    pub fn mounted() -> Self {
        // SAFETY: the call takes nothing and returns a bit for each drive letter in use.
        let letters = unsafe { GetLogicalDrives() };
        let mut drives = Vec::new();
        for index in 0..26u8 {
            if letters & (1 << index) == 0 {
                continue;
            }
            let drive = format!("{}:", char::from(b'A' + index));
            let name: Vec<u16> = drive.encode_utf16().chain([0]).collect();
            let mut device = [0u16; 512];
            // SAFETY: `name` ends in a NUL, and `device` is writable for the length passed.
            let written =
                unsafe { QueryDosDeviceW(name.as_ptr(), device.as_mut_ptr(), device.len() as u32) };
            // What comes back is a list of names, each ending in a NUL; the first is
            // the current one.
            let device = &device[..written as usize];
            let end = device.iter().position(|unit| *unit == 0).unwrap_or(0);
            let device = String::from_utf16_lossy(&device[..end]);
            // A drive that stands for a folder of another has that folder's path here,
            // not a volume.
            if !device.is_empty() && !device.starts_with(r"\??\") {
                drives.push((device, drive));
            }
        }
        Self { drives }
    }

    /// The path of `kernel`, the kernel's name for a file, as programs write it. A file
    /// on a volume with no drive letter keeps the kernel's name.
    pub fn path(&self, kernel: &str) -> PathBuf {
        /// Where the kernel keeps files on other computers, by server and share.
        const NETWORK: &str = r"\Device\Mup\";
        if let Some(share) = kernel.strip_prefix(NETWORK) {
            return PathBuf::from(format!(r"\\{share}"));
        }
        for (device, drive) in &self.drives {
            if let Some(rest) = kernel.strip_prefix(device.as_str())
                && rest.starts_with('\\')
            {
                return PathBuf::from(format!("{drive}{rest}"));
            }
        }
        PathBuf::from(kernel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn volumes() -> Volumes {
        Volumes {
            drives: vec![
                (String::from(r"\Device\HarddiskVolume1"), String::from("D:")),
                (
                    String::from(r"\Device\HarddiskVolume12"),
                    String::from("C:"),
                ),
            ],
        }
    }

    #[test]
    fn a_kernel_path_gets_its_drive_letter() {
        assert_eq!(
            volumes().path(r"\Device\HarddiskVolume12\Windows\notepad.exe"),
            PathBuf::from(r"C:\Windows\notepad.exe")
        );
        assert_eq!(
            volumes().path(r"\Device\HarddiskVolume1\app.exe"),
            PathBuf::from(r"D:\app.exe")
        );
    }

    #[test]
    fn a_file_on_another_computer_is_written_by_server_and_share() {
        assert_eq!(
            volumes().path(r"\Device\Mup\server\share\app.exe"),
            PathBuf::from(r"\\server\share\app.exe")
        );
    }

    #[test]
    fn a_volume_with_no_drive_keeps_the_kernel_name() {
        let path = r"\Device\HarddiskVolume7\app.exe";
        assert_eq!(volumes().path(path), PathBuf::from(path));
    }

    #[test]
    fn this_computer_has_the_drive_this_test_runs_from() {
        let exe = std::env::current_exe().unwrap();
        let drive = exe.to_string_lossy()[..2].to_uppercase();
        let found = Volumes::mounted();
        assert!(found.drives.iter().any(|(_, letter)| *letter == drive));
    }

    #[test]
    fn this_process_is_the_test_binary() {
        let path = image_path(std::process::id()).expect("our own process opens");
        assert_eq!(path, std::env::current_exe().unwrap());
    }

    #[test]
    fn the_idle_process_has_no_program() {
        assert_eq!(image_path(0), None);
    }
}
