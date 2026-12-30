//! Everything the shell asks of Windows, one module per feature.
//!
//! Slow or blocking calls run on worker threads and report back through a `Post` closure.
//! Nothing here knows about the interface.
pub mod above;
pub mod agents;
pub mod apps;
pub mod audio;
pub mod badges;
pub mod batteries;
pub mod browsers;
/// Utility: somebody is calling.
pub mod calls;
mod battery_ids;
mod mouse_names;
pub mod clipboard;
pub mod deskicons;
pub mod downloads;
pub mod files;
pub mod glassed;
pub mod idle;
mod counters;
mod gpu;
mod headset;
pub mod hotspot;
pub mod image;
pub mod vpn;
pub mod keys;
pub mod lockscreen;
pub mod machine;
pub mod makers;
pub mod missed;
pub mod media;
pub mod net;
pub mod notify;
pub mod power;
pub mod privacy;
pub mod procs;
pub mod services;
pub mod sqlite;
pub mod smallwin;
pub mod startup;
pub mod steam;
pub mod stats;
pub mod taskbar;
pub mod tasks;
pub mod tray;
pub mod util;
pub mod voice;
pub mod voiceview;
pub mod wallpaper;
pub mod web;
pub mod webload;
pub mod wins;

use std::sync::Arc;

/// How a worker thread reports back.
pub type Post<T> = Arc<dyn Fn(T) + Send + Sync>;

pub use windows::core::{Error, Result};
