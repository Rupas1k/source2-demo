use super::{FieldSet, Segment};
use crate::entity::field::FieldPattern;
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

    pub(super) fn declared_pattern(
        &self,
        parts: &'static [Segment<'static>],
    ) -> Option<FieldPattern> {
        let patterns = self.field_patterns.borrow();
        if let Some((_, pattern)) = patterns.iter().find(|(key, _)| std::ptr::eq(*key, parts)) {
            return *pattern;
        }
        drop(patterns);
        let pattern = self.serializer.resolve_pattern(parts, false);
        self.field_patterns.borrow_mut().push((parts, pattern));
        pattern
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

// A cached None records a declaration missing from this class.
pub(crate) type DeclaredFieldCache =
    RefCell<Vec<(&'static [Segment<'static>], Option<FieldPattern>)>>;
