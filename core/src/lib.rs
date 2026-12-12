//! Platform-independent logic of Mamuk.
//!
//! Everything here is pure Rust with no dependency on Tauri, WebView2 or Windows APIs, so it is
//! unit-tested on any OS and in the fast CI job. The desktop app in `src-tauri` wires these pieces
//! to the windowing, notification and registry code.

pub mod args;
pub mod badge;
pub mod glyph;
pub mod hotkey;
pub mod ics;
pub mod layout;
pub mod nav;
pub mod notify;
pub mod service;

pub use args::{LaunchAction, parse_args};
pub use layout::{HomeLayout, Layout, Rect, Tab};
pub use nav::{NavDecision, NavPolicy, NewWindowDecision, decide_new_window};
pub use service::Service;
