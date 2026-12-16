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

    #[inline]
    pub(crate) fn set(&mut self, fp: &FieldPath, v: FieldValue) {
        *Self::slot(self.children.make_mut(), fp) = Some(v);
    }

    #[inline]
    pub(crate) fn set_fields(
        &mut self,
        paths: &[FieldPath],
        decode: impl FnMut(&FieldPath) -> FieldValue,
    ) {
        self.set_fields_with(paths, decode, |_, _, _| {});
    }

    #[inline]
    pub(crate) fn set_fields_with(
        &mut self,
        paths: &[FieldPath],
        mut decode: impl FnMut(&FieldPath) -> FieldValue,
        mut on_write: impl FnMut(&FieldPath, &mut Option<FieldValue>, &FieldValue),
    ) {
        if paths.is_empty() {
            return;
        }
        // Detach a shared baseline only once for the entire update.
        let children = self.children.make_mut();
        for fp in paths {
            let value = decode(fp);
            let slot = Self::slot(children, fp);
            on_write(fp, slot, &value);
            *slot = Some(value);
        }
    }

    #[inline]
    fn slot<'a>(children: &'a mut Vec<Self>, fp: &FieldPath) -> &'a mut Option<FieldValue> {
        let mut node = Self::child_mut(children, fp.path[0] as usize);
        for i in 1..=fp.last_index() {
            node = Self::child_mut(node.children.make_mut(), fp.path[i] as usize);
        }
        &mut node.value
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
}
