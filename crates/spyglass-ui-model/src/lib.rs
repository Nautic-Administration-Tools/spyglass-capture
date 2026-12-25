//! What both programs share: commands, colours, icons, selection and the main flow.
//! No GUI toolkit, no OpenGL and no windows. `spyglass-resident` draws it with tiny-skia and
//! `spyglass-app` (the studio) with egui.
pub mod advice;
pub mod audio;
pub mod backend;
pub mod commands;
pub mod fade;
pub mod fakes;
pub mod flow;
pub mod hooks;
pub mod hotkeys;
pub mod icons;
pub mod link;
pub mod palette;
pub mod selection;
pub mod studio;
