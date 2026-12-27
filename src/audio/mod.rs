//! Native audio sequencing, synthesis and device output.
mod performance;
pub mod repeats;

pub mod amp;
mod articulation;
pub mod bank;
pub mod device;
pub mod sequence;
pub mod synth;

pub mod practice;
pub mod preview;
#[cfg(test)]
mod tests;
