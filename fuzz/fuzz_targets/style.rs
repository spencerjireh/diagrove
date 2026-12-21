//! Style strings: parse and print must round-trip exactly and no getter may panic.
#![no_main]

use libfuzzer_sys::fuzz_target;
use diagrove_style::{Color, ColorValue, Style};

fuzz_target!(|data: &[u8]| {
    let Ok(source) = std::str::from_utf8(data) else {
        return;
    };
    let mut style = Style::parse(source);
    assert_eq!(style.to_string(), source, "print(parse(s)) != s");

    let keys: Vec<String> = style.pairs().map(|(k, _)| k.to_owned()).collect();
    for key in keys.iter().take(16) {
        let _ = style.get(key);
        let _ = style.f64(key);
        let _ = style.f64_or(key, 1.0);
        let _ = style.flag(key, false);
        if let Some(value) = style.color(key) {
            let _ = value.resolve(Some(Color::BLACK));
        }
    }
    for token in style.tokens().take(16) {
        assert!(style.has_token(token));
        let _ = ColorValue::parse(token);
        let _ = Color::parse(token);
    }
    let _ = Color::parse(source);

    // `set` keeps the string parseable to the same thing. Keys and values holding
    // a separator cannot round-trip and are not valid arguments.
    if let Some(key) = keys.first() {
        if !key.contains(';') {
            style.set(key, "1");
            assert_eq!(style.get(key), Some("1"));
            let printed = style.to_string();
            assert_eq!(Style::parse(&printed), style);
        }
    }
});
