//! What a controlled computer shows is harmless, however it is cut into pieces.
#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    punch_core::devices::screen::fuzz_filter(data);
});
