//! The studio: windows that need the graphics card. The resident starts it on demand, and it ends
//! with its last window. It has the home window, the editor, sharing, the history and the settings
//! with the plugins.
pub mod about;
#[cfg(test)]
mod accessible;
pub mod ai;
pub mod audio;
pub mod demo;
pub mod desktop;
pub mod edit;
pub mod fields;
pub mod history;
pub mod home;
mod overwrite;
pub mod page;
pub mod picture;
pub mod plugins;
pub mod recovery;
pub mod secrets;
pub mod services;
pub mod settings;
pub mod share;
pub mod studio;
#[cfg(test)]
mod testing;
pub mod theme;
pub mod transcript;
pub mod work;
