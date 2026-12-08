//! How many lib tests at once hold a GPU device.

use std::cell::RefCell;
use std::sync::{Condvar, Mutex, PoisonError};

/// The tests at once that may hold a device on a discrete adapter, whose
/// memory is its own, so the devices of tests running side by side share it
/// alone. A test's Renderer at the Budgets' capacities reserves 552.5 MiB of
/// it, and a test of the world raises the RTX 2070 SUPER's use by up to
/// 4,618 MiB. There, the least memory among the adapters the lib tests run on,
/// twelve tests at once ran out of its 8 GB under Vulkan and DX12, while six
/// ran beside the Goldens test without, and as fast. An integrated adapter,
/// as the M4 Pro's is, and a CPU one, as lavapipe is, share the system's
/// memory, so their tests hold devices as many at once as libtest runs.
const DISCRETE_ADAPTER_TEST_DEVICES: usize = 6;

/// The tests holding a device now.
static HOLDERS: Mutex<usize> = Mutex::new(0);

/// Notified each time a test stops holding a device.
static RELEASED: Condvar = Condvar::new();

thread_local! {
    /// This thread's hold, kept until the thread exits: libtest runs each
    /// test on a thread of its own, so a test holds once, however many
    /// devices it makes, and never waits on a hold of its own.
    static HOLD: RefCell<Option<Hold>> = const { RefCell::new(None) };
}

/// Waits, on a discrete adapter, until fewer than
/// `DISCRETE_ADAPTER_TEST_DEVICES` tests hold a device, then holds one for
/// the calling test until it ends. On any other adapter it returns at once.
pub(super) fn hold_for_this_test(adapter: &wgpu::AdapterInfo) {
    if adapter.device_type != wgpu::DeviceType::DiscreteGpu {
        return;
    }
    HOLD.with(|hold| {
        hold.borrow_mut().get_or_insert_with(Hold::wait);
    });
}

/// One test's share of the discrete adapter's test devices.
struct Hold;

impl Hold {
    fn wait() -> Self {
        let mut holders = HOLDERS.lock().unwrap_or_else(PoisonError::into_inner);
        while *holders >= DISCRETE_ADAPTER_TEST_DEVICES {
            holders = RELEASED
                .wait(holders)
                .unwrap_or_else(PoisonError::into_inner);
        }
        *holders += 1;
        Hold
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        *HOLDERS.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
        RELEASED.notify_one();
    }
}
