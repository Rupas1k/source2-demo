//! Reusable property declarations for entity reads and selective parsing.

use crate::entity::field::{FieldPath, Serializer};
use crate::{Class, Entity, FieldValue};
use std::any::{Any, TypeId};
use std::rc::{Rc, Weak};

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

// Exported through __paths for fields! expansions in downstream crates.
#[doc(hidden)]
pub trait FieldSet: Sized {
    const COMPILED: &'static [&'static [Segment<'static>]];

    fn new(class: &Class) -> Self;
}

#[derive(Clone, Debug)]
#[doc(hidden)]
pub struct ResolvedField<const N: usize> {
    class_id: i32,
    serializer: Weak<Serializer>,
    path: FieldPath,
    slots: [u8; N],
}

impl<const N: usize> ResolvedField<N> {
    pub fn resolve(class: &Class, parts: &[Segment]) -> Option<Self> {
        let (path, slots) = class.serializer.resolve(parts.iter().copied())?;
        Some(Self {
            class_id: class.id,
            serializer: Rc::downgrade(&class.serializer),
            path,
            slots,
        })
    }

    #[inline]
    pub fn read<'a, T>(&self, entity: &'a Entity, indices: [usize; N]) -> Option<T>
    where
        &'a FieldValue: TryInto<T>,
    {
        if entity.class.id != self.class_id
            || Rc::as_ptr(&entity.class.serializer) != self.serializer.as_ptr()
        {
            return None;
        }
        let mut path = self.path;
        for (slot, index) in self.slots.into_iter().zip(indices) {
            path.path[usize::from(slot)] = index.try_into().ok()?;
        }
        entity.state.get_value(&path)?.try_into().ok()
    }
}

impl Class {
    /// Resolve `T` once for this class and replay. Later calls return the same paths.
    #[doc(hidden)]
    #[inline]
    pub fn cached_field_set<T: FieldSet + 'static>(&self) -> Rc<T> {
        let id = TypeId::of::<T>();
        if let Some(fields) = self.field_set(id) {
            return fields;
        }
        // `T::new` may resolve other sets. Release the cache before calling it.
        let created = Rc::new(T::new(self));
        let mut sets = self.field_sets.borrow_mut();
        if let Some(fields) = cached::<T>(&sets, id) {
            return fields;
        }
        sets.push((id, Box::new(Rc::clone(&created))));
        created
    }

    fn field_set<T: FieldSet + 'static>(&self, id: TypeId) -> Option<Rc<T>> {
        cached(self.field_sets.borrow().as_slice(), id)
    }
}

fn cached<T: 'static>(sets: &[(TypeId, Box<dyn Any>)], id: TypeId) -> Option<Rc<T>> {
    sets.iter().find_map(|(stored, value)| {
        if *stored == id {
            value.downcast_ref::<Rc<T>>().map(Rc::clone)
        } else {
            None
        }
    })
}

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
/// }
/// ```
///
/// `HeroFields::get(entity)` resolves each path once per class and returns a reader bound
/// to that entity. The cache lives on the class and is dropped with the replay. Index
/// arguments follow the wildcard order. The entity itself is not passed again.
/// The generated type and its bound accessors share the declared visibility.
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
/// updates.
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
