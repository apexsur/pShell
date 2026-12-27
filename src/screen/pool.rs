// SPDX-License-Identifier: AGPL-3.0-or-later
//! Memory shared with apps, where they put their pictures.
//!
//! An app may shrink the file behind it at any time, also while it is being read here. The kernel then answers
//! with SIGBUS, which would end the shell and every other app with it. So the part being read is noted down, and
//! a fault inside it puts empty memory there instead.

use std::os::fd::{AsRawFd, OwnedFd};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Mutex, MutexGuard, Once};

/// Read only.
pub struct Pool {
    fd: OwnedFd,
    map: Mutex<(usize, usize)>, // address and length
}

impl Pool {
    pub fn new(fd: OwnedFd, size: usize) -> Option<Pool> {
        let p = Pool {
            fd,
            map: Mutex::new((0, 0)),
        };
        p.remap(size).then_some(p)
    }

    pub fn remap(&self, size: usize) -> bool {
        // SAFETY: a new read-only mapping of a file we own a handle of; the kernel chooses the address.
        let at = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                size,
                libc::PROT_READ,
                libc::MAP_SHARED,
                self.fd.as_raw_fd(),
                0,
            )
        };
        if size == 0 || at == libc::MAP_FAILED {
            return false;
        }
        let Ok(mut m) = self.map.lock() else {
            return false;
        };
        let old = std::mem::replace(&mut *m, (at as usize, size));
        unmap(old);
        true
    }

    pub fn with(&self, f: impl FnOnce(&[u8])) {
        // SAFETY: zero is a valid value for every field of this plain struct.
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: the kernel fills in the one struct given.
        if unsafe { libc::fstat(self.fd.as_raw_fd(), &mut st) } != 0 {
            return;
        }
        let Ok(m) = self.map.lock() else { return };
        let len = m.1.min(st.st_size.max(0) as usize);
        if m.0 != 0 && len > 0 {
            let _reading = Reading::start(m.0, m.1);
            // SAFETY: mapped for at least this long, and the lock keeps the mapping while `f` runs. Where the file
            // ends meanwhile, the guard puts zeros.
            f(unsafe { std::slice::from_raw_parts(m.0 as *const u8, len) });
        }
    }
}

fn unmap((at, len): (usize, usize)) {
    if at != 0 {
        // SAFETY: exactly what mmap gave us, and nobody uses it any more.
        unsafe { libc::munmap(at as *mut _, len) };
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        if let Ok(m) = self.map.lock() {
            unmap(*m);
        }
    }
}

/// The mapping that is being read, for the signal handler. One at a time.
static FROM: AtomicUsize = AtomicUsize::new(0);
static LENGTH: AtomicUsize = AtomicUsize::new(0);
static ONE: Mutex<()> = Mutex::new(());

struct Reading(#[allow(dead_code)] MutexGuard<'static, ()>);

impl Reading {
    fn start(at: usize, len: usize) -> Reading {
        static ONCE: Once = Once::new();
        ONCE.call_once(guard);
        let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        LENGTH.store(len, SeqCst);
        FROM.store(at, SeqCst);
        Reading(one)
    }
}
impl Drop for Reading {
    fn drop(&mut self) {
        FROM.store(0, SeqCst);
        LENGTH.store(0, SeqCst);
    }
}

fn guard() {
    // SAFETY: zero is a valid value for this plain struct, and the handler has the signature that SA_SIGINFO wants.
    unsafe {
        let mut a: libc::sigaction = std::mem::zeroed();
        a.sa_sigaction = fault as *const () as usize;
        a.sa_flags = libc::SA_SIGINFO | libc::SA_NODEFER;
        libc::sigaction(libc::SIGBUS, &a, std::ptr::null_mut());
    }
}

/// Only does what a signal handler may: atomics and system calls.
extern "C" fn fault(_: libc::c_int, info: *mut libc::siginfo_t, _: *mut libc::c_void) {
    let (from, len) = (FROM.load(SeqCst), LENGTH.load(SeqCst));
    // SAFETY: the kernel gives a valid siginfo, and for this signal it has an address. The mapping replaced is ours,
    // is only read, and stays as long as it was.
    let saved = unsafe {
        let at = (*info).si_addr() as usize;
        from != 0
            && (from..from + len).contains(&at)
            && libc::mmap(
                from as *mut _,
                len,
                libc::PROT_READ,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_FIXED,
                -1,
                0,
            ) != libc::MAP_FAILED
    };
    if !saved {
        // Something else is wrong: end as without this handler, when the instruction runs again.
        // SAFETY: the default action needs no handler.
        unsafe { libc::signal(libc::SIGBUS, libc::SIG_DFL) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;
    use std::os::fd::FromRawFd;

    fn shared(bytes: &[u8]) -> File {
        // SAFETY: a new descriptor, which nobody else has.
        let mut f = unsafe { File::from_raw_fd(libc::memfd_create(c"test".as_ptr(), 0)) };
        f.write_all(bytes).unwrap();
        f
    }

    #[test]
    fn an_app_may_shrink_what_is_being_read() {
        let f = shared(&[7; 3 << 14]);
        let p = Pool::new(f.try_clone().unwrap().into(), 3 << 14).unwrap();
        let mut seen = false;
        p.with(|d| {
            assert_eq!((d.len(), d[1 << 15]), (3 << 14, 7));
            f.set_len(0).unwrap();
            assert!(d.iter().all(|b| *b == 0), "nothing, instead of the end");
            seen = true;
        });
        assert!(seen);
        // Without a file there is nothing to read, and with a new one it goes on.
        p.with(|_| panic!("it is empty"));
        f.set_len(1 << 14).unwrap();
        assert!(p.remap(1 << 14));
        p.with(|d| assert_eq!(d.len(), 1 << 14));
        assert!(!p.remap(0));
    }
}
