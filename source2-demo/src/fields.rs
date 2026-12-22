//! Reusable property declarations for entity reads and selective parsing.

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
/// If the wildcard count differs from the parameter count the accessor returns
/// `None`. Use [`IndexedFieldHandle::new`](crate::IndexedFieldHandle::new) to
/// report resolution errors explicitly.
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
/// read current values. Missing paths (including malformed paths), untracked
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
                    $($key: $crate::fields!(@resolve class, $path $($(, $index)+)?).ok(),)+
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
    (@resolve $class:ident, $path:literal) => { $class.field($path) };
    (@resolve $class:ident, $path:literal, $($index:ident),+) => {
        $crate::IndexedFieldHandle::new($class, $path)
    };
    (@read $entity:ident, $field:expr) => { $entity.get($field) };
    (@read $entity:ident, $field:expr, $($index:ident),+) => {
        $entity.get_at_indices($field, [$($index),+])
    };
}
