//! Timing tokens for visual feedback. They never drive musical clocks.

pub const TOOLTIP_DELAY: f32 = 0.250;
pub const TOOLTIP_GRACE: f32 = 0.400;
pub const TOOLTIP_IN: f32 = 0.100;
pub const TOOLTIP_OUT: f32 = 0.075;
pub const HOVER: f32 = 0.120;
pub const PRESS: f32 = 0.080;
pub const SELECTION: f32 = 0.150;
pub const POPUP: f32 = TOOLTIP_IN;
pub const SIDEBAR: f32 = 0.200;
/// Notes light instantly and fade slowly, so each onset reads as a flash.
pub const NOTE_RELEASE: f32 = 0.400;
