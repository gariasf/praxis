//! How many of the lib tests' threads hold a GPU device at once.

use std::cell::RefCell;
use std::sync::{Condvar, Mutex, PoisonError};

/// The holds alive at once on a discrete adapter, whose memory is its own:
/// the devices of tests running side by side share it with nothing else.
/// Measured on the RTX 2070 SUPER, 8 GB, the least memory among the adapters
/// the lib tests run on: a test's Renderer at the Budgets' capacities
/// reserves 552.5 MiB of it (wgpu's allocator report, Vulkan), and a test of
/// the `world` Reference scene raises its use by up to 4,618 MiB
/// (`nvidia-smi`). Its twelve logical cores ran twelve tests at once out of
/// memory under Vulkan and DX12; with six holds the lib tests ran beside the
/// Goldens test without, and took no longer. A hold counts threads, not
/// bytes, so six fit only while the heaviest tests, the `world` ones, do not
/// hold most of them at once. An integrated adapter, as the M4 Pro's is, and
/// a CPU one, as lavapipe is, share the system's memory, so their tests take
/// no hold.
const DISCRETE_ADAPTER_HOLDS: usize = 6;

/// The holds alive now.
static HOLDS: Mutex<usize> = Mutex::new(0);

/// Notified each time a hold ends.
static HOLD_ENDED: Condvar = Condvar::new();

thread_local! {
    /// This thread's hold, kept until the thread exits. libtest runs each
    /// test on a thread of its own and joins it before counting the test
    /// done, so a test's thread holds once, however many devices it makes,
    /// and never waits on its own hold; a thread the test spawns to make a
    /// device takes a hold of its own.
    static THREAD_HOLD: RefCell<Option<Hold>> = const { RefCell::new(None) };
}

/// Waits, on a discrete adapter, until fewer than `DISCRETE_ADAPTER_HOLDS`
/// threads hold a share of its memory, then holds one for the calling thread
/// until it exits. On any other adapter, or with a hold already, it returns
/// at once.
pub(super) fn hold_for_this_thread(adapter: &wgpu::AdapterInfo) {
    if adapter.device_type != wgpu::DeviceType::DiscreteGpu {
        return;
    }
    THREAD_HOLD.with(|thread_hold| {
        thread_hold.borrow_mut().get_or_insert_with(Hold::take);
    });
}

/// One thread's share of a discrete adapter's memory.
struct Hold;

impl Hold {
    /// Waits until fewer than `DISCRETE_ADAPTER_HOLDS` holds are alive, then
    /// takes one.
    fn take() -> Self {
        let mut holds = HOLDS.lock().unwrap_or_else(PoisonError::into_inner);
        while *holds >= DISCRETE_ADAPTER_HOLDS {
            holds = HOLD_ENDED
                .wait(holds)
                .unwrap_or_else(PoisonError::into_inner);
        }
        *holds += 1;
        Hold
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        *HOLDS.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
        HOLD_ENDED.notify_one();
    }
}
