//! One thread for every timer of a hub: items are handed to the sink when they fall due, in due
//! order (two due at the same time: in the order they were set). However many timers are set,
//! the queue uses one thread.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use verityrf_audio::now;

struct Entry<T> {
    /// Due time, µs since the epoch.
    due: u64,
    seq: u64,
    item: T,
}

impl<T> PartialEq for Entry<T> {
    fn eq(&self, o: &Self) -> bool {
        (self.due, self.seq) == (o.due, o.seq)
    }
}
impl<T> Eq for Entry<T> {}
impl<T> PartialOrd for Entry<T> {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl<T> Ord for Entry<T> {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        (self.due, self.seq).cmp(&(o.due, o.seq))
    }
}

struct Q<T> {
    heap: BinaryHeap<Reverse<Entry<T>>>,
    seq: u64,
    stop: bool,
}

pub struct TimerQueue<T> {
    q: Arc<(Mutex<Q<T>>, Condvar)>,
}

impl<T: Send + 'static> TimerQueue<T> {
    /// `sink` is called with each item when it falls due, on the queue's thread.
    pub fn new(mut sink: impl FnMut(T) + Send + 'static) -> Self {
        let q: Arc<(Mutex<Q<T>>, Condvar)> =
            Arc::new((Mutex::new(Q { heap: BinaryHeap::new(), seq: 0, stop: false }), Condvar::new()));
        let q2 = q.clone();
        thread::Builder::new().name("verityrf-timers".into()).spawn(move || {
            let (m, c) = &*q2;
            let mut g = m.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if g.stop {
                    return;
                }
                let t = (now() * 1e6) as u64;
                match g.heap.peek().map(|Reverse(e)| e.due) {
                    Some(d) if d <= t => {
                        let Reverse(e) = g.heap.pop().expect("peeked");
                        drop(g);
                        sink(e.item);
                        g = m.lock().unwrap_or_else(|e| e.into_inner());
                    }
                    Some(d) => {
                        g = c.wait_timeout(g, Duration::from_micros(d - t)).unwrap_or_else(|e| e.into_inner()).0;
                    }
                    None => {
                        g = c.wait(g).unwrap_or_else(|e| e.into_inner());
                    }
                }
            }
        }).expect("timer thread");
        Self { q }
    }

    /// Hand `item` to the sink `delay` s from now.
    pub fn after(&self, delay: f64, item: T) {
        let (m, c) = &*self.q;
        let mut g = m.lock().unwrap_or_else(|e| e.into_inner());
        g.seq += 1;
        let seq = g.seq;
        g.heap.push(Reverse(Entry { due: ((now() + delay.max(0.0)) * 1e6) as u64, seq, item }));
        c.notify_all();
    }

    /// Timers set and not yet due.
    pub fn pending(&self) -> usize {
        self.q.0.lock().unwrap_or_else(|e| e.into_inner()).heap.len()
    }
}

impl<T> Drop for TimerQueue<T> {
    fn drop(&mut self) {
        self.q.0.lock().unwrap_or_else(|e| e.into_inner()).stop = true;
        self.q.1.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn items_come_in_due_order_on_one_thread() {
        let (tx, rx) = mpsc::channel();
        let q = TimerQueue::new(move |i: u32| {
            let _ = tx.send((i, thread::current().id()));
        });
        q.after(0.15, 3);
        q.after(0.05, 1);
        q.after(0.10, 2);
        q.after(0.10, 22);
        let got: Vec<(u32, thread::ThreadId)> = (0..4).map(|_| rx.recv_timeout(Duration::from_secs(2)).unwrap()).collect();
        assert_eq!(got.iter().map(|g| g.0).collect::<Vec<_>>(), vec![1, 2, 22, 3]);
        assert!(got.iter().all(|g| g.1 == got[0].1), "one thread");
        assert_eq!(q.pending(), 0);
    }

    #[test]
    fn many_timers_need_no_more_threads() {
        let (tx, rx) = mpsc::channel();
        let q = TimerQueue::new(move |i: u32| {
            let _ = tx.send(i);
        });
        for i in 0..100_000 {
            q.after(30.0, i);
        }
        assert_eq!(q.pending(), 100_000);
        q.after(0.0, 7);
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), 7);
    }
}
