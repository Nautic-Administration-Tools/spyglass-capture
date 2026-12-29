//! The submenu "Spyglass" when the user right-clicks a file in the file manager. Only for the user
//! who is signed in; nothing needs an administrator.
use std::path::Path;

/// Said where the menu is switched on.
pub const WHERE: &str = "On Windows 11 it is under \"Show more options\".";

/// The program from the Store cannot add this menu: Windows keeps its registry apart.
pub fn is_possible() -> bool {
    !spyglass_core::paths::from_store()
}

#[cfg(windows)]
pub fn is_on() -> bool {
    crate::windows::explorer_menu::Menu::of_the_user().is_on()
}

/// Whether the menu runs the programs in the folder of `program`.
#[cfg(windows)]
pub fn is_of(program: &Path) -> bool {
    crate::windows::explorer_menu::Menu::of_the_user().is_of(program)
}

#[cfg(not(windows))]
pub fn is_of(_program: &Path) -> bool {
    false
}

/// `program` is any program of Spyglass: the others are found beside it.
#[cfg(windows)]
pub fn set(on: bool, program: &Path) -> Result<(), String> {
    let menu = crate::windows::explorer_menu::Menu::of_the_user();
    let done = match on {
        true => menu.add(program),
        false => menu.remove(),
    };
    menu.tell_the_shell();
    done.map_err(|e| format!("The menu could not be changed: {e}"))
}

#[cfg(not(windows))]
pub fn is_on() -> bool {
    false
}

#[cfg(not(windows))]
pub fn set(_on: bool, _program: &Path) -> Result<(), String> {
    Err("This system has no such menu".into())
}
