//! Ordered delivery to the data port: one FIFO. Each `later(data, delay)` queues the block and
//! starts a timer; each timer, when it fires, delivers the *oldest* block still queued, so blocks
//! reach the client in the order they were queued whatever their delays.

use std::collections::{BinaryHeap, VecDeque};
use std::cmp::Reverse;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use verityrf_audio::now;

#[derive(Default)]
struct Q {
    data: VecDeque<Vec<u8>>,
    /// Timer due times (ms since the epoch, for ordering).
    due: BinaryHeap<Reverse<u64>>,
    stop: bool,
}

pub struct Deliverer {
    q: Arc<(Mutex<Q>, Condvar)>,
}

impl Deliverer {
    /// `sink` is called with each block, in queue order, on the deliverer's thread.
    pub fn new(mut sink: impl FnMut(Vec<u8>) + Send + 'static) -> Self {
        let q: Arc<(Mutex<Q>, Condvar)> = Arc::default();
        let q2 = q.clone();
        thread::Builder::new().name("verityrf-deliver".into()).spawn(move || {
            let (m, c) = &*q2;
            let mut g = m.lock().unwrap();
            loop {
                if g.stop {
                    return;
                }
                let t = (now() * 1e6) as u64;
                match g.due.peek() {
                    Some(&Reverse(d)) if d <= t => {
                        g.due.pop();
                        if let Some(block) = g.data.pop_front() {
                            drop(g);
                            sink(block);
                            g = m.lock().unwrap();
                        }
                    }
                    Some(&Reverse(d)) => {
                        g = c.wait_timeout(g, Duration::from_micros(d - t)).unwrap().0;
                    }
                    None => {
                        g = c.wait(g).unwrap();
                    }
                }
            }
        }).expect("deliver thread");
        Self { q }
    }

    /// Deliver `data` after `delay` s, behind everything queued before it.
    pub fn later(&self, data: Vec<u8>, delay: f64) {
        let (m, c) = &*self.q;
        let mut g = m.lock().unwrap();
        g.data.push_back(data);
        g.due.push(Reverse(((now() + delay.max(0.0)) * 1e6) as u64));
        c.notify_all();
    }

    /// Blocks queued and not yet delivered.
    pub fn pending(&self) -> usize {
        self.q.0.lock().unwrap().data.len()
    }
}

impl Drop for Deliverer {
    fn drop(&mut self) {
        self.q.0.lock().unwrap().stop = true;
        self.q.1.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fifo_whatever_the_delays() {
        let got = Arc::new(Mutex::new(Vec::new()));
        let g2 = got.clone();
        let d = Deliverer::new(move |b| g2.lock().unwrap().push((b, now())));
        let t0 = now();
        d.later(vec![1], 0.15);
        d.later(vec![2], 0.0);
        d.later(vec![3], 0.1);
        thread::sleep(Duration::from_millis(250));
        let g = got.lock().unwrap();
        let order: Vec<u8> = g.iter().map(|(b, _)| b[0]).collect();
        assert_eq!(order, vec![1, 2, 3]);
        // the first delivery when the earliest timer fires (0.0), the last at 0.15
        assert!(g[0].1 - t0 < 0.03);
        assert!((g[2].1 - t0 - 0.15).abs() < 0.03);
    }
}
