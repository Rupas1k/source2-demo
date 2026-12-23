//! Reusable property declarations for entity reads and selective parsing.

use crate::entity::field::Segment;

#[doc(hidden)]
pub type TrackedFields = (fn(&str) -> bool, &'static [&'static [Segment<'static>]]);

/// Declare reusable typed property readers for one entity class.
///
/// Each entry generates an accessor returning `Option<T>`. Declare one `usize`
/// parameter for each wildcard, from left to right. For example, `[player, slot]`
/// supplies two indices. Literal indices stay fixed and take no argument.
/// The macro splits literal paths at compile time and checks that each
/// wildcard has a corresponding parameter. Resolving field names against
/// the class schema still happens when the reader is constructed.
///
/// ```
/// use source2_demo::prelude::*;
///
/// fields! {
///     pub HeroFields {
///         health: i32 = "m_iHealth",
///         items[index]: usize = "m_hItems.*",
///     }
/// }
///
/// fn inspect(hero: &Entity) {
///     let fields = HeroFields::get(hero);
///     let health = fields.health();
///     let first_item = fields.items(0);
///     assert!(HeroFields::health.matches("m_iHealth"));
///     assert!(HeroFields::items.matches("m_hItems.0002"));
///     assert!(!HeroFields::items.matches("m_hItems.0002.owner"));
/// }
/// ```
///
/// `HeroFields::get(entity)` resolves each path once per class and returns a reader bound
/// to that entity. The cache lives on the class and is dropped with the replay. Index
/// arguments follow the wildcard order. The entity itself is not passed again.
/// Each declaration is also a [`crate::Field`] descriptor, for example
/// `HeroFields::health`. Use that descriptor as `field` on `#[on_field_update]`
/// and `#[rewrite_field]`. `any`, `all`, and `not` combine descriptors with
/// string predicates. The generated type and its bound accessors share the
/// declared visibility.
/// Accessors read current values. Missing properties, untracked
/// values, mismatched classes or replay schemas, absent indices and failed
/// conversions return `None`. For a name supplied at runtime, use
/// [`Entity::get_property`](crate::Entity::get_property).
///
/// With the `entity-field-selection` feature, the same declaration can select
/// state. Nested paths retain their ancestors and the requested children. A
/// wildcard selects every index at that level. A path ending at a structured
/// vector element such as `players.0003` or `players.*` retains all descendants
/// of the matching elements. The element has no scalar value, so its generated
/// accessor returns `None`. Use a child path such as `players.*.hp` to read a
/// value. Repeat the attribute to combine sets, or pass a list such as
/// `fields = [HeroFields, PositionFields]`. Tracking does not subscribe to
/// updates. An `#[on_field_update]` predicate does not limit decoded state
/// unless the observer also tracks fields.
///
/// ```
/// # #[cfg(feature = "entity-field-selection")]
/// # mod example {
/// use source2_demo::prelude::*;
/// fields! {
///     PlayerFields {
///         event_id[player, event]: u32 = "m_vecPlayerTeamData.*.m_vecPlayerEventData.*.m_iEventID",
///         suggested[player, slot]: i32 = "m_vecPlayerTeamData.*.m_nSuggestedHeroes.*",
///     }
/// }
/// fn read(resource: &Entity) {
///     let fields = PlayerFields::get(resource);
///     let event = fields.event_id(2, 0);
///     let suggestion = fields.suggested(2, 1);
/// }
/// struct Stats;
/// #[observer]
/// #[track_fields(class = "CDOTA_PlayerResource", fields = PlayerFields)]
/// impl Stats {}
/// # }
/// ```
#[macro_export]
macro_rules! fields {
    ($($tt:tt)*) => {
        $crate::__fields!($($tt)*);
    };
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
