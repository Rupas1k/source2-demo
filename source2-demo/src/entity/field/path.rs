/// Numeric components of one serializer field.
///
/// The layout is private. `fields!` descriptors compare these components after
/// resolving a path against a class, which keeps send nodes and wildcards
/// consistent with readers.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct FieldPath {
    pub(crate) path: [u16; 7],
    pub(crate) last: u8,
}

impl Default for FieldPath {
    #[inline]
    fn default() -> Self {
        FieldPath {
            path: [u16::MAX, 0, 0, 0, 0, 0, 0],
            last: 0,
        }
    }
}

impl FieldPath {
    #[inline]
    pub(crate) fn last_index(&self) -> usize {
        usize::from(self.last)
    }

    #[inline]
    pub(crate) fn as_slice(&self) -> &[u16] {
        &self.path[..=self.last_index()]
    }

    #[inline]
    pub(crate) fn push(&mut self, val: u16) {
        self.last += 1;
        self.path[self.last_index()] = val;
    }

    #[inline]
    pub(crate) fn pop(&mut self, n: usize) {
        self.last -= n as u8;
    }

    #[inline]
    pub(crate) fn inc(&mut self, n: usize, val: u16) {
        self.path[n] = self.path[n].wrapping_add(val)
    }

    #[inline]
    pub(crate) fn sub(&mut self, n: usize, val: u16) {
        self.path[n] = self.path[n].wrapping_sub(val)
    }

    #[inline]
    pub(crate) fn inc_curr(&mut self, val: u16) {
        self.inc(self.last_index(), val);
    }
}

/// Slots recorded while resolving a declared path.
///
/// Bit `n` is set when component `n` is a wildcard. A resolved path has at
/// most seven components, so the bit index fits in a `u8`.
#[derive(Clone, Copy, Default)]
pub(crate) struct WildcardMask(u8);

impl WildcardMask {
    #[inline]
    pub(crate) fn record(&mut self, slot: u8) {
        debug_assert!(slot < 8);
        self.0 |= 1u8 << slot;
    }

    #[inline]
    pub(crate) fn contains(self, slot: u8) -> bool {
        self.0 & (1u8 << slot) != 0
    }

    /// Drop the root component. Selection inserts `path[1..]`.
    #[cfg(feature = "entity-field-selection")]
    #[inline]
    pub(crate) fn without_root(self) -> Self {
        Self(self.0 >> 1)
    }
}

/// One component of a path declared by `fields!`.
#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct Segment<'a> {
    pub(crate) text: &'a str,
    pub(crate) index: Option<u16>,
    pub(crate) wildcard: bool,
}

/// A resolved declaration with one wildcard bit per numeric component.
#[derive(Clone, Copy)]
pub(crate) struct FieldPattern {
    pub(crate) path: FieldPath,
    pub(crate) wildcards: WildcardMask,
}

impl FieldPattern {
    #[inline]
    pub(crate) fn matches(self, components: &[u16]) -> bool {
        let expected = self.path.as_slice();
        expected.len() == components.len()
            && expected
                .iter()
                .zip(components)
                .enumerate()
                .all(|(slot, (a, b))| self.wildcards.contains(slot as u8) || a == b)
    }
}
