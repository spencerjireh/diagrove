//! `.drawio` import on arbitrary bytes: must return `Ok` or `Err`, never panic or hang.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = diagrove_compat_drawio::import(data);
});
