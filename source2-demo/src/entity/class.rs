#[cfg(feature = "entity-field-selection")]
use crate::entity::field::FieldModel;
use crate::entity::field::{FieldPath, Serializer};
use crate::error::{ClassError, SerializerError};
use crate::HashMap;
use std::marker::PhantomData;
use std::rc::{Rc, Weak};

/// A property resolved once for repeated reads from entities of the same class.
///
/// Resolve a new handle for each replay. The handle stores a path, so reads
/// return the current value even after the entity has been updated.
#[derive(Clone, Debug)]
pub struct FieldHandle<T> {
    pub(super) class_id: i32,
    pub(super) serializer: Weak<Serializer>,
    pub(super) path: FieldPath,
    marker: PhantomData<fn() -> T>,
}

/// A property with `N` array or vector indices supplied at read time.
///
/// Indices replace wildcards from left to right. Fixed indices stay unchanged.
/// Handles are specific to one class and replay.
#[derive(Clone, Debug)]
pub struct IndexedFieldHandle<T, const N: usize = 1> {
    pub(super) field: FieldHandle<T>,
    pub(super) slots: [u8; N],
}

impl<T, const N: usize> IndexedFieldHandle<T, N> {
    /// Resolve a path with exactly `N` wildcard indices, where `N` is positive.
    /// Use [`Entity::get_at_indices`](crate::Entity::get_at_indices) to read it.
    /// Invalid paths and mismatched wildcard counts return an error.
    pub fn new(class: &Class, name: &str) -> Result<Self, SerializerError> {
        let (path, slots) = class
            .serializer
            .indexed_path(name)
            .ok_or_else(|| SerializerError::NoFieldPath(name.to_owned()))?;
        Ok(Self {
            field: class.handle(path),
            slots,
        })
    }
}

/// Container for all entity classes in a replay.
///
/// Classes define the types of entities that exist in the game. Each entity
/// belongs to a class which specifies:
/// - What properties it has
/// - How those properties are encoded
/// - The class name (e.g., "CDOTA_Unit_Hero_Axe")
///
/// # Examples
///
/// ## Iterating all classes
///
/// ```no_run
/// use source2_demo::prelude::*;
///
/// # fn example(ctx: &Context) {
/// for class in ctx.classes().iter() {
///     println!("Class ID {}: {}", class.id(), class.name());
/// }
/// # }
/// ```
///
/// ## Finding a specific class
///
/// ```no_run
/// use source2_demo::prelude::*;
///
/// # fn example(ctx: &Context) -> anyhow::Result<()> {
/// // Get by class name
/// let hero_class = ctx.classes().get_by_name("CDOTA_Unit_Hero_Axe")?;
/// println!("Found class: {}", hero_class.name());
///
/// // Get by ID
/// let class = ctx.classes().get_by_id(42)?;
/// # Ok(())
/// # }
/// ```
#[derive(Default)]
pub struct Classes {
    pub(crate) classes_vec: Vec<Rc<Class>>,
    pub(crate) classes_by_name: HashMap<Box<str>, Rc<Class>>,
    pub(crate) class_id_size: u32,
}

impl Classes {
    pub(crate) fn get_by_id_rc(&self, id: usize) -> Result<&Rc<Class>, ClassError> {
        self.classes_vec
            .get(id)
            .ok_or(ClassError::ClassNotFoundById(id as i32))
    }

    /// Returns an iterator over all classes.
    ///
    /// This allows you to discover all entity types in the replay.
    pub fn iter(&self) -> impl Iterator<Item = &Class> {
        self.classes_vec.iter().map(|class| class.as_ref())
    }

