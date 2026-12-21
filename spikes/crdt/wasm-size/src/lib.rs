//! Size probe: each feature builds a 100-element document (map records with a text
//! label), exports a snapshot, loads it into a second document, applies an
//! incremental update and runs one undo, so the linker keeps the code a client needs.

#[cfg(feature = "loro")]
mod with_loro;
#[cfg(feature = "yrs")]
mod with_yrs;
#[cfg(feature = "automerge")]
mod with_automerge;

#[no_mangle]
pub extern "C" fn run(seed: u32) -> usize {
    let mut total = seed as usize;
    #[cfg(feature = "loro")]
    {
        total += with_loro::run(seed);
    }
    #[cfg(feature = "yrs")]
    {
        total += with_yrs::run(seed);
    }
    #[cfg(feature = "automerge")]
    {
        total += with_automerge::run(seed);
    }
    total
}
