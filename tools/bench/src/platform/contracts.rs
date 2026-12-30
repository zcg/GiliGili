use crate::core::metrics::{ProcessIdentity, ProcessSample};
use anyhow::Result;

#[derive(Debug)]
pub struct ProcessTree {
    pub roots: Vec<ProcessIdentity>,
    pub members: Vec<ProcessIdentity>,
}

pub trait ProcessTreeSampler {
    fn observe(&mut self) -> Result<ProcessTree>;
    fn sample(&self, tree: &ProcessTree) -> Vec<ProcessSample>;
}
