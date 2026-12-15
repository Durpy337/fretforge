//! Native audio sequencing, synthesis and device output.
pub mod repeats;

mod articulation;
pub mod bank;
pub mod device;
pub mod sequence;
pub mod synth;

pub mod practice;
pub mod preview;
#[cfg(test)]
mod tests;
