// SPDX-License-Identifier: AGPL-3.0-or-later
//! The bus of the system, with NetworkManager, BlueZ and others on it. A test has none: nothing that it does may reach
//! the real ones.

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
	}
	#[cfg(test)]
	pub use pretend::Bus;

	#[cfg(test)]
	pub mod pretend {
		use super::*;
		use std::cell::Cell;

		#[derive(Clone, Copy, Default)]
		pub enum Bus {
			#[default]
			None,
			/// Where `DBUS_SYSTEM_BUS_ADDRESS` says.
			Real,
		}
		thread_local!(static BUS: Cell<Bus> = const { Cell::new(Bus::None) });

		/// For tests that somebody runs by hand, or on a bus with tests/fakes.py.
		pub fn real() {
			BUS.set(Bus::Real);
		}
		pub fn here() -> Bus {
			BUS.get()
		}
		impl Bus {
			pub fn connect(&self) -> Result<Connection> {
				self.builder()?.build()
			}
			pub fn builder(&self) -> Result<Builder<'static>> {
				match self {
					Bus::None => Err(zbus::Error::InterfaceNotFound),
					Bus::Real => Builder::system(),
				}
			}
		}
	}
}
