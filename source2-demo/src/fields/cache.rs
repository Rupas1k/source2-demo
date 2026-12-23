use super::{FieldSet, Segment};
use crate::entity::field::{FieldPath, WildcardMask};
use crate::Class;
use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::rc::Rc;

pub(crate) type FieldSetCache = RefCell<Vec<(TypeId, Box<dyn Any>)>>;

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
