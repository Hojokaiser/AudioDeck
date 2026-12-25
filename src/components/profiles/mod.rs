//! The device profile engine: what a device can do, described in files instead of code.
//! profile.rs reads and matches them, template.rs turns their commands into bytes, packs.rs downloads and shares them.

pub mod packs;
pub mod profile;
pub mod template;
