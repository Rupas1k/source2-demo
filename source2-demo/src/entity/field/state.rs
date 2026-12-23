use crate::entity::field::{FieldPath, FieldValue};
use std::rc::Rc;

#[derive(Clone, Debug, Default)]
pub(crate) struct FieldState {
    children: FieldChildren,
    pub(crate) value: Option<FieldValue>,
}

impl FieldState {
    #[inline]
    pub(crate) fn children(&self) -> &[FieldState] {
        self.children.as_slice()
    }

    #[inline]
    pub(crate) fn get_value(&self, fp: &FieldPath) -> Option<&FieldValue> {
        self.get_state(fp).and_then(|x| x.value.as_ref())
    }

    #[inline]
    pub(crate) fn get_state(&self, fp: &FieldPath) -> Option<&FieldState> {
        self.state_at(fp.as_slice())
    }

    #[inline]
    pub(crate) fn state_at(&self, path: &[u16]) -> Option<&FieldState> {
        let mut state = self;
        for &index in path {
            state = state.children().get(index as usize)?;
        }
        Some(state)
    }

    /// Sets the value at the path. Writing the length of a vector also drops
    /// the elements past the new length.
    #[inline]
    pub(crate) fn set(&mut self, fp: &FieldPath, v: FieldValue, vector_length: bool) {
        Self::node(self.children.make_mut(), fp).store(v, vector_length);
    }

    #[inline]
    fn store(&mut self, value: FieldValue, vector_length: bool) {
        if vector_length {
            self.children.truncate(value.u32() as usize);
        } else if matches!(value, FieldValue::Boolean(false)) {
            // Only pointer presence flags can have both a boolean value and children.
            // Detach this subtree without mutating a shared baseline.
            self.children.shared = None;
        }
        self.value = Some(value);
    }

    #[inline]
    pub(crate) fn set_fields(
        &mut self,
        paths: &[FieldPath],
        decode: impl FnMut(&FieldPath) -> (FieldValue, bool),
    ) {
        self.set_fields_with(paths, decode, |_, _, _| {});
    }

    #[inline]
    pub(crate) fn set_fields_with(
        &mut self,
        paths: &[FieldPath],
        mut decode: impl FnMut(&FieldPath) -> (FieldValue, bool),
        mut on_write: impl FnMut(&FieldPath, &mut Option<FieldValue>, &FieldValue),
    ) {
        if paths.is_empty() {
            return;
        }
        // Detach a shared baseline only once for the entire update.
        let children = self.children.make_mut();
        for fp in paths {
            let (value, vector_length) = decode(fp);
            let node = Self::node(children, fp);
            on_write(fp, &mut node.value, &value);
            node.store(value, vector_length);
        }
    }

    #[inline]
    fn node<'a>(children: &'a mut Vec<Self>, fp: &FieldPath) -> &'a mut Self {
        let mut node = Self::child_mut(children, fp.path[0] as usize);
        for &index in &fp.as_slice()[1..] {
            node = Self::child_mut(node.children.make_mut(), index as usize);
        }
        node
    }

    #[inline]
    fn child_mut(children: &mut Vec<Self>, index: usize) -> &mut Self {
        if index >= children.len() {
            children.resize_with(index + 1, Self::default);
        }
        &mut children[index]
    }
}

#[derive(Clone, Debug, Default)]
struct FieldChildren {
    shared: Option<Rc<Vec<FieldState>>>,
}

impl FieldChildren {
    #[inline]
    fn as_slice(&self) -> &[FieldState] {
        self.shared
            .as_deref()
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    #[inline]
    fn make_mut(&mut self) -> &mut Vec<FieldState> {
        Rc::make_mut(self.shared.get_or_insert_with(|| Rc::new(Vec::new())))
    }

    #[inline]
    fn truncate(&mut self, length: usize) {
        if length >= self.as_slice().len() {
            return;
        }

        // Dropping the reference avoids copying children shared with a baseline.
        if length == 0 {
            self.shared = None;
            return;
        }

        self.make_mut().truncate(length);
    }
}
