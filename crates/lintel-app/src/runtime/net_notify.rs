//! Windows IP Helper hot-plug notifications (`NotifyUnicastIpAddressChange` +
//! `NotifyIpInterfaceChange`), with safe cancellation off the callback thread.

use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

/// Safety-net scan when OS change callbacks are active (blueprint §1.7).
pub(crate) const SAFETY_SCAN: Duration = Duration::from_secs(30);
/// Fallback polling interval if OS notifications are unavailable.
pub(crate) const FALLBACK_SCAN: Duration = Duration::from_secs(3);
/// Coalesces bursts of adapter/address callbacks before re-enumerating.
pub(crate) const DEBOUNCE: Duration = Duration::from_millis(50);

/// Waits for an OS network/USB interface change or the safety-net timeout.
pub(crate) struct Waiter {
    #[cfg(windows)]
    rx: mpsc::Receiver<()>,
    #[cfg(windows)]
    handles: Vec<win::Registration>,
}

impl Waiter {
    pub(crate) fn new() -> Self {
        #[cfg(windows)]
        {
            let (tx, rx) = mpsc::sync_channel(1);
            let handles = win::register(tx);
            Self { rx, handles }
        }
        #[cfg(not(windows))]
        Self {}
    }

    /// Blocks until a network event (plus debounce) or the safety timeout fires.
    pub(crate) fn wait(&self) {
        #[cfg(windows)]
        {
            let timeout = if self.handles.is_empty() { FALLBACK_SCAN } else { SAFETY_SCAN };
            match self.rx.recv_timeout(timeout) {
                Ok(()) => {
                    let until = Instant::now() + DEBOUNCE;
                    while let Some(left) = until.checked_duration_since(Instant::now()) {
                        if matches!(self.rx.recv_timeout(left), Err(RecvTimeoutError::Timeout)) {
                            break;
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => std::thread::sleep(FALLBACK_SCAN),
            }
        }
        #[cfg(not(windows))]
        std::thread::sleep(FALLBACK_SCAN);
    }
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::sync::Arc;
    use std::sync::mpsc::SyncSender;

    use windows::Win32::Foundation::{HANDLE, NO_ERROR};
    use windows::Win32::NetworkManagement::IpHelper::{
        CancelMibChangeNotify2, MIB_IPINTERFACE_ROW, MIB_NOTIFICATION_TYPE,
        MIB_UNICASTIPADDRESS_ROW, NotifyIpInterfaceChange, NotifyUnicastIpAddressChange,
    };
    use windows::Win32::Networking::WinSock::AF_UNSPEC;

    pub(super) struct Registration {
        handle: HANDLE,
        ctx: *const SyncSender<()>,
    }

    // SAFETY: `Registration` lives on the single `lintel-net-scan` thread and
    // cancels the Windows handle before reclaiming `ctx`.
    unsafe impl Send for Registration {}

    impl Drop for Registration {
        fn drop(&mut self) {
            // SAFETY: Called on the watcher thread (never inside an OS callback,
            // which would deadlock). `CancelMibChangeNotify2` waits for any
            // running callback to finish before returning, so reclaiming `Arc`
            // afterwards cannot use-after-free.
            unsafe {
                let _ = CancelMibChangeNotify2(self.handle);
                drop(Arc::from_raw(self.ctx));
            }
        }
    }

    unsafe extern "system" fn on_unicast(
        ctx: *const c_void,
        _row: *const MIB_UNICASTIPADDRESS_ROW,
        _kind: MIB_NOTIFICATION_TYPE,
    ) {
        signal(ctx);
    }

    unsafe extern "system" fn on_iface(
        ctx: *const c_void,
        _row: *const MIB_IPINTERFACE_ROW,
        _kind: MIB_NOTIFICATION_TYPE,
    ) {
        signal(ctx);
    }

    fn signal(ctx: *const c_void) {
        if ctx.is_null() {
            return;
        }
        // SAFETY: `ctx` is an `Arc<SyncSender<()>>` kept alive until after
        // `CancelMibChangeNotify2` returns in `Registration::drop`.
        let tx = unsafe { &*(ctx as *const SyncSender<()>) };
        let _ = tx.try_send(());
    }

    pub(super) fn register(tx: SyncSender<()>) -> Vec<Registration> {
        let shared = Arc::new(tx);
        let mut regs = Vec::with_capacity(2);

        let ctx1 = Arc::into_raw(Arc::clone(&shared));
        let mut h1 = HANDLE::default();
        // SAFETY: Valid callback, context pointer, and output handle.
        let rc1 = unsafe {
            NotifyUnicastIpAddressChange(AF_UNSPEC, Some(on_unicast), Some(ctx1.cast()), false, &mut h1)
        };
        if rc1 == NO_ERROR && !h1.is_invalid() {
            regs.push(Registration { handle: h1, ctx: ctx1 });
        } else {
            // SAFETY: Registration failed, so Windows will never invoke the callback.
            unsafe { drop(Arc::from_raw(ctx1)) };
        }

        let ctx2 = Arc::into_raw(shared);
        let mut h2 = HANDLE::default();
        // SAFETY: Valid callback, context pointer, and output handle.
        let rc2 = unsafe {
            NotifyIpInterfaceChange(AF_UNSPEC, Some(on_iface), Some(ctx2.cast()), false, &mut h2)
        };
        if rc2 == NO_ERROR && !h2.is_invalid() {
            regs.push(Registration { handle: h2, ctx: ctx2 });
        } else {
            // SAFETY: Registration failed, so Windows will never invoke the callback.
            unsafe { drop(Arc::from_raw(ctx2)) };
        }

        regs
    }
}
