//! In-process adapter for the existing studio, linked into the Blood executable.
//! No buffers, secrets or command-line strings cross this ABI.
#[cfg(not(test))]
#[path = "../../src/main.rs"]
mod studio;

#[cfg(not(test))]
#[no_mangle]
pub extern "C" fn myna_studio_run() -> u8 {
    mini_bunshinkyoku::air::use_embedded_sender();
    match std::panic::catch_unwind(studio::main) {
        Ok(()) => 0,
        Err(_) => 1,
    }
}
