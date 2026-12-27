//! A link runner written as straight-line async code over the event interface: every blocking
//! step (a transmission, a listening window, a wait, a DSP question) hands its action to the
//! engine and suspends until the engine's result event comes back. Host events that come
//! meanwhile go to the runner's `host_event`, which may end a listening window or a wait.

use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};

use crate::commands::{CleanDrop, QueueView};
use crate::iface::*;

pub(crate) enum In {
    Result(LinkEvent),
    Host(LinkEvent),
    Clean(CleanDrop),
}

#[derive(Default)]
pub(crate) struct Mail {
    pub now: f64,
    pub inbox: VecDeque<In>,
    pub out: Vec<LinkAction>,
    pub queue: QueueView,
    pub at_rest: bool,
}

#[derive(Clone, Default)]
pub(crate) struct Io(Arc<Mutex<Mail>>);

impl Io {
    pub fn lock(&self) -> MutexGuard<'_, Mail> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn now(&self) -> f64 {
        self.lock().now
    }
    pub fn emit(&self, a: LinkAction) {
        self.lock().out.push(a);
    }
}

/// What the runner is blocked on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BlockKind {
    Transmit,
    Listen,
    /// An event wait: any host event ends it.
    EventWait,
    /// A plain sleep: host events do not end it.
    Sleep,
    Ask,
}

/// A runner's side of the engine.
pub(crate) trait Driven: Send {
    fn io(&self) -> &Io;
    /// A host event while blocked on `kind`; true ends the block.
    fn host_event(&mut self, ev: LinkEvent, kind: BlockKind) -> bool;
    fn queue(&self) -> QueueView;
    fn clean(&mut self, d: CleanDrop);
    fn at_rest(&self) -> bool;
}

pub(crate) struct Block<'a, R: Driven> {
    r: &'a mut R,
    action: Option<LinkAction>,
    kind: BlockKind,
}

impl<R: Driven> Future for Block<'_, R> {
    /// The result event, or None when a host event ended the block.
    type Output = Option<LinkEvent>;

    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        if let Some(a) = this.action.take() {
            this.r.io().emit(a);
            this.publish();
            return Poll::Pending;
        }
        loop {
            let item = this.r.io().lock().inbox.pop_front();
            match item {
                None => {
                    this.publish();
                    return Poll::Pending;
                }
                Some(In::Result(ev)) if answers(this.kind, &ev) => return Poll::Ready(Some(ev)),
                Some(In::Result(ev)) => {
                    // the result of a block a host event ended: this block's own result follows
                    log::debug!("link machine: {ev:?} dropped while waiting on {:?}", this.kind);
                }
                Some(In::Host(ev)) => {
                    if this.r.host_event(ev, this.kind) {
                        return Poll::Ready(None);
                    }
                }
                Some(In::Clean(d)) => this.r.clean(d),
            }
        }
    }
}

impl<R: Driven> Block<'_, R> {
    fn publish(&self) {
        let q = self.r.queue();
        let rest = self.r.at_rest();
        let mut m = self.r.io().lock();
        m.queue = q;
        m.at_rest = rest;
    }
}

/// Whether `ev` is the result of an action of `kind`.
fn answers(kind: BlockKind, ev: &LinkEvent) -> bool {
    matches!((kind, ev),
             (BlockKind::Transmit, LinkEvent::Sent { .. })
             | (BlockKind::Listen, LinkEvent::Heard(_))
             | (BlockKind::EventWait | BlockKind::Sleep, LinkEvent::Waited)
             | (BlockKind::Ask, LinkEvent::Answer(_)))
}

pub(crate) fn block<R: Driven>(r: &mut R, a: LinkAction, kind: BlockKind) -> Block<'_, R> {
    Block { r, action: Some(a), kind }
}

/// Transmit and wait for it to have played: its (start, end) on the air.
pub(crate) async fn transmit<R: Driven>(r: &mut R, burst: BurstSpec, after_end: Option<f64>,
                                        lines: Vec<String>) -> (f64, f64) {
    match block(r, LinkAction::Transmit { burst, after_end, lines }, BlockKind::Transmit).await {
        Some(LinkEvent::Sent { start, end }) => (start, end),
        other => panic!("transmit answered {other:?}"),
    }
}

/// A listening window: what it heard, or None (nothing, or a host event ended it).
pub(crate) async fn hear<R: Driven>(r: &mut R, req: HearRequest) -> Option<Heard> {
    match block(r, LinkAction::Listen(req), BlockKind::Listen).await {
        Some(LinkEvent::Heard(h)) => h,
        None => None,
        Some(other) => panic!("listen answered {other:?}"),
    }
}

/// Wait until `until`; `kind` EventWait ends at a host event (true), Sleep does not.
pub(crate) async fn wait<R: Driven>(r: &mut R, until: f64, kind: BlockKind) -> bool {
    match block(r, LinkAction::Wait { until }, kind).await {
        Some(LinkEvent::Waited) => false,
        None => true,
        Some(other) => panic!("wait answered {other:?}"),
    }
}

pub(crate) async fn ask<R: Driven>(r: &mut R, q: DspQuery) -> DspAnswer {
    match block(r, LinkAction::Ask(q), BlockKind::Ask).await {
        Some(LinkEvent::Answer(a)) => a,
        other => panic!("ask answered {other:?}"),
    }
}

type Task = Pin<Box<dyn Future<Output = ()> + Send>>;

/// A `LinkMachine` over a runner task.
pub struct Machine {
    io: Io,
    task: Option<Task>,
}

impl Machine {
    pub(crate) fn new(io: Io, task: Task) -> Machine {
        Machine { io, task: Some(task) }
    }

    fn run(&mut self) {
        if let Some(t) = self.task.as_mut() {
            let mut cx = Context::from_waker(Waker::noop());
            if t.as_mut().poll(&mut cx).is_ready() {
                self.task = None;
                self.io.lock().at_rest = false;
            }
        }
    }
}

impl LinkMachine for Machine {
    fn on_event(&mut self, ev: LinkEvent, now: f64) -> Vec<LinkAction> {
        {
            let mut m = self.io.lock();
            m.now = now;
            match ev {
                LinkEvent::Start => {}
                LinkEvent::Sent { .. } | LinkEvent::Heard(_) | LinkEvent::Waited
                | LinkEvent::Answer(_) => m.inbox.push_back(In::Result(ev)),
                other => m.inbox.push_back(In::Host(other)),
            }
        }
        if self.task.is_some() {
            self.run();
        }
        let mut m = self.io.lock();
        m.inbox.clear();
        std::mem::take(&mut m.out)
    }

    fn queue(&self) -> QueueView {
        self.io.lock().queue.clone()
    }

    fn clean(&mut self, d: CleanDrop) {
        self.io.lock().inbox.push_back(In::Clean(d));
        self.run();
    }

    fn at_rest(&self) -> bool {
        self.task.is_some() && self.io.lock().at_rest
    }
}
