//! Targets without a metrics backend report nothing.
use super::{Machine, Process};

pub(super) struct Backend;

impl Backend {
    pub(super) fn new() -> Self {
        Self
    }
    pub(super) fn machine(&mut self) -> Machine {
        Machine::default()
    }
    pub(super) fn processes(&mut self) -> Vec<Process> {
        Vec::new()
    }
    pub(super) fn process(&mut self, _pid: u32) -> Option<Process> {
        None
    }
}
