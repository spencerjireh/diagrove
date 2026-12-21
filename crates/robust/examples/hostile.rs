//! Prints the hostile document that `synth::from_bytes` builds from a list of byte
//! values, to turn a failing property-test input into a file:
//!
//!   cargo run -p diagrove-robust --example hostile -- 3,17,250,9 > repro.drawio

fn main() {
    let arg = std::env::args().nth(1).unwrap_or_default();
    let bytes: Vec<u8> = arg
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|v| v.parse().ok())
        .collect();
    print!("{}", diagrove_robust::synth::from_bytes(&bytes));
}
