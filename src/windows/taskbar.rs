use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use once_cell::sync::Lazy;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Shell::{
    ITaskbarList3, TaskbarList, TBPFLAG, TBPF_NOPROGRESS, TBPF_NORMAL
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_TASKBAR_UPDATE: u32 = WM_APP + 0x48;

struct TaskbarWrapper(ITaskbarList3);
// Only ever accessed from TASKBAR_THREAD_ID (the window's STA thread).
unsafe impl Send for TaskbarWrapper {}
unsafe impl Sync for TaskbarWrapper {}

static TASKBAR_LIST: Lazy<Mutex<Option<TaskbarWrapper>>> = Lazy::new(|| Mutex::new(None));

static TASKBAR_HWND: AtomicIsize = AtomicIsize::new(0);
static TASKBAR_THREAD_ID: AtomicU32 = AtomicU32::new(0);
// TBPFLAG is i32 under the hood
static CURRENT_STATE: AtomicI32 = AtomicI32::new(TBPF_NOPROGRESS.0);
static CURRENT_VALUE: AtomicU64 = AtomicU64::new(0);
static PENDING_STATE: AtomicI32 = AtomicI32::new(TBPF_NOPROGRESS.0);
static PENDING_VALUE: AtomicU64 = AtomicU64::new(0);
static PENDING_TOTAL: AtomicU64 = AtomicU64::new(0);
static PENDING_HAS_VALUE: AtomicBool = AtomicBool::new(false);
static PENDING_DIRTY: AtomicBool = AtomicBool::new(false);

fn get_hwnd() -> HWND {
    HWND(TASKBAR_HWND.load(Ordering::Acquire) as *mut _)
}

fn schedule_or_flush() {
    let hwnd = get_hwnd();
    if hwnd.0.is_null() {
        return;
    }
    let owner_tid = TASKBAR_THREAD_ID.load(Ordering::Acquire);
    if owner_tid != 0 && unsafe { GetCurrentThreadId() } == owner_tid {
        flush();
    } else if !PENDING_DIRTY.swap(true, Ordering::AcqRel) {
        let _ = unsafe { PostMessageW(Some(hwnd), WM_APP_TASKBAR_UPDATE, WPARAM(0), LPARAM(0)) };
    }
}

/// Applies the latest pending taskbar state/value on the window's STA thread.
pub fn flush() {
    if !crate::windows::capabilities::supports_taskbar_progress() {
        PENDING_DIRTY.store(false, Ordering::Release);
        return;
    }
    let owner_tid = TASKBAR_THREAD_ID.load(Ordering::Acquire);
    if owner_tid == 0 || unsafe { GetCurrentThreadId() } != owner_tid {
        return;
    }
    PENDING_DIRTY.store(false, Ordering::Release);
    let hwnd = get_hwnd();
    if hwnd.0.is_null() {
        return;
    }

    let state = TBPFLAG(PENDING_STATE.load(Ordering::Acquire));
    let has_value = PENDING_HAS_VALUE.swap(false, Ordering::AcqRel);
    let value = PENDING_VALUE.load(Ordering::Acquire);
    let total = PENDING_TOTAL.load(Ordering::Acquire);

    if let Ok(guard) = TASKBAR_LIST.lock() {
        if let Some(wrapper) = guard.as_ref() {
            let _ = unsafe { wrapper.0.SetProgressState(hwnd, state) };
            if has_value && total > 0 {
                let _ = unsafe { wrapper.0.SetProgressValue(hwnd, value, total) };
            }
        }
    }
}

pub fn init(hwnd: HWND) {
    if !crate::windows::capabilities::supports_taskbar_progress() {
        return;
    }
    TASKBAR_HWND.store(hwnd.0 as isize, Ordering::Release);
    TASKBAR_THREAD_ID.store(unsafe { GetCurrentThreadId() }, Ordering::Release);
    if let Ok(taskbar) = unsafe { CoCreateInstance::<_, ITaskbarList3>(&TaskbarList, None, CLSCTX_INPROC_SERVER) } {
        let _ = unsafe { taskbar.SetProgressState(hwnd, TBPF_NOPROGRESS) };
        if let Ok(mut guard) = TASKBAR_LIST.lock() {
            *guard = Some(TaskbarWrapper(taskbar));
        }
    }
}

pub fn set_progress_state(state: TBPFLAG) {
    if !crate::windows::capabilities::supports_taskbar_progress() {
        return;
    }
    if CURRENT_STATE.load(Ordering::Relaxed) == state.0 { return; }
    CURRENT_STATE.store(state.0, Ordering::Relaxed);
    PENDING_STATE.store(state.0, Ordering::Release);
    PENDING_HAS_VALUE.store(false, Ordering::Release);
    schedule_or_flush();
}

pub fn set_progress_value(completed: u64, total: u64) {
    if !crate::windows::capabilities::supports_taskbar_progress() {
        return;
    }
    if CURRENT_VALUE.load(Ordering::Relaxed) == completed
        && CURRENT_STATE.load(Ordering::Relaxed) == TBPF_NORMAL.0
    {
        return;
    }
    CURRENT_VALUE.store(completed, Ordering::Relaxed);
    CURRENT_STATE.store(TBPF_NORMAL.0, Ordering::Relaxed);
    PENDING_STATE.store(TBPF_NORMAL.0, Ordering::Release);
    PENDING_VALUE.store(completed, Ordering::Release);
    PENDING_TOTAL.store(total, Ordering::Release);
    PENDING_HAS_VALUE.store(true, Ordering::Release);
    schedule_or_flush();
}
