//! Reusable widgets shared by every screen.
//!
//! The modules here are the only place UI files write raw colors/paddings for a
//! given control type. Add a widget here when a second screen needs the same
//! thing; do not copy a control into another file.

pub mod channel;
pub mod controls;
pub mod feedback;
pub mod panel;

pub use feedback::{empty_state, hint};
