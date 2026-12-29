//! Finds the Windows services each process hosts.
//!
//! Many of Windows' own services run inside copies of one program, `svchost.exe`, so its
//! path says little about what is using the network. The services a copy hosts say more.

// The Windows service calls need unsafe; each block says why it is sound.
#![allow(unsafe_code)]

use std::collections::HashMap;

use windows_sys::Win32::System::Services::{
    CloseServiceHandle, ENUM_SERVICE_STATUS_PROCESSW, EnumServicesStatusExW, OpenSCManagerW,
    SC_ENUM_PROCESS_INFO, SC_MANAGER_ENUMERATE_SERVICE, SERVICE_ACTIVE, SERVICE_WIN32,
};

/// The names of the running services, by the process each runs in, in the order of
/// their names. Empty if Windows won't list them.
pub fn hosted() -> HashMap<u32, Vec<String>> {
    let mut hosted: HashMap<u32, Vec<String>> = HashMap::new();
    // SAFETY: null names mean this computer and its active database; a failure is a null
    // handle, checked below.
    let manager = unsafe {
        OpenSCManagerW(
            std::ptr::null(),
            std::ptr::null(),
            SC_MANAGER_ENUMERATE_SERVICE,
        )
    };
    if manager.is_null() {
        return hosted;
    }
    // Windows fills the buffer with records and the names they point to, so it is made of
    // units as strictly aligned as a record. Asked with too little room, it says how
    // much it needs.
    let mut buffer: Vec<u64> = Vec::new();
    for _ in 0..4 {
        let size = (buffer.len() * size_of::<u64>()) as u32;
        let (mut needed, mut count, mut resume) = (0u32, 0u32, 0u32);
        // SAFETY: `manager` is open, `buffer` is writable for the `size` bytes passed, and
        // the three counts are writable. No group name asks for services in any group.
        let listed = unsafe {
            EnumServicesStatusExW(
                manager,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_ACTIVE,
                buffer.as_mut_ptr().cast(),
                size,
                &mut needed,
                &mut count,
                &mut resume,
                std::ptr::null(),
            )
        };
        if listed == 0 {
            if needed == 0 {
                break;
            }
            // Room for what it asked, and for services that start in between.
            let bytes = size as usize + needed as usize + 4096;
            buffer = vec![0u64; bytes.div_ceil(size_of::<u64>())];
            continue;
        }
        let records = buffer.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>();
        for index in 0..count as usize {
            // SAFETY: Windows wrote `count` records at the start of `buffer`, which is
            // aligned for them and outlives this loop.
            let record = unsafe { &*records.add(index) };
            let pid = record.ServiceStatusProcess.dwProcessId;
            if pid == 0 || record.lpServiceName.is_null() {
                continue;
            }
            let mut length = 0;
            // SAFETY: the name is a NUL-terminated string Windows wrote inside `buffer`,
            // so each unit read up to the NUL is within it.
            while unsafe { *record.lpServiceName.add(length) } != 0 {
                length += 1;
            }
            // SAFETY: the `length` units before the NUL were just read from `buffer`.
            let name = unsafe { std::slice::from_raw_parts(record.lpServiceName, length) };
            hosted
                .entry(pid)
                .or_default()
                .push(String::from_utf16_lossy(name));
        }
        break;
    }
    // SAFETY: `manager` came from `OpenSCManagerW` above and is closed only here.
    unsafe { CloseServiceHandle(manager) };
    for names in hosted.values_mut() {
        names.sort_by_key(|name| name.to_lowercase());
    }
    hosted
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Listing needs no rights. Every Windows computer runs the RPC endpoint mapper, and
    /// it shares a process with nothing this test depends on.
    #[test]
    fn this_computer_hosts_services_in_processes() {
        let hosted = hosted();
        assert!(!hosted.is_empty());
        assert!(
            hosted
                .values()
                .flatten()
                .any(|name| name.eq_ignore_ascii_case("RpcEptMapper"))
        );
        assert!(!hosted.contains_key(&0));
    }
}
