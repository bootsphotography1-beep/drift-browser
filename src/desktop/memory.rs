//! Per-window allowance for hidden page views. Sample on the existing idle
//! tick, never walk the process tree or query the OS on every tab switch.

const MIB: u64 = 1 << 20;
// Budget at the high end of the observed 30–75 MiB per extra fixture page.
// Web content can cost more. This bounds retention, not renderer allocations.
const PAGE: u64 = 75 * MIB;
const MAX_BUDGET: u64 = 300 * MIB;

fn slots(bytes: u64) -> usize {
    (bytes.min(MAX_BUDGET) / PAGE) as usize
}

#[cfg(windows)]
pub fn hidden_limit() -> usize {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: writable, correctly sized output for the duration of this call.
    if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
        return 2;
    }
    windows_limit(status.ullAvailPhys)
}

#[cfg(any(windows, test))]
fn windows_limit(available: u64) -> usize {
    if available < 1024 * MIB {
        return 0;
    }
    slots(available / 8)
}

#[cfg(any(target_os = "macos", test))]
fn mac_limit(ram: u64, warning: bool, critical: bool) -> usize {
    let normal = slots(ram / 32);
    if critical {
        0
    } else if warning {
        normal.min(1)
    } else {
        normal
    }
}

#[cfg(target_os = "macos")]
pub use mac::hidden_limit;

#[cfg(target_os = "macos")]
mod mac {
    use dispatch2::{
        _dispatch_source_type_memorypressure, dispatch_source_memorypressure_flags_t as Flags,
        DispatchObject, DispatchQueue, DispatchRetained, DispatchSource,
    };
    use objc2_foundation::NSProcessInfo;
    use std::cell::Cell;

    const NORMAL: usize = Flags::DISPATCH_MEMORYPRESSURE_NORMAL.0 as usize;
    const WARN: usize = Flags::DISPATCH_MEMORYPRESSURE_WARN.0 as usize;
    const CRITICAL: usize = Flags::DISPATCH_MEMORYPRESSURE_CRITICAL.0 as usize;

    // All windows and this source's callback run on the main thread. Keep
    // one source alive across window closures, with no pointer to a Shell.
    thread_local! {
        static PRESSURE: Cell<usize> = const { Cell::new(NORMAL) };
        static SOURCE: DispatchRetained<DispatchSource> = {
            // SAFETY: the memory pressure source takes a zero handle and
            // a mask of pressure events. Install its handler before activation.
            let source = unsafe {
                DispatchSource::new(
                    (&raw const _dispatch_source_type_memorypressure).cast_mut(),
                    0,
                    NORMAL | WARN | CRITICAL,
                    Some(DispatchQueue::main()),
                )
            };
            source.set_event_handler_f(changed);
            source.activate();
            source
        };
    }

    extern "C" fn changed(_: *mut std::ffi::c_void) {
        SOURCE.with(|source| PRESSURE.set(source.data()));
    }

    pub fn hidden_limit() -> usize {
        SOURCE.with(|_| ());
        let flags = PRESSURE.get();
        super::mac_limit(
            NSProcessInfo::processInfo().physicalMemory(),
            flags & WARN != 0,
            flags & CRITICAL != 0,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_reserves_headroom_and_caps_large_machines() {
        assert_eq!(windows_limit(1023 * MIB), 0);
        assert_eq!(windows_limit(1024 * MIB), 1);
        assert_eq!(windows_limit(1800 * MIB), 3);
        assert_eq!(windows_limit(2400 * MIB - 1), 3);
        assert_eq!(windows_limit(2400 * MIB), 4);
        assert_eq!(windows_limit(u64::MAX), 4);
    }

    #[test]
    fn pressure_overrides_mac_ram_and_normal_restores_capacity() {
        let ram = 16384 * MIB;
        assert_eq!(mac_limit(8192 * MIB, false, false), 3);
        assert_eq!(mac_limit(ram, false, false), 4);
        assert_eq!(mac_limit(ram, true, false), 1);
        assert_eq!(mac_limit(ram, true, true), 0);
        assert_eq!(mac_limit(ram, false, true), 0);
        assert_eq!(mac_limit(ram, false, false), 4);
    }
}
