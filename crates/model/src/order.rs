//! Order keys: strings that sort bytewise and always leave room for another key
//! between any two (fractional indexing). A page keeps its elements in one sequence
//! sorted by key, which is both document order and z-order; inserting or moving an
//! element writes one key and never renumbers its neighbours, so concurrent inserts
//! do not conflict (docs/specs/03-document-model.md, "IDs and ordering").
//!
//! A key is a non-empty string over `0-9A-Za-z` that does not end in `0`. Read as a
//! base-62 fraction, `between` returns a value strictly between its arguments.

const DIGITS: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
const BASE: usize = 62;

fn digit(b: u8) -> Option<usize> {
    match b {
        b'0'..=b'9' => Some((b - b'0') as usize),
        b'A'..=b'Z' => Some((b - b'A') as usize + 10),
        b'a'..=b'z' => Some((b - b'a') as usize + 36),
        _ => None,
    }
}

/// True for a well-formed key.
pub fn is_valid(key: &str) -> bool {
    !key.is_empty() && !key.ends_with('0') && key.bytes().all(|b| digit(b).is_some())
}

/// A key strictly between `lo` and `hi`. `None` for `lo` means "before everything",
/// for `hi` "after everything". Returns `None` when the arguments are not valid keys
/// or not in order (`lo >= hi`).
pub fn between(lo: Option<&str>, hi: Option<&str>) -> Option<String> {
    if lo.is_some_and(|k| !is_valid(k)) || hi.is_some_and(|k| !is_valid(k)) {
        return None;
    }
    if let (Some(lo), Some(hi)) = (lo, hi) {
        if lo >= hi {
            return None;
        }
    }
    let lo = lo.unwrap_or("").as_bytes();
    let hi = hi.map(str::as_bytes);
    let mut out = Vec::new();
    let mut i = 0;
    // `hi` constrains the result only while the result is still equal to its prefix.
    let mut bounded = hi.is_some();
    loop {
        let a = lo.get(i).map_or(0, |&b| digit(b).unwrap_or(0));
        let b = match hi {
            Some(h) if bounded => h.get(i).map_or(0, |&b| digit(b).unwrap_or(0)),
            _ => BASE,
        };
        if b > a + 1 {
            // Room at this position: take the midpoint and stop.
            out.push(DIGITS[a + (b - a) / 2]);
            break;
        }
        out.push(DIGITS[a]);
        if b == a + 1 {
            // The result now sorts below `hi` whatever follows.
            bounded = false;
        }
        i += 1;
    }
    String::from_utf8(out).ok()
}

/// `n` keys in increasing order, all strictly between `lo` and `hi`, spread evenly so
/// later insertions between them stay short.
pub fn spread(lo: Option<&str>, hi: Option<&str>, n: usize) -> Option<Vec<String>> {
    let mut out = vec![String::new(); n];
    fn fill(lo: Option<&str>, hi: Option<&str>, out: &mut [String]) -> Option<()> {
        if out.is_empty() {
            return Some(());
        }
        let mid = out.len() / 2;
        let key = between(lo, hi)?;
        let (left, rest) = out.split_at_mut(mid);
        let (slot, right) = rest.split_first_mut()?;
        fill(lo, Some(&key), left)?;
        fill(Some(&key), hi, right)?;
        *slot = key;
        Some(())
    }
    fill(lo, hi, &mut out)?;
    Some(out)
}

/// `n` keys in increasing order for a fresh sequence: fixed width, so a document of
/// `n` elements costs about `log62(n)` bytes of key per element.
pub fn initial(n: usize) -> Vec<String> {
    let mut width = 1;
    let mut capacity = BASE;
    // Leave every other slot free so the first insertions between neighbours stay
    // at the same width.
    while capacity <= 2 * n + 1 {
        width += 1;
        capacity *= BASE;
    }
    (0..n)
        .map(|i| {
            let mut v = 2 * i + 2;
            let mut buf = vec![b'0'; width];
            for slot in buf.iter_mut().rev() {
                *slot = DIGITS[v % BASE];
                v /= BASE;
            }
            while buf.last() == Some(&b'0') {
                buf.pop();
            }
            String::from_utf8(buf).unwrap_or_default()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn between_basics() {
        let a = between(None, None).unwrap();
        assert!(is_valid(&a));
        let b = between(Some(&a), None).unwrap();
        let c = between(None, Some(&a)).unwrap();
        assert!(c < a && a < b);
        let d = between(Some(&a), Some(&b)).unwrap();
        assert!(a < d && d < b);
        assert_eq!(between(Some("b"), Some("a")), None);
        assert_eq!(between(Some("a"), Some("a")), None);
        assert_eq!(between(Some("a0"), None), None);
        assert_eq!(between(Some("a-"), None), None);
        // Adjacent digits and prefixes.
        let e = between(Some("A"), Some("B")).unwrap();
        assert!("A" < e.as_str() && e.as_str() < "B");
        let f = between(Some("A"), Some("A1")).unwrap();
        assert!("A" < f.as_str() && f.as_str() < "A1", "{f}");
        let g = between(Some("Az"), Some("B")).unwrap();
        assert!("Az" < g.as_str() && g.as_str() < "B", "{g}");
        let h = between(None, Some("1")).unwrap();
        assert!(h.as_str() < "1" && is_valid(&h), "{h}");
    }

    #[test]
    fn initial_keys_are_sorted_and_valid() {
        for n in [0, 1, 2, 30, 31, 61, 62, 1000, 5002, 200_000] {
            let keys = initial(n);
            assert_eq!(keys.len(), n);
            assert!(keys.iter().all(|k| is_valid(k)), "n={n}");
            assert!(keys.windows(2).all(|w| w[0] < w[1]), "n={n}");
        }
        assert!(initial(5002).iter().all(|k| k.len() <= 3));
    }

    #[test]
    fn spread_fills_a_gap() {
        let keys = spread(Some("A"), Some("B"), 100).unwrap();
        assert!(keys.windows(2).all(|w| w[0] < w[1]));
        assert!(keys
            .iter()
            .all(|k| is_valid(k) && "A" < k.as_str() && k.as_str() < "B"));
        assert_eq!(spread(None, None, 0).unwrap().len(), 0);
    }

    fn key() -> impl Strategy<Value = String> {
        "[0-9A-Za-z]{0,6}[1-9A-Za-z]"
    }

    proptest! {
        #[test]
        fn between_is_strictly_between(a in key(), b in key()) {
            prop_assume!(a != b);
            let (lo, hi) = if a < b { (a, b) } else { (b, a) };
            let mid = between(Some(&lo), Some(&hi)).unwrap();
            prop_assert!(is_valid(&mid));
            prop_assert!(lo < mid && mid < hi, "{} {} {}", lo, mid, hi);
            let below = between(None, Some(&lo)).unwrap();
            prop_assert!(is_valid(&below) && below < lo);
            let above = between(Some(&hi), None).unwrap();
            prop_assert!(is_valid(&above) && above > hi);
        }

        /// Repeated insertion at one spot (the worst case) keeps working and keys
        /// grow slowly.
        #[test]
        fn repeated_insertion(front in any::<bool>(), n in 1usize..300) {
            let mut lo = "A".to_owned();
            let mut hi = "B".to_owned();
            for _ in 0..n {
                let mid = between(Some(&lo), Some(&hi)).unwrap();
                prop_assert!(lo < mid && mid < hi);
                if front { hi = mid } else { lo = mid }
            }
            prop_assert!(lo.len() <= n + 1 && hi.len() <= n + 1);
        }
    }
}
