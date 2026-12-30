// SPDX-License-Identifier: AGPL-3.0-or-later
//! The bus of the system, with NetworkManager, BlueZ and others on it, and the one of who is logged in, for the programs
//! that they use. A test brings a bus of its own for both, with services that it made up. Without that it has none:
//! nothing that a test does may reach the real ones.

#[cfg(target_os = "linux")]
pub use linux::*;

/// Elsewhere there is none.
#[cfg(not(target_os = "linux"))]
#[derive(Clone, Copy)]
pub struct Bus;
#[cfg(not(target_os = "linux"))]
pub fn here() -> Bus {
	Bus
}

#[cfg(target_os = "linux")]
mod linux {
	use zbus::Result;
	use zbus::blocking::{Connection, connection::Builder};

	pub fn connect() -> Result<Connection> {
		here().connect()
	}
	/// The bus to take along to another thread.
	pub fn here() -> Bus {
		#[cfg(test)]
		return pretend::here();
		#[cfg(not(test))]
		Bus
	}

	#[cfg(not(test))]
	#[derive(Clone, Copy)]
	pub struct Bus;
	#[cfg(not(test))]
	impl Bus {
		/// A connection of one's own.
		pub fn connect(self) -> Result<Connection> {
			Connection::system()
		}
		/// The same for whoever wants to offer something on it.
		pub fn builder(self) -> Result<Builder<'static>> {
			Builder::system()
		}
		/// The bus of who is logged in.
		pub fn own(self) -> Result<Builder<'static>> {
			Builder::session()
		}
	}
	#[cfg(test)]
	pub use pretend::Bus;

	#[cfg(test)]
	pub mod pretend {
		use super::*;
		use std::cell::RefCell;
		use std::os::unix::net::UnixStream;
		use std::sync::mpsc::{Receiver, Sender, channel};
		use std::sync::{Arc, Mutex};

		/// Puts the services onto the other end of a connection.
		type Serve = Arc<dyn Fn(Builder<'static>) -> Result<Builder<'static>> + Send + Sync>;
		#[derive(Clone, Default)]
		pub enum Bus {
			#[default]
			None,
			Pretend(Serve, Option<Arc<Mutex<Sender<Connection>>>>),
			/// Where `DBUS_SYSTEM_BUS_ADDRESS` and `DBUS_SESSION_BUS_ADDRESS` say.
			Real,
		}
		thread_local!(static BUS: RefCell<Bus> = const { RefCell::new(Bus::None) });

		/// From now on this test talks to these services. Each connection gets its own, so they share what they know.
		pub fn plug(
			serve: impl Fn(Builder<'static>) -> Result<Builder<'static>> + Send + Sync + 'static,
		) {
			BUS.set(Bus::Pretend(Arc::new(serve), None));
		}
		/// The same, with the services' end of each connection: they say something by themselves, or are a program that
		/// asks the shell.
		pub fn plug_and_meet(
			serve: impl Fn(Builder<'static>) -> Result<Builder<'static>> + Send + Sync + 'static,
		) -> Receiver<Connection> {
			let (meet, met) = channel();
			let meet = Some(Arc::new(Mutex::new(meet)));
			BUS.set(Bus::Pretend(Arc::new(serve), meet));
			met
		}
		/// For tests that somebody runs by hand, or on a bus with tests/fakes.py.
		pub fn real() {
			BUS.set(Bus::Real);
		}
		pub fn here() -> Bus {
			BUS.with_borrow(Clone::clone)
		}
		impl Bus {
			/// This thread belongs to the same test.
			pub fn stay(self) {
				BUS.set(self);
			}
			pub fn connect(&self) -> Result<Connection> {
				self.builder()?.build()
			}
			pub fn own(&self) -> Result<Builder<'static>> {
				match self {
					Bus::Real => Builder::session(),
					_ => self.builder(),
				}
			}
			pub fn builder(&self) -> Result<Builder<'static>> {
				let (serve, meet) = match self {
					Bus::None => return Err(zbus::Error::InterfaceNotFound),
					Bus::Real => return Builder::system(),
					Bus::Pretend(s, m) => (s.clone(), m.clone()),
				};
				let (theirs, ours) = UnixStream::pair()?;
				// Each end waits for the other to say who it is. Theirs stays for as long as ours does.
				std::thread::spawn(move || -> Result<()> {
					let b = Builder::async_io_unix_stream(theirs).server(zbus::Guid::generate())?;
					let c = serve(b.p2p())?.build()?;
					if let Some(m) = meet {
						drop(m.lock().unwrap().send(c.clone()));
					}
					c.closed();
					Ok(())
				});
				Ok(Builder::async_io_unix_stream(ours).p2p())
			}
		}
	}
}
