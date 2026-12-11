#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// `ALLOCATOR`: mimalloc, the allocator every allocation of the app goes through.
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// `PURGE_DELAY`: mimalloc's option `15`, how long it holds freed memory from the system.
const PURGE_DELAY: libmimalloc_sys::mi_option_t = 15;

fn main() {
    // `-1`: freed memory stays with mimalloc for the allocations after.
    unsafe { libmimalloc_sys::mi_option_set(PURGE_DELAY, -1) };
    readinglog_desktop::app::run();
}
