//! Reusable property declarations for entity reads and selective parsing.

use crate::entity::field::{FieldPath, Serializer, WildcardMask};
use crate::{Class, Entity, FieldValue};
use std::any::{Any, TypeId};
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

impl Class {
    pub(crate) fn matches_declared(
        &self,
        parts: &'static [Segment<'static>],
        path: &FieldPath,
    ) -> bool {
        if let Some(pattern) = self
            .field_patterns
            .borrow()
            .iter()
            .find(|(key, _)| std::ptr::eq(*key, parts))
            .map(|(_, pattern)| *pattern)
        {
            return pattern.matches(path);
        }
        let mut wildcards = WildcardMask::default();
        let resolved = self
            .serializer
            .resolve_path(parts.iter().copied(), false, |slot| {
                wildcards.record(slot);
                Some(())
            });
        let pattern = match resolved {
            Some(path) => DeclaredPattern {
                found: true,
                path,
                wildcards,
            },
            None => DeclaredPattern {
                found: false,
                path: FieldPath::default(),
                wildcards: WildcardMask::default(),
            },
        };
        self.field_patterns.borrow_mut().push((parts, pattern));
        pattern.matches(path)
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

/// A field path declared by [`fields!`].
///
/// Reading, observing, rewriting, and selective decoding all use this
/// descriptor. Its representation stays private so path compilation and
/// matching can change without an API break.
///
/// [`Field::matches`] compares the declared spelling. A `*` matches one
/// numeric component. Observers and rewriters resolve the path through the
/// class serializer, so a short name, a send-node prefix, a pointer, and a
/// nested vector refer to the same field as the reader.
pub struct Field {
    parts: &'static [Segment<'static>],
}

impl Field {
    #[doc(hidden)]
    pub const fn new(parts: &'static [Segment<'static>]) -> Self {
        Self { parts }
    }

    #[doc(hidden)]
    pub const fn parts(&self) -> &'static [Segment<'static>] {
        self.parts
    }

    /// Whether `name` is this field's declared spelling.
    ///
    /// Components separated by `.` must match. A wildcard matches one component
    /// made only of digits, including a zero-padded index such as `0001`.
    pub fn matches(&self, name: &str) -> bool {
        let mut components = name.split('.');
        for part in self.parts {
            let Some(component) = components.next() else {
                return false;
            };
            if part.wildcard {
                if component.is_empty() || !component.bytes().all(|byte| byte.is_ascii_digit()) {
                    return false;
                }
            } else if component != part.text {
                return false;
            }
        }
        components.next().is_none()
    }

    #[doc(hidden)]
    #[inline]
    pub fn matches_path(&self, class: &Class, path: &FieldPath) -> bool {
        class.matches_declared(self.parts, path)
    }

    #[doc(hidden)]
    #[inline]
    pub fn matches_components(&self, class: &Class, components: &[u16]) -> bool {
        if components.is_empty() || components.len() > 7 {
            return false;
        }
        let mut stored = FieldPath::default().path;
        stored[..components.len()].copy_from_slice(components);
        let path = FieldPath {
            path: stored,
            last: (components.len() - 1) as u8,
        };
        self.matches_path(class, &path)
    }

    #[doc(hidden)]
    #[inline]
    pub fn name_matches(
        class: &Class,
        path: &FieldPath,
        cached: &mut Option<Rc<str>>,
        needle: &str,
        compare: NameCompare,
    ) -> bool {
        let name = cached_name(class, path, cached);
        match compare {
            NameCompare::Equal => name == needle,
            NameCompare::StartsWith => name.starts_with(needle),
            NameCompare::EndsWith => name.ends_with(needle),
            NameCompare::Contains => name.contains(needle),
        }
    }
}

/// How a string predicate compares a resolved field name.
///
/// Generated observers and rewriters pass this to [`Field::name_matches`].
#[doc(hidden)]
#[derive(Clone, Copy)]
pub enum NameCompare {
    /// The field name equals the needle.
    Equal,
    /// The field name starts with the needle.
    StartsWith,
    /// The field name ends with the needle.
    EndsWith,
    /// The field name contains the needle.
    Contains,
}

fn cached_name<'a>(class: &Class, path: &FieldPath, cached: &'a mut Option<Rc<str>>) -> &'a str {
    if cached.is_none() {
        *cached = Some(class.serializer.get_name(path));
    }
    cached.as_deref().expect("cached field name")
}

#[derive(Clone, Copy)]
pub(crate) struct DeclaredPattern {
    found: bool,
    path: FieldPath,
    wildcards: WildcardMask,
}

impl DeclaredPattern {
    fn matches(self, path: &FieldPath) -> bool {
        self.found
            && self.path.last == path.last
            && (0..=self.path.last).all(|slot| {
                let index = usize::from(slot);
                self.wildcards.contains(slot) || self.path.path[index] == path.path[index]
            })
    }
}

pub(crate) type DeclaredFieldCache = RefCell<Vec<(&'static [Segment<'static>], DeclaredPattern)>>;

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
/// Each declaration is also a [`Field`] descriptor, for example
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
