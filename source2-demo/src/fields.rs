//! Reusable property declarations for entity reads and selective parsing.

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

/// Paths declared by a [`fields!`](crate::fields!) type.
///
/// With `entity-field-selection`, pass the type to `#[track_field(fields = MyFields)]`.
/// The selection is static. Constructing handles is independent of selection.
pub trait FieldSet {
    /// Property paths, including any wildcard indices, in declaration order.
    const PATHS: &'static [&'static str];

    /// Whether a serializer root can contain a declared property.
    ///
    /// A root may include a send-node prefix omitted by the caller.
    fn matches_root(root: &str) -> bool {
        let short = root.rsplit_once('.').map(|(_, name)| name);
        Self::PATHS.iter().any(|path| {
            let matches = |name: &str| {
                path.strip_prefix(name)
                    .is_some_and(|tail| tail.is_empty() || tail.starts_with('.'))
            };
            matches(root) || short.is_some_and(matches)
        })
    }
}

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
/// Construct once per class per replay and reuse across ticks. The generated
/// type, constructor and accessors share the declared visibility. Handles
/// read current values. Missing properties, untracked
/// values, mismatched classes or replay schemas, absent indices and failed
/// conversions return `None`. Use [`Class::field`](crate::Class::field) or
/// [`Class::indexed_field`](crate::Class::indexed_field) for resolution errors.
///
/// With the `entity-field-selection` feature, the same declaration can select
/// state. Tracking a nested path retains the entire top-level subtree, including
/// all vector elements. Class filters apply to the whole set. Repeat the
/// attribute to combine sets or individual filters. Tracking does not create
/// handles or subscribe to updates.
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
/// #[track_field(class = "CDOTA_PlayerResource", fields = PlayerFields)]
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
            $($key: ::core::option::Option<$crate::fields!(@type $ty $($(, $index)+)?)>,)+
        }

        impl $crate::FieldSet for $name {
            const PATHS: &'static [&'static str] = &[$($path),+];
        }

        impl $name {
            /// Resolve the declared fields for this class and replay.
            $vis fn new(class: &$crate::Class) -> Self {
                Self {
                    $($key: $crate::fields!(@resolve class, $path $($(, $index)+)?),)+
                }
            }

            $(
                $(#[$attr])*
                #[doc = concat!("Read `", $path, "` from the current entity state.")]
                #[inline]
                $vis fn $key(&self, entity: &$crate::Entity $($(, $index: usize)+)?) -> ::core::option::Option<$ty> {
                    $crate::fields!(@read entity, self.$key.as_ref()? $($(, $index)+)?)
                }
            )+
        }
    };
    (@type $ty:ty) => { $crate::FieldHandle<$ty> };
    (@type $ty:ty, $($index:ident),+) => {
        $crate::IndexedFieldHandle<$ty, { [$(stringify!($index)),+].len() }>
    };
    (@resolve $class:ident, $path:literal) => {{
        const PARTS: &[$crate::__paths::Segment<'static>] = &$crate::__paths::compile::<{ $crate::__paths::segment_count($path) }>($path, 0);
        $class.compiled_field(PARTS)
    }};
    (@resolve $class:ident, $path:literal, $($index:ident),+) => {{
        const PARTS: &[$crate::__paths::Segment<'static>] = &$crate::__paths::compile::<{ $crate::__paths::segment_count($path) }>($path, [$(stringify!($index)),+].len());
        $class.compiled_indexed(PARTS)
    }};
    (@read $entity:ident, $field:expr) => { $entity.get($field) };
    (@read $entity:ident, $field:expr, $($index:ident),+) => {
        $entity.get_at_indices($field, [$($index),+])
    };
}