    /// Gets a class by its numeric ID.
    ///
    /// # Arguments
    ///
    /// * `id` - The numeric class ID
    ///
    /// # Errors
    ///
    /// Returns [`ClassError::ClassNotFoundById`] if no class with the given ID
    /// exists.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use source2_demo::Context;
    ///
    /// # fn example(ctx: &Context) -> anyhow::Result<()> {
    /// let class = ctx.classes().get_by_id(42)?;
    /// println!("Class name: {}", class.name());
    /// # Ok(())
    /// # }
    /// ```
    pub fn get_by_id(&self, id: usize) -> Result<&Class, ClassError> {
        self.classes_vec
            .get(id)
            .ok_or(ClassError::ClassNotFoundById(id as i32))
            .map(|class| class.as_ref())
    }

    /// Gets a class by its name.
    ///
    /// This is the most common way to find entity classes since you typically
    /// know the class name you're looking for (e.g., "CDOTA_Unit_Hero_Axe").
    ///
    /// # Arguments
    ///
    /// * `name` - The class name (case-sensitive, e.g., "CDOTA_PlayerResource")
    ///
    /// # Errors
    ///
    /// Returns [`ClassError::ClassNotFoundByName`] if no class with the given
    /// name exists.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use source2_demo::Context;
    ///
    /// # fn example(ctx: &Context) -> anyhow::Result<()> {
    /// // Find hero class
    /// let hero_class = ctx.classes().get_by_name("CDOTA_Unit_Hero_Axe")?;
    ///
    /// // Find player resource class
    /// let resource = ctx.classes().get_by_name("CDOTA_PlayerResource")?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn get_by_name(&self, name: &str) -> Result<&Class, ClassError> {
        self.classes_by_name
            .get(name)
            .ok_or_else(|| ClassError::ClassNotFoundByName(name.to_string()))
            .map(|class| class.as_ref())
    }
}

/// Entity class definition.
///
/// Represents the type and structure of an entity. Classes define:
/// - Class ID: Numeric identifier
/// - Class name: Human-readable type name (e.g., "CDOTA_Unit_Hero_Axe")
/// - Serializer: Defines which properties exist and how they're encoded
///
/// # Class Name Patterns
///
/// Entity class names follow patterns that help identify their type:
/// - `CDOTA_Unit_Hero_*` - Dota 2 heroes
/// - `CDOTA_Unit_*` - Dota 2 NPCs and units
/// - `CDOTA_Item_*` - Dota 2 item holders
/// - `CDOTA_*` - Other Dota 2 entities
/// - `CCitadelPlayerPawn` - Deadlock players
/// - `CPlayer_*` - CS2 players
///
/// # Examples
///
/// ## Using class information
///
/// ```no_run
/// use source2_demo::prelude::*;
///
/// # fn example(entity: &Entity) {
/// let class = entity.class();
/// println!("Entity ID: {}", class.id());
/// println!("Entity name: {}", class.name());
///
/// // Check entity type
/// if class.name().starts_with("CDOTA_Unit_Hero_") {
///     println!("This is a hero!");
/// }
/// # }
/// ```
///
/// ## Finding all entities of a class type
///
/// ```no_run
/// use source2_demo::prelude::*;
///
/// # fn example(ctx: &Context) -> anyhow::Result<()> {
/// // Find all heroes
/// let heroes: Vec<&Entity> = ctx
///     .entities()
///     .iter()
///     .filter(|e| e.class().name().starts_with("CDOTA_Unit_Hero_"))
///     .collect();
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Default)]
pub struct Class {
    pub(crate) id: i32,
    pub(crate) name: Box<str>,
    pub(crate) serializer: Rc<Serializer>,
    #[cfg(feature = "entity-field-selection")]
    pub(crate) selected: Option<Box<[bool]>>,
}

impl Class {
    pub(crate) fn new(id: i32, name: Box<str>, serializer: Rc<Serializer>) -> Self {
        Class {
            id,
            name,
            serializer,
            #[cfg(feature = "entity-field-selection")]
            selected: None,
        }
    }

