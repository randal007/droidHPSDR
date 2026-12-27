//! VerityRF's host interface: VARA HF's (and VARA FM's) TCP command and data ports (and the KISS port), the command handling, ordered
//! delivery to the data port, the engine loop wiring audio, DSP and the link state machines,
//! and the status port: the web interface, a WebSocket and event stream of the engine's state,
//! and the `/api` endpoints the interface calls (HTTP, 8320 by default).

pub mod activity;
pub mod build_info;
pub mod client_gone;
pub mod commands;
pub mod protocol;
pub mod runner;

pub use commands::{Clean, EngineControl, EngineView, Host, HostOut, HostTimer};
pub mod config;
pub mod config_env;
pub mod deliver;
pub mod demo;
pub mod engine;
pub mod fault;
pub mod fm_engine;
pub mod hearing;
pub mod host_ws;
pub mod hub;
pub mod iface;
pub mod kiss;
pub mod lights;
pub mod linkinsight;
pub mod linkmeter;
pub mod linktest;
pub mod logfiles;
pub mod modem_dsp;
pub mod offset;
pub mod record;
pub mod rx_audio;
pub mod rx_file;
pub mod server;
pub mod steer;
pub mod status;
pub mod stub;
pub mod stuck;
pub mod system;
pub mod timers;
pub mod tools;
pub mod web;
pub mod webapi;
pub mod weak;
