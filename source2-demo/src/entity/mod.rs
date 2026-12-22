//! # Overview
//!
//! Entities have:
//! - A unique index and serial number
//! - A class that defines their type
//! - A state containing all their properties
//!
//! # Examples
//!
//! ## Getting entity properties
//!
//! ```no_run
//! use source2_demo::prelude::*;
//!
//! # fn example(entity: &Entity) -> anyhow::Result<()> {
//! // Using try_into
//! let health: i32 = entity.get_property("m_iHealth")?.try_into()?;
//!
//! // Using property! macro
//! let mana: i32 = property!(entity, "m_flMana");
//!
//! // With type annotation
//! let team = property!(entity, u32, "m_iTeamNum");
//!
//! // Formatted property names
//! let player_id = 5;
//! let name: String = property!(entity, "m_vecPlayerData.{:04}.m_iszPlayerName", player_id);
//! # Ok(())
//! # }
//! ```
//!
//! ## Filtering entities
//!
//! ```no_run
//! use source2_demo::prelude::*;
//!
//! # fn example(ctx: &Context) -> anyhow::Result<()> {
//! // Find all heroes on Radiant team
//! let radiant_heroes: Vec<&Entity> = ctx
//!     .entities()
//!     .iter()
//!     .filter(|e| {
//!         e.class().name().starts_with("CDOTA_Unit_Hero_")
//!             && try_property!(e, u32, "m_iTeamNum") == Some(2)
//!     })
//!     .collect();
//! # Ok(())
//! # }
//! ```

mod baseline;
mod class;
mod container;

pub(crate) use baseline::*;
pub(crate) mod field;
pub use class::*;
pub use container::*;

use crate::error::EntityError;
use crate::field::{FieldPath, FieldState};
use crate::metadata::inspect_fields;
pub use crate::metadata::{BaselineEntity, EntityField};
use crate::FieldValue;
use std::rc::Rc;

/// Events that can occur to entities during replay parsing.
///
/// These events are passed to the `Observer::on_entity` callback when
/// an entity is created, updated, or deleted.
///
/// # Examples
///
/// ```no_run
/// use source2_demo::prelude::*;
///
/// #[derive(Default)]
/// struct EntityTracker {
///     created: usize,
///     updated: usize,
///     deleted: usize,
/// }
///
/// #[observer]
/// #[uses_entities]
/// impl EntityTracker {
///     fn on_entity(
///         &mut self,
///         ctx: &Context,
///         event: EntityEvents,
///         entity: &Entity,
///     ) -> ObserverResult {
///         match event {
///             EntityEvents::Created => self.created += 1,
///             EntityEvents::Updated => self.updated += 1,
///             EntityEvents::Deleted => self.deleted += 1,
///         }
///         Ok(())
///     }
/// }
/// ```
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum EntityEvents {
    /// Entity was created and added
    Created,
    /// Entity properties were updated
    Updated,
    /// Entity was removed or left the PVS
    Deleted,
}

impl EntityEvents {
    #[inline]
    pub(crate) fn from_cmd(cmd: u32) -> Self {
        match cmd {
            0 => EntityEvents::Updated,
            2 => EntityEvents::Created,
            // Leaving the PVS without a delete still removes the entity, it is sent
            // as created with its full state if it enters again.
            1 | 3 => EntityEvents::Deleted,
            _ => unreachable!(),
        }
    }
}

/// Represents a game entity with its properties and state.
///
/// Entities are the fundamental objects in Source 2 games, representing
/// everything from players and heroes to items and buildings. Each entity has:
/// - An index (position in the entity list)
/// - A serial number (for handle-based lookups)
/// - A class (defines what type of entity it is)
/// - A state (contains all property values)
///
/// # Property Access
///
/// Entity properties can be accessed in multiple ways:
///
/// 1. Using [`get_property`](Entity::get_property) and converting manually
/// 2. Using the `property!` macro
/// 3. Using the `try_property!` macro for optional properties
///
/// # Examples
///
/// ## Basic property access
///
/// ```no_run
/// use source2_demo::prelude::*;
///
/// # fn example(entity: &Entity) -> anyhow::Result<()> {
/// // Get a property and convert it
/// let health: i32 = entity.get_property("m_iHealth")?.try_into()?;
///
/// // Using the property! macro (simpler)
/// let max_health: i32 = property!(entity, "m_iHealth");
///
/// // With type annotation
/// let position = property!(entity, i32, "m_iHealth.m_vecPosition");
/// # Ok(())
/// # }
/// ```
///
/// ## Working with arrays (formatted property names)
///
/// ```no_run
/// use source2_demo::prelude::*;
///
/// # fn example(entity: &Entity) -> anyhow::Result<()> {
/// // Access array element using formatting
/// let player_id = 3;
/// let name: String = property!(entity, "m_vecPlayerData.{:04}.m_iszPlayerName", player_id);
/// # Ok(())
/// # }
/// ```
///
/// ## Optional properties
///
/// ```no_run
/// use source2_demo::prelude::*;
///
/// # fn example(entity: &Entity) {
/// // Returns None if property doesn't exist or can't be converted
/// if let Some(health) = try_property!(entity, i32, "m_iHealth") {
///     println!("Health: {}", health);
/// }
/// # }
/// ```
#[derive(Clone)]
pub struct Entity {
    pub(crate) index: u32,
    pub(crate) serial: u32,
    pub(crate) class: Rc<Class>,
    pub(crate) state: FieldState,
}

