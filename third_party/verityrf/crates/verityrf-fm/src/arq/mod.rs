//! The FM ARQ, without I/O: [`session::Session`] takes heard control frames and data
//! transmissions, host requests and the clock, and puts out transmissions, what the receiver
//! should listen for, and host events.

pub mod adapt;
pub mod digi;
pub mod link;
pub mod session;
pub mod text;
pub mod timing;

pub use session::{Config, CtrlIn, DataIn, FrameIn, Listen, Output, Session, State, Tx};

use crate::level::{Bandwidth, Record};

/// Time in 48 kHz samples.
pub type Time = i64;
pub const SECOND: Time = 48_000;

/// Compression of a link.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Compression {
    #[default]
    Off,
    Text,
    Files,
}

impl Compression {
    pub fn bits(self) -> u8 {
        match self {
            Compression::Off => 0,
            Compression::Text => 1,
            Compression::Files => 2,
        }
    }

    pub fn from_bits(b: u8) -> Self {
        match b {
            1 => Compression::Text,
            2 => Compression::Files,
            _ => Compression::Off,
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_uppercase().as_str() {
            "OFF" => Some(Compression::Off),
            "TEXT" | "ON" => Some(Compression::Text),
            "FILES" => Some(Compression::Files),
            _ => None,
        }
    }
}

/// The host's settings a session uses.
#[derive(Clone, Debug)]
pub struct HostSettings {
    pub mycalls: Vec<String>,
    /// CHAT ON (an idle link polls and stays up).
    pub chat: bool,
    /// Connect attempts.
    pub retries: u32,
    pub compression: Compression,
}

impl HostSettings {
    pub fn new(mycall: &str, retries: u32) -> Self {
        Self { mycalls: vec![mycall.into()], chat: false, retries, compression: Compression::Text }
    }

    pub fn primary_call(&self) -> String {
        self.mycalls.first().cloned().unwrap_or_default()
    }
}

/// What the session tells the host side.
#[derive(Clone, Debug, PartialEq)]
pub enum HostEvent {
    Connected { caller: String, answerer: String, vias: Vec<String>, bw: Bandwidth },
    Disconnected,
    UnableToConnect,
    TimedOut,
    Pending,
    CancelPending,
    Unencrypted,
    /// The link is registered (the calling station's registration).
    Registered(bool),
    /// Bytes still to send.
    Buffer(usize),
    Data(Vec<u8>),
    /// The link S/N in dB.
    Sn(f64),
    /// A good data frame of this record was received.
    RxFrame(Record),
    /// The peer sent QRT.
    QrtReceived,
    Log(String),
}
