#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct Segment<'a> {
    pub(crate) text: &'a str,
    pub(crate) index: Option<u16>,
    pub(crate) wildcard: bool,
}

#[doc(hidden)]
pub const fn segment_count(path: &str) -> usize {
    let mut i = 0;
    let mut count = 1;
    while i < path.len() {
        if path.as_bytes()[i] == b'.' {
            count += 1;
        }
        i += 1;
    }
    count
}

#[doc(hidden)]
pub const fn compile<const N: usize>(path: &'static str, indices: usize) -> [Segment<'static>; N] {
    assert!(N == segment_count(path), "incorrect component count");
    let mut parts = [Segment {
        text: "",
        index: None,
        wildcard: false,
    }; N];
    let mut count = 0;
    let mut wildcards = 0;
    let mut bytes = path.as_bytes();
    while count < N {
        let mut len = 0;
        let mut numeric = true;
        let mut number = 0u32;
        let mut wildcard = false;
        while len < bytes.len() && bytes[len] != b'.' {
            let b = bytes[len];
            if b == b'*' {
                wildcard = true;
            }
            if numeric && b.is_ascii_digit() {
                number = number * 10 + (b - b'0') as u32;
                if number > u16::MAX as u32 {
                    numeric = false;
                }
            } else {
                numeric = false;
            }
            len += 1;
        }
        assert!(len > 0, "empty field path component");
        if wildcard {
            assert!(
                len == 1 && count > 0,
                "expected a standalone wildcard index"
            );
            wildcards += 1;
        }
        // The boundary is either an ASCII dot or the end of the UTF-8 string.
        let (head, rest) = bytes.split_at(len);
        let Ok(text) = core::str::from_utf8(head) else {
            panic!("invalid UTF-8 field path");
        };
        parts[count] = Segment {
            text,
            wildcard,
            index: if numeric { Some(number as u16) } else { None },
        };
        count += 1;
        bytes = if rest.is_empty() {
            rest
        } else {
            rest.split_at(1).1
        };
    }
    assert!(
        indices == wildcards,
        "field parameters must match wildcard count"
    );
    parts
}
