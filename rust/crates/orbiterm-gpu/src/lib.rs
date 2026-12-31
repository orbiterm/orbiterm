//! Orbiterm's 3D: a small scene kit on wgpu that draws as three.js does, and its pictures inside GPUI windows.
//!
//! - [`Gpu`]: the one shared device. [`Screen`]: a swapchain of shared textures; [`picture`] paints its newest frame in GPUI.
//! - [`scene`]: geometry, materials, nodes, lights, renderer, bloom and tone mapping.
//! - [`glb`]: glTF/GLB loader. [`camera`]: cameras, rays, orbit controls. [`canvas`]: a CPU 2D canvas for textures.
//! - [`clock`]: a frame timer that only runs while told to.

pub use glam::{self, Mat3, Mat4, Quat, Vec2, Vec3, Vec4};

pub mod camera;
pub mod canvas;
pub mod clock;
pub mod glb;
mod gpu;
mod picture;
pub mod scene;
mod screen;
mod share;

pub use gpu::{Gpu, background};
pub use picture::{Picture, picture};
pub use screen::{Frame, Pixels, Screen};
