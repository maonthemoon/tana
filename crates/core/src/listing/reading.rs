//! 窓ごとの読み込み世代と, 読み込みスレッドに渡す取り消しの印.

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

#[derive(Default)]
pub struct ReadGeneration {
    number: usize,
    active: Option<ReadTicket>,
}

#[derive(Clone)]
pub struct ReadTicket {
    number: usize,
    cancelled: Arc<AtomicBool>,
}

impl ReadGeneration {
    pub fn begin(&mut self) -> ReadTicket {
        self.cancel();
        self.number += 1;
        let ticket = ReadTicket {
            number: self.number,
            cancelled: Arc::default(),
        };
        self.active = Some(ticket.clone());
        ticket
    }

    pub fn accepts(&self, number: usize) -> bool {
        self.active.as_ref().is_some_and(|active| active.number == number)
    }

    pub fn cancel(&mut self) {
        if let Some(active) = self.active.take() {
            active.cancelled.store(true, Ordering::Relaxed);
        }
    }
}

impl Drop for ReadGeneration {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl ReadTicket {
    pub fn number(&self) -> usize {
        self.number
    }

    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigating_discards_old_batches_and_cancels_their_reader() {
        let mut reads = ReadGeneration::default();
        let old = reads.begin();
        assert!(reads.accepts(old.number()));

        let current = reads.begin();
        assert!(old.cancelled());
        assert!(!reads.accepts(old.number()));
        assert!(!current.cancelled());
        assert!(reads.accepts(current.number()));

        reads.cancel();
        assert!(current.cancelled());
        assert!(!reads.accepts(current.number()));
    }

    #[test]
    fn closing_a_window_cancels_its_reader() {
        let ticket = {
            let mut reads = ReadGeneration::default();
            reads.begin()
        };
        assert!(ticket.cancelled());
    }
}
