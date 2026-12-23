//! Reusable property declarations for entity reads and selective parsing.

use crate::entity::field::{FieldPath, Serializer};
use crate::{Class, Entity, FieldValue};
use std::cell::RefCell;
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

/// Resolved [`fields!`](crate::fields!) readers, cached by class ID and replay serializer.
///
/// Keep one cache per field set. Readers can be held across other lookups,
/// including when a new replay reuses a class ID.
pub struct ClassFields<T> {
    slots: RefCell<Vec<Option<CachedFields<T>>>>,
}

type CachedFields<T> = (Weak<Serializer>, Rc<T>);

impl<T> Clone for ClassFields<T> {
    fn clone(&self) -> Self {
        Self {
            slots: self.slots.clone(),
        }
    }
}

impl<T> Default for ClassFields<T> {
    fn default() -> Self {
        Self {
            slots: RefCell::default(),
        }
    }
}

impl<T: FieldSet> ClassFields<T> {
    /// Resolve once per class. Returned readers stay bound to their original
    /// serializer and return `None` when used with entities from another replay.
    #[inline]
    pub fn get(&self, class: &Class) -> Rc<T> {
        let id = class.id() as usize;
        if let Some(Some((serializer, fields))) = self.slots.borrow().get(id) {
            if serializer.as_ptr() == Rc::as_ptr(&class.serializer) {
                return Rc::clone(fields);
            }
        }

        let fields = Rc::new(T::new(class));
        let mut slots = self.slots.borrow_mut();
        if id >= slots.len() {
            slots.resize_with(id + 1, || None);
        }
        slots[id] = Some((Rc::downgrade(&class.serializer), Rc::clone(&fields)));
        fields
    }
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
/// fn inspect(heroes: &[&Entity]) {
///     let Some(first) = heroes.first() else { return };
///     let fields = HeroFields::new(first.class());
///     for hero in heroes {
///         let health = fields.health(hero);
///         let first_item = fields.items(hero, 0);
///     }
/// }
/// ```
///
/// Store readers in [`ClassFields`](crate::ClassFields) to resolve each class once per replay.
/// The generated type, constructor and accessors share the declared visibility.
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
/// value. Repeat the attribute to combine sets. Tracking does not subscribe to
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
/// fn read(resource: &Entity, fields: &PlayerFields) {
///     let event = fields.event_id(resource, 2, 0);
///     let suggestion = fields.suggested(resource, 2, 1);
/// }
/// struct Stats;
/// #[observer]
/// #[track_fields(class = "CDOTA_PlayerResource", fields = PlayerFields)]
/// impl Stats {}
/// # }
/// ```
#[macro_export]
macro_rules! fields {
    (
        $(#[$docs:meta])* $vis:vis $name:ident {
            $($(#[$attr:meta])* $key:ident $([$($index:ident),+])? : $ty:ty = $path:literal),+ $(,)?
        }
    ) => {
        $(#[$docs])*
        $vis struct $name {
            $($key: ::core::option::Option<$crate::__paths::ResolvedField<{ $crate::fields!(@count $($($index),+)?) }>>,)+
        }

        impl $crate::__paths::FieldSet for $name {
            const COMPILED: &'static [&'static [$crate::__paths::Segment<'static>]] =
                &[$($crate::fields!(@parts $path $($(, $index)+)?)),+];

            fn new(class: &$crate::Class) -> Self {
                let mut paths = Self::COMPILED.iter();
                Self {
                    $($key: paths.next().and_then(|parts| $crate::__paths::ResolvedField::resolve(class, parts)),)+
                }
            }
        }

        impl $name {
            /// Resolve the declared fields for this class and replay.
            $vis fn new(class: &$crate::Class) -> Self {
                <Self as $crate::__paths::FieldSet>::new(class)
            }

            $(
                $(#[$attr])*
                #[doc = concat!("Read `", $path, "` from the current entity state.")]
                #[inline]
                $vis fn $key(&self, entity: &$crate::Entity $($(, $index: usize)+)?) -> ::core::option::Option<$ty> {
                    self.$key.as_ref()?.read(entity, [$($($index),+)?])
                }
            )+
        }
    };
    (@count) => { 0 };
    (@count $($index:ident),+) => { [$(stringify!($index)),+].len() };
    (@parts $path:literal $(, $index:ident)*) => {
        &$crate::__paths::compile::<{ $crate::__paths::segment_count($path) }>(
            $path, $crate::fields!(@count $($index),*)
        )
    };
}
