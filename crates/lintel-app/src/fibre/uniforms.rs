//! What one frame draws, in logical pixels.

use super::shader::BUNDLES;
use super::tone::{Ink, LOOSE};
use crate::scene::PLACES;

#[derive(Clone, Debug)]
pub struct Uniforms {
    /// Mirrors the picture for left-to-right languages.
    pub ltr: bool,
    pub ends: [[f32; 2]; BUNDLES],
    pub phase: [f32; BUNDLES],
    pub cut: [f32; BUNDLES],
    pub lit: [f32; BUNDLES],
    pub hot: [f32; BUNDLES],
    /// Eased speed, 0..=1, and how much of a rush it is.
    pub flow: [f32; BUNDLES],
    pub rush: [f32; BUNDLES],
    /// Colour of each bundle where a device holds it, and of loose strands.
    pub ink: [Ink; BUNDLES],
    pub loose: Ink,
    /// Front position along the strand; negative while there is none.
    pub wave: [f32; BUNDLES],
    /// Centre and half extents of the words.
    pub calm: [f32; 4],
    /// The same for each device name; nothing where the size is zero.
    pub tags: [[f32; 4]; PLACES],
    /// 1 while receiving: the light runs from the device to here.
    pub rev: f32,
    /// 1 adrift, 0 attached to its device.
    pub free: [f32; BUNDLES],
    /// 1 while a bundle is let go: its tip leaves first.
    pub leave: [f32; BUNDLES],
    /// Drift clock, an angle.
    pub tau: f32,
    /// How loosely each bundle hangs: 1 at rest, 0 taut.
    pub slack: [f32; BUNDLES],
    /// Top and bottom edge of the stage.
    pub stage: [f32; 2],
}

impl Default for Uniforms {
    /// Dark and adrift; the first step puts everything in its place.
    fn default() -> Self {
        Self {
            ltr: false,
            ends: [[0.0; 2]; BUNDLES],
            phase: [0.2, 0.6, 1.1, 1.7],
            cut: [0.0; BUNDLES],
            lit: [0.0; BUNDLES],
            hot: [0.0; BUNDLES],
            flow: [0.0; BUNDLES],
            rush: [0.0; BUNDLES],
            ink: [LOOSE; BUNDLES],
            loose: LOOSE,
            wave: [-1.0; BUNDLES],
            calm: [0.0; 4],
            tags: [[0.0; 4]; PLACES],
            rev: 0.0,
            free: [1.0; BUNDLES],
            leave: [0.0; BUNDLES],
            tau: 0.0,
            slack: [1.0; BUNDLES],
            stage: [0.0; 2],
        }
    }
}
