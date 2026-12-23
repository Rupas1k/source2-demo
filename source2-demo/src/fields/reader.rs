use super::Segment;
use crate::entity::field::{FieldPath, Serializer};
use crate::{Class, Entity, FieldValue};
use std::rc::{Rc, Weak};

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