    /// Returns the human-readable name of this class.
    ///
    /// Examples: "CDOTA_Unit_Hero_Axe", "CDOTA_PlayerResource"
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use source2_demo::Class;
    ///
    /// # fn example(class: &Class) {
    /// match class.name() {
    ///     "CDOTA_PlayerResource" => println!("Found player resource"),
    ///     name if name.starts_with("CDOTA_Unit_Hero_") => println!("Found hero"),
    ///     _ => println!("Other entity type"),
    /// }
    /// # }
    /// ```
    pub fn name(&self) -> &str {
        self.name.as_ref()
    }

    /// Returns the numeric ID of this class.
    ///
    /// Each class has a unique numeric ID assigned when the replay is parsed.
    /// This ID is used internally for efficient entity classification.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use source2_demo::Class;
    ///
    /// # fn example(class: &Class) {
    /// println!("Class ID: {}", class.id());
    /// # }
    /// ```
    pub fn id(&self) -> i32 {
        self.id
    }

    /// Resolve a property with one wildcard index for [`Entity::get_at`](crate::Entity::get_at).
    ///
    /// For example, use `m_hItems.*` or `m_vecPlayerTeamData.*.m_iKills`.
    /// For multiple wildcards use [`IndexedFieldHandle::new`].
    pub fn indexed_field<T>(&self, name: &str) -> Result<IndexedFieldHandle<T>, SerializerError> {
        IndexedFieldHandle::new(self, name)
    }

    /// Resolve a property name once for use with [`Entity::get`](crate::Entity::get).
    ///
    /// Resolution checks the path against the class schema. The conversion to
    /// `T` happens when reading the value. With selective parsing, include the
    /// property in the observer's tracked fields.
    ///
    /// ```no_run
    /// use source2_demo::prelude::*;
    /// # fn example(ctx: &Context) -> anyhow::Result<()> {
    /// let class = ctx.classes().get_by_name("CCSPlayerPawn")?;
    /// let health = class.field::<i32>("m_iHealth")?;
    /// for entity in ctx.entities().iter() {
    ///     if let Some(hp) = entity.get(&health) {
    ///         println!("{} {hp}", entity.index());
    ///     }
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn field<T>(&self, name: &str) -> Result<FieldHandle<T>, SerializerError> {
        Ok(self.handle(self.serializer.get_path(name)?))
    }

    #[doc(hidden)]
    pub fn compiled_field<T>(&self, parts: &[crate::fields::Segment]) -> Option<FieldHandle<T>> {
        Some(self.handle(self.serializer.resolve::<0>(parts.iter().copied())?.0))
    }

    #[doc(hidden)]
    pub fn compiled_indexed<T, const N: usize>(
        &self,
        parts: &[crate::fields::Segment],
    ) -> Option<IndexedFieldHandle<T, N>> {
        let (path, slots) = self.serializer.resolve(parts.iter().copied())?;
        Some(IndexedFieldHandle {
            field: self.handle(path),
            slots,
        })
    }

    fn handle<T>(&self, path: FieldPath) -> FieldHandle<T> {
        FieldHandle {
            class_id: self.id,
            serializer: Rc::downgrade(&self.serializer),
            path,
            marker: PhantomData,
        }
    }

    /// Root-field mask for selective parsing. An empty mask keeps no fields.
    /// Each kept root retains its whole subtree.
    #[cfg(feature = "entity-field-selection")]
    pub(crate) fn selection_mask(&self, filters: &[fn(&str, &str, bool) -> bool]) -> Box<[bool]> {
        let mut name = String::new();
        let mut selected: Vec<bool> = self
            .serializer
            .fields
            .iter()
            .map(|field| {
                name.clear();
                field.append_name(&mut name);
                let has_children = !matches!(field.model, FieldModel::Value);
                filters
                    .iter()
                    .any(|select| select(self.name.as_ref(), &name, has_children))
            })
            .collect();
        if !selected.iter().any(|&keep| keep) {
            selected.clear();
        }
        selected.into_boxed_slice()
    }
}
