#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// `ALLOCATOR`: mimalloc, the allocator every allocation of the app goes through.
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() {
    readinglog_desktop::app::run();
}
