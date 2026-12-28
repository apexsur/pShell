// SPDX-License-Identifier: AGPL-3.0-or-later
//! Hears from the kernel when a monitor is plugged in, taken away or changed, and when the charger is.

use std::fs::File;
use std::io::Read;
use std::os::fd::{AsRawFd, FromRawFd, RawFd};

pub struct Plugs {
    socket: File,
    news: bool,
    pub power: bool,
}

impl Plugs {
    pub fn new() -> Option<Plugs> {
        let kind = libc::SOCK_DGRAM | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC;
        // SAFETY: a new descriptor, which nobody else has.
        let socket = unsafe {
            let fd = libc::socket(libc::AF_NETLINK, kind, libc::NETLINK_KOBJECT_UEVENT);
            (fd >= 0).then(|| File::from_raw_fd(fd))
        };
        // SAFETY: zero is a valid value for every field of this plain struct.
        let mut a: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
        a.nl_family = libc::AF_NETLINK as _;
        a.nl_groups = 1; // the kernel's own messages, not those udev sends on
        let ok = socket.as_ref().is_some_and(|s| {
            let size = size_of_val(&a) as libc::socklen_t;
            // SAFETY: the address is what this kind of socket wants, with its size.
            unsafe { libc::bind(s.as_raw_fd(), (&raw const a).cast(), size) == 0 }
        });
        if !ok {
            let e = std::io::Error::last_os_error();
            eprintln!("monitors are only found at the start: {e}");
        }
        socket.filter(|_| ok).map(|socket| Plugs {
            socket,
            news: false,
            power: false,
        })
    }

    pub fn fd(&self) -> RawFd {
        self.socket.as_raw_fd()
    }

    pub fn read(&mut self) {
        let mut b = [0u8; 8192];
        loop {
            match self.socket.read(&mut b) {
                Ok(n) if n > 0 => {
                    self.news |= about(&b[..n], "drm");
                    self.power |= about(&b[..n], "power_supply");
                }
                // More than fits came at once: what was lost may have been about a screen.
                Err(e) if e.raw_os_error() == Some(libc::ENOBUFS) => {
                    (self.news, self.power) = (true, true)
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                _ => return,
            }
        }
    }

    /// Sleeps until something happens. Not every screen says so: looks again now and then.
    pub fn wait(&mut self) {
        let mut p = libc::pollfd {
            fd: self.fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one valid descriptor, as the count says.
        unsafe { libc::poll(&mut p, 1, 5000) };
        self.read();
    }

    /// Whether something happened since the last time.
    pub fn news(&mut self) -> bool {
        std::mem::take(&mut self.news)
    }
    /// The same for the charger and the battery.
    pub fn charger(&mut self) -> bool {
        std::mem::take(&mut self.power)
    }
}

/// "change@/devices/...", then NAME=VALUE, each ending with a zero.
fn about(message: &[u8], what: &str) -> bool {
    let has = |p: &[u8]| p.strip_prefix(b"SUBSYSTEM=") == Some(what.as_bytes());
    message.split(|b| *b == 0).any(has)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_screens_count() {
        let drm = b"change@/devices/x/drm/card0\0ACTION=change\0SUBSYSTEM=drm\0HOTPLUG=1\0";
        assert!(about(drm, "drm") && !about(drm, "power_supply"));
        let usb = b"add@/devices/drm/1-1\0ACTION=add\0SUBSYSTEM=usb\0";
        assert!(!about(usb, "drm") && !about(b"", "drm"));
        let charger =
            b"change@/devices/x/power_supply/usb\0ACTION=change\0SUBSYSTEM=power_supply\0";
        assert!(about(charger, "power_supply") && !about(charger, "drm"));
    }
}
