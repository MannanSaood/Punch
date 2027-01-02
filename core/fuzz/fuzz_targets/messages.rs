//! Nothing that another device sends may cause a panic. The first byte chooses
//! what the rest is read as, which finds more in the same time.
#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let Some((kind, data)) = data.split_first() else {
        return;
    };
    match kind % 6 {
        0 => punch_core::devices::reach::fuzz_messages(data),
        1 => punch_core::devices::terminal::fuzz_frames(data),
        2 => punch_core::devices::remote::fuzz_actions(data),
        3 => punch_core::devices::tv::fuzz_tv(data),
        4 => punch_core::devices::phone::fuzz_phone(data),
        _ => punch_core::peer::fuzz_introductions(data),
    }
});
