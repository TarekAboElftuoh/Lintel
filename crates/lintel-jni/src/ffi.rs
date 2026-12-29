//! The unsafe edges: the panic guard, direct buffers and file descriptors.

use std::fs::File;
use std::panic::{AssertUnwindSafe, catch_unwind};

use jni::objects::JByteBuffer;
use jni::{Env, EnvUnowned, Outcome, jni_sig, jni_str};
use zeroize::Zeroizing;

/// Runs one entrypoint. A panic, error or `None` gives `fallback`, with no Java
/// exception left pending; nothing unwinds into the JVM.
pub fn guard<'local, T: Copy>(
    env: &mut EnvUnowned<'local>,
    fallback: T,
    body: impl FnOnce(&mut Env<'local>) -> Option<T>,
) -> T {
    boundary(fallback, || {
        let outcome = env.with_env(|env| -> jni::errors::Result<Option<T>> {
            // Caught here, while the environment can still be cleared.
            let result = boundary(None, || body(env));
            if env.exception_check() {
                env.exception_clear();
            }
            Ok(result)
        });
        match outcome.into_outcome() {
            Outcome::Ok(Some(value)) => value,
            _ => fallback,
        }
    })
}

/// The outermost catch: a panic in `body`, or in `jni` itself, is `fallback`.
pub fn boundary<T>(fallback: T, body: impl FnOnce() -> T) -> T
where
    T: Copy,
{
    catch_unwind(AssertUnwindSafe(body)).unwrap_or(fallback)
}

/// `offset..offset + length` within `capacity`, or `None`.
pub fn range(capacity: usize, offset: i32, length: i32) -> Option<(usize, usize)> {
    let offset = usize::try_from(offset).ok()?;
    let length = usize::try_from(length).ok()?;
    (offset.checked_add(length)? <= capacity).then_some((offset, length))
}

/// A checked window into a direct buffer, valid only during the current call.
pub struct Window {
    start: *mut u8,
    pub len: usize,
}

impl Window {
    /// Copies nothing; see [`Window::read`].
    pub fn new(env: &Env, buffer: &JByteBuffer, offset: i32, length: i32) -> Option<Self> {
        // Both fail for a null or non-direct buffer.
        let base = env.get_direct_buffer_address(buffer).ok()?;
        let capacity = env.get_direct_buffer_capacity(buffer).ok()?;
        let (offset, len) = range(capacity, offset, length)?;
        if base.is_null() {
            return None;
        }
        // SAFETY: `offset <= capacity`, so this stays within the buffer.
        let start = unsafe { base.add(offset) };
        Some(Self { start, len })
    }

    /// As [`Window::new`], refusing a read-only buffer, which may be mapped
    /// without write access.
    pub fn writable(env: &mut Env, buffer: &JByteBuffer, offset: i32, length: i32) -> Option<Self> {
        let read_only = env
            .call_method(buffer, jni_str!("isReadOnly"), jni_sig!("()Z"), &[])
            .and_then(|v| v.z())
            .ok()?;
        if read_only {
            return None;
        }
        Self::new(env, buffer, offset, length)
    }

    /// Copies out at most `max` bytes: Java can write the memory, so no
    /// `&[u8]` is made over it.
    pub fn read(&self, max: usize) -> Zeroizing<Vec<u8>> {
        let mut out = Zeroizing::new(vec![0; self.len.min(max)]);
        // SAFETY: `start` has `len >= out.len()` readable bytes for the duration
        // of the JNI call that holds the buffer alive; `out` is freshly made.
        unsafe { std::ptr::copy_nonoverlapping(self.start, out.as_mut_ptr(), out.len()) };
        out
    }

    /// Writes at most `len` bytes. Only for a [`Window::writable`] window.
    pub fn write(&self, data: &[u8]) -> usize {
        let count = data.len().min(self.len);
        // SAFETY: `count <= len` writable bytes of a live direct buffer, which
        // cannot overlap Rust-owned `data`.
        unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), self.start, count) };
        count
    }
}

/// Takes ownership of a detached descriptor; dropping the file closes it.
/// Standard streams are never taken.
pub fn adopt_fd(fd: i32) -> Option<File> {
    #[cfg(unix)]
    if fd > 2 {
        use std::os::fd::{FromRawFd, OwnedFd};
        // SAFETY: `NativeBridge.openFd` detached `fd` for this call, so
        // nothing else owns or will close it.
        return Some(File::from(unsafe { OwnedFd::from_raw_fd(fd) }));
    }
    let _ = fd;
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_huge_window_copies_at_most_the_cap() {
        let mut big = vec![7u8; 1 << 20];
        let window = Window {
            start: big.as_mut_ptr(),
            len: big.len(),
        };
        let out: Zeroizing<Vec<u8>> = window.read(crate::bluetooth::CAPACITY);
        assert_eq!(out.len(), crate::bluetooth::CAPACITY);
        assert_eq!(window.read(usize::MAX).len(), big.len());
    }

    #[test]
    fn stdio_is_never_adopted() {
        for fd in [-1, 0, 1, 2] {
            assert!(adopt_fd(fd).is_none());
        }
    }
}
