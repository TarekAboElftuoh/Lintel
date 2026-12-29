//! The symbols of `NativeBridge.kt`. Failure is 0 from `nativeStart`, null from
//! `nativePollEvent` and -1 elsewhere; no exception is thrown.

use std::ptr::null_mut;
use std::time::Duration;

use jni::EnvUnowned;
use jni::objects::{JByteArray, JByteBuffer, JClass};
use jni::sys::{jboolean, jbyteArray, jint, jlong};
use zeroize::Zeroizing;

use crate::ffi::{Window, adopt_fd, guard};
use crate::{bluetooth, poll, session};

const FAILURE: jint = -1;

/// A negative or zero `jlong` is no session; 0 is never issued.
fn id(handle: jlong) -> u64 {
    u64::try_from(handle).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_online_ta13_lintel_NativeBridge_nativeStart<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    config: JByteArray<'l>,
) -> jlong {
    guard(&mut env, 0, |env| {
        let bytes = Zeroizing::new(env.convert_byte_array(&config).ok()?);
        jlong::try_from(session::start(&bytes)).ok()
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_online_ta13_lintel_NativeBridge_nativeStop<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    handle: jlong,
) {
    guard(&mut env, (), |_| {
        session::stop(id(handle));
        Some(())
    });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_online_ta13_lintel_NativeBridge_nativeCommand<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    handle: jlong,
    command: JByteArray<'l>,
) -> jint {
    guard(&mut env, FAILURE, |env| {
        let bytes = Zeroizing::new(env.convert_byte_array(&command).ok()?);
        session::command(id(handle), &bytes).then_some(0)
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_online_ta13_lintel_NativeBridge_nativePollEvent<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    handle: jlong,
    timeout_ms: jint,
) -> jbyteArray {
    guard(&mut env, null_mut(), |env| {
        let timeout = Duration::from_millis(u64::try_from(timeout_ms).unwrap_or(0));
        let event = poll::poll(id(handle), timeout)?;
        Some(env.byte_array_from_slice(&event).ok()?.into_raw())
    })
}

/// With `write` false, holds file `file` of send request `transfer`; with it
/// true, saves the ready file there. The descriptor is ours once called.
#[unsafe(no_mangle)]
pub extern "system" fn Java_online_ta13_lintel_NativeBridge_nativeOpenFd<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    handle: jlong,
    transfer: jint,
    file: jint,
    fd: jint,
    write: jboolean,
) -> jint {
    // Adopted first, so that every way out closes it.
    let descriptor = adopt_fd(fd);
    guard(&mut env, FAILURE, |_| {
        let (transfer, file) = (transfer.cast_unsigned(), file.cast_unsigned());
        session::open_file(id(handle), transfer, file, descriptor?, write).then_some(0)
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_online_ta13_lintel_NativeBridge_nativeBluetoothReceived<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    handle: jlong,
    link: jint,
    buffer: JByteBuffer<'l>,
    offset: jint,
    length: jint,
) -> jint {
    guard(&mut env, FAILURE, |env| {
        // Nothing is copied until the session and link are known to exist.
        let window = Window::new(env, &buffer, offset, length)?;
        let data = || window.read(bluetooth::CAPACITY);
        let taken = bluetooth::received(id(handle), link.cast_unsigned(), data)?;
        jint::try_from(taken).ok()
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_online_ta13_lintel_NativeBridge_nativeBluetoothToSend<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    handle: jlong,
    link: jint,
    buffer: JByteBuffer<'l>,
    offset: jint,
    length: jint,
) -> jint {
    guard(&mut env, FAILURE, |env| {
        // Checked before any byte leaves the pipe.
        let window = Window::writable(env, &buffer, offset, length)?;
        let data = bluetooth::to_send(id(handle), link.cast_unsigned(), window.len)?;
        jint::try_from(window.write(&data)).ok()
    })
}
