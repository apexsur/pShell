// SPDX-License-Identifier: AGPL-3.0-or-later
//! Apps that go on in the background and show it with an icon (StatusNotifierItem), and the menus of those
//! (com.canonical.dbusmenu). The icons of X11 have no way here.

use crate::native::Pic;

#[cfg(target_os = "linux")]
mod bus;
#[cfg(target_os = "linux")]
pub use bus::Tray;

/// One app with an icon.
#[derive(Clone, PartialEq)]
pub struct Item {
    /// Its name on the bus, and its path there.
    pub key: String,
    pub name: String,
    pub icon: Option<Pic>,
    /// The icon has one colour, so it takes that of the text beside it.
    pub plain: bool,
    /// It wants to be looked at.
    pub calls: bool,
    pub menu: Option<String>,
}
impl std::fmt::Debug for Item {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} at {}", self.name, self.key)
    }
}
#[cfg(test)]
pub fn example(name: &str) -> Item {
    Item {
        key: format!(":1.5/{name}"),
        name: name.into(),
        icon: None,
        plain: false,
        calls: false,
        menu: Some("/Menu".into()),
    }
}

/// A row of a menu.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: i32,
    pub text: String,
    pub on: bool,
    /// Whether it is ticked, where it can be.
    pub tick: Option<bool>,
    /// It opens a menu of its own.
    pub more: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// What a click on its icon does.
    Open(Item),
    /// The rows below this one; 0 is the menu itself.
    Rows(Item, i32),
    Click(Item, i32),
}
