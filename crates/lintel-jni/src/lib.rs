//! `liblintel_jni`: the native half of `online.ta13.lintel.NativeBridge`.
//!
//! One session is one paired peer and one engine, or one pairing screen.
//! Kotlin holds an opaque, never-reused id. `codec` defines the config and
//! command bytes, `events` the event bytes.
#![deny(unsafe_code)]

#[allow(unsafe_code)]
mod bind;
mod bluetooth;
mod codec;
mod context;
mod dispatch;
mod events;
#[allow(unsafe_code)]
mod exports;
mod fds;
#[allow(unsafe_code)]
mod ffi;
mod keys;
mod listen;
mod notices;
mod pairing;
mod poll;
mod reader;
mod session;
mod spool;
mod table;
mod usb;
#[allow(unsafe_code)]
mod update;
#[cfg(test)]
mod tests;