impl Default for Entity {
    fn default() -> Self {
        Entity {
            index: u32::MAX,
            serial: 0,
            class: Class::default().into(),
            state: FieldState::default(),
        }
    }
}

impl Entity {
    pub(crate) fn new(index: u32, serial: u32, class: Rc<Class>, state: FieldState) -> Self {
        Entity {
            index,
            serial,
            class,
            state,
        }
    }

    /// Returns the entity's index in the entity list.
    ///
    /// The index is the position of this entity in the internal entity array.
    /// Valid entities have indices in the range 0..8192.
    pub fn index(&self) -> u32 {
        self.index
    }

    /// Returns the entity's serial number.
    ///
    /// The serial number is used for handle-based entity lookups and is
    /// incremented each time an entity slot is reused.
    pub fn serial(&self) -> u32 {
        self.serial
    }

    /// Returns the entity's handle.
    ///
    /// The handle combines the serial number and index into a single value
    /// that uniquely identifies this entity. It's calculated as:
    /// `(serial << 14) | index`
    pub fn handle(&self) -> u32 {
        self.serial << 14 | self.index
    }

    /// Returns all serializer-backed fields for this entity.
    ///
    /// This is intended for generic inspection tools that need to enumerate an
    /// entity without knowing property names ahead of time.
    pub fn fields(&self) -> Vec<EntityField<'_>> {
        inspect_fields(&self.class.serializer, &self.state)
    }

    /// Fields that currently store `target` in a `CHandle`.
    ///
    /// `target` is the full entity handle, `(serial << 14) | index`. A stale
    /// handle that only shares the index does not match.
    pub fn handle_fields(&self, target: u32) -> Vec<EntityField<'_>> {
        let serializer = &self.class.serializer;
        serializer
            .get_paths(&mut FieldPath::default(), &self.state)
            .into_iter()
            .filter_map(|path| {
                let value = self.state.get_value(&path)?;
                let &FieldValue::Unsigned32(handle) = value else {
                    return None;
                };
                if handle != target || !is_handle_type(serializer.get_type(&path)) {
                    return None;
                }
                Some(EntityField {
                    path: path.as_slice().to_vec(),
                    name: serializer.get_name(&path).to_string(),
                    field_type: serializer.get_type(&path).to_string(),
                    decoded_type: Some(value.type_name()),
                    value: Some(value),
                })
            })
            .collect()
    }

    /// Read a property resolved by [`Class::field`] without a name lookup.
    ///
    /// Returns `None` for a different class or replay, a missing value, or a
    /// failed conversion. Uses the same conversions as [`try_property!`](crate::try_property).
    #[inline]
    pub fn get<'a, T>(&'a self, field: &FieldHandle<T>) -> Option<T>
    where
        &'a FieldValue: TryInto<T>,
    {
        self.read_handle(field, &field.path)
    }

    /// Read a single element using a handle from [`Class::indexed_field`].
    /// Missing elements and indices outside the field path range return `None`.
    #[inline]
    pub fn get_at<'a, T>(&'a self, field: &IndexedFieldHandle<T>, index: usize) -> Option<T>
    where
        &'a FieldValue: TryInto<T>,
    {
        self.get_at_indices(field, [index])
    }

    /// Read a nested property, replacing each `*` in order with one index.
    /// Missing elements or indices outside the field path range return `None`.
    ///
    /// ```
    /// use source2_demo::prelude::*;
    /// # fn example(resource: &Entity) -> anyhow::Result<()> {
    /// let event_id = IndexedFieldHandle::<u32, 2>::new(
    ///     resource.class(), "m_vecPlayerTeamData.*.m_vecPlayerEventData.*.m_iEventID",
    /// )?;
    /// let id = resource.get_at_indices(&event_id, [2, 0]);
    /// # Ok(())
    /// # }
    /// ```
    #[inline]
    pub fn get_at_indices<'a, T, const N: usize>(
        &'a self,
        field: &IndexedFieldHandle<T, N>,
        indices: [usize; N],
    ) -> Option<T>
    where
        &'a FieldValue: TryInto<T>,
    {
        let mut path = field.field.path;
        for (slot, index) in field.slots.into_iter().zip(indices) {
            path.path[usize::from(slot)] = index.try_into().ok()?;
        }
        self.read_handle(&field.field, &path)
    }

    #[inline]
    fn read_handle<'a, T>(&'a self, field: &FieldHandle<T>, path: &FieldPath) -> Option<T>
    where
        &'a FieldValue: TryInto<T>,
    {
        if self.class.id != field.class_id
            || Rc::as_ptr(&self.class.serializer) != field.serializer.as_ptr()
        {
            return None;
        }
        self.state.get_value(path)?.try_into().ok()
    }

    /// Look up a value using the numeric path returned by [`Entity::fields`].
    pub fn field_value(&self, path: &[u16]) -> Option<&FieldValue> {
        self.state.state_at(path)?.value.as_ref()
    }

    /// Returns a reference to the entity's class.
    ///
    /// The class defines what type of entity this is (e.g.,
    /// "CDOTA_Unit_Hero_Axe"). It also contains the serializer that defines
    /// what properties the entity has.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use source2_demo::prelude::*;
    ///
    /// # fn example(entity: &Entity) {
    /// let class = entity.class();
    /// println!("Class name: {}", class.name());
    /// println!("Class ID: {}", class.id());
    ///
    /// // Check if entity is a hero
    /// if class.name().starts_with("CDOTA_Unit_Hero_") {
    ///     println!("This is a hero!");
    /// }
    /// # }
    /// ```
    pub fn class(&self) -> &Class {
        &self.class
    }

    /// See [`get_property`](Entity::get_property) - this method is deprecated
    /// in favor of the more clearly named `get_property`.
    #[deprecated]
    pub fn get_property_by_name(&self, name: &str) -> Result<&FieldValue, EntityError> {
        self.get_property_by_path(&self.class.serializer.get_path(name)?)
    }

    /// Gets the value of an entity property by its name.
    ///
    /// This method looks up a property by its string name (e.g., "m_iHealth")
    /// and returns a reference to its [`FieldValue`]. The value can then be
    /// converted to the desired Rust type using [`TryInto`].
    ///
    /// # Property Names
    ///
    /// Property names use dot notation for nested properties:
    /// - Simple: `"m_iHealth"`, `"m_flMana"`
    /// - Nested: `"CBodyComponent.m_cellX"`
    /// - Arrays: `"m_vecPlayerData.0000.m_iszPlayerName"` (use formatting for
    ///   indices)
    ///
    /// # Recommended Alternatives
    ///
    /// For most use cases, prefer the [`property!`] or [`try_property!`] macros
    /// which provide a more ergonomic interface with automatic type conversion:
    ///
    /// ```ignore
    /// // Instead of:
    /// let health: i32 = entity.get_property("m_iHealth")?.try_into()?;
    ///
    /// // Use:
    /// let health: i32 = property!(entity, "m_iHealth");
    /// ```
    ///
    /// # Arguments
    ///
    /// * `name` - The property name in dot notation (e.g.,
    ///   "CBodyComponent.m_cellX")
    ///
    /// # Returns
    ///
    /// Returns `Ok(&FieldValue)` if the property exists, or an error if:
    /// - The property name is invalid or doesn't exist
    /// - The entity class doesn't have this property
    ///
    /// # Errors
    ///
    /// Returns [`EntityError::PropertyNameNotFound`] if the property doesn't
    /// exist on this entity or if the name is invalid.
    ///
    /// # Examples
    ///
    /// ## Basic usage with manual conversion
    ///
    /// ```no_run
    /// use source2_demo::prelude::*;
    ///
    /// # fn example(entity: &Entity) -> anyhow::Result<()> {
    /// // Get property and convert to i32
    /// let health: i32 = entity.get_property("m_iHealth")?.try_into()?;
    ///
    /// // Get nested property
    /// let cell_x: u8 = entity.get_property("CBodyComponent.m_cellX")?.try_into()?;
    ///
    /// // Get vector property
    /// let position: i32 = entity.get_property("m_iHealth")?.try_into()?;
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// ## Using in an observer
    ///
    /// ```no_run
    /// use source2_demo::prelude::*;
    ///
    /// #[derive(Default)]
    /// struct HealthTracker;
    ///
    /// #[observer]
    /// #[uses_entities]
    /// impl HealthTracker {
    ///     fn on_entity(
    ///         &mut self,
    ///         ctx: &Context,
    ///         event: EntityEvents,
    ///         entity: &Entity,
    ///     ) -> ObserverResult {
    ///         // Manual conversion with get_property
    ///         let health: i32 = entity.get_property("m_iHealth")?.try_into()?;
    ///
    ///         // Recommended: using property! macro instead
    ///         let max_health: i32 = property!(entity, "m_iMaxHealth");
    ///
    ///         println!("Health: {}/{}", health, max_health);
    ///         Ok(())
    ///     }
    /// }
    /// ```
    ///
    /// ## Comparison with macros
    ///
    /// ```no_run
    /// use source2_demo::prelude::*;
    ///
    /// # fn example(entity: &Entity) -> anyhow::Result<()> {
    /// // Method 1: get_property (verbose)
    /// let health: i32 = entity.get_property("m_iHealth")?.try_into()?;
    ///
    /// // Method 2: property! macro (recommended)
    /// let health: i32 = property!(entity, "m_iHealth");
    ///
    /// // Method 3: try_property! macro (for optional properties)
    /// let health: Option<i32> = try_property!(entity, i32, "m_iHealth");
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # See Also
    ///
    /// - [`property!`] - Macro for concise property access with automatic
    ///   conversion
    /// - [`try_property!`] - Macro for optional property access (returns
    ///   `Option`)
    /// - [`FieldValue`] - The type returned by this method
    ///
    /// [`property!`]: crate::property
    /// [`try_property!`]: crate::try_property
    pub fn get_property(&self, name: &str) -> Result<&FieldValue, EntityError> {
        self.get_property_by_path(&self.class.serializer.get_path(name)?)
    }

    pub(crate) fn get_property_by_path(&self, fp: &FieldPath) -> Result<&FieldValue, EntityError> {
        self.state.get_value(fp).ok_or_else(|| {
            EntityError::PropertyNameNotFound(
                self.class.serializer.get_name(fp).to_string(),
                self.class.name().to_string(),
                format!("{}", fp),
            )
        })
    }

    /// Returns an iterator over the values inside a vector-like entity
    /// property.
    ///
    /// This is useful for properties that contain multiple field states, such
    /// as handle arrays like `"m_hItems"`. Each element is returned as an
    /// `Option<&FieldValue>` because some entries may not have a value.
    ///
    /// # Arguments
    ///
    /// * `name` - The property name in dot notation.
    ///
    /// # Returns
    ///
    /// Returns an iterator over the property's values if the property exists.
    ///
    /// # Errors
    ///
    /// Returns [`EntityError::PropertyNameNotFound`] if the property name is
    /// invalid or the entity does not contain this field.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use source2_demo::prelude::*;
    ///
    /// # fn example(entity: &Entity) -> anyhow::Result<()> {
    /// for value in entity.get_iter("m_hItems")?.flatten() {
    ///     let handle: usize = value.try_into()?;
    ///     println!("Item handle: {}", handle);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn get_iter(
        &self,
        name: &str,
    ) -> Result<impl Iterator<Item = Option<&FieldValue>>, EntityError> {
        Ok(self
            .get_state(&self.class.serializer.get_path(name)?)?
            .children()
            .iter()
            .map(|fs| fs.value.as_ref()))
    }

    pub(crate) fn get_state(&self, fp: &FieldPath) -> Result<&FieldState, EntityError> {
        self.state.get_state(fp).ok_or_else(|| {
            EntityError::PropertyNameNotFound(
                self.class.serializer.get_name(fp).to_string(),
                self.class.name().to_string(),
                format!("{}", fp),
            )
        })
    }
}

fn is_handle_type(field_type: &field::FieldType) -> bool {
    field_type.base.as_ref() == "CHandle"
        || field_type.generic.as_deref().is_some_and(is_handle_type)
}

#[cfg(test)]
mod handle_type_tests {
    use super::field::FieldType;
    use super::is_handle_type;

    #[test]
    fn a_chandle_points_at_an_entity() {
        assert!(is_handle_type(&FieldType::new("CHandle<CBaseEntity>")));
        assert!(is_handle_type(&FieldType::new(
            "CNetworkUtlVectorBase<CHandle<CBaseEntity>>"
        )));
        assert!(!is_handle_type(&FieldType::new("uint32")));
    }
}
