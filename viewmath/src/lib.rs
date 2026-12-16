//! The maths the 3D view needs at every pointer move (#729). The engine (core) uses it as an ordinary crate; the window
//! calls the same code as a small WebAssembly module (`wasm.rs`, built by tools/viewmath/build.mjs), because a command
//! to the engine is a round trip and a drag can't wait for one. So there is one copy, and what is previewed is what is made.
//!
//! Nothing here allocates or knows of the model: numbers in, numbers out. Nothing can panic either (`get`, not `[i]`): the
//! code that words a panic needs WebAssembly features the web view of macOS 10.15 lacks (#665), and the build checks there
//! is none of it.

pub mod brush;
pub mod curve;
pub mod lay;
pub mod marquee;
pub mod opening;
pub mod paper;
pub mod papersnap;
pub mod photo;
pub mod smooth;
pub mod snap;
pub mod turn;
pub mod units;
#[cfg(target_arch = "wasm32")]
mod wasm;
