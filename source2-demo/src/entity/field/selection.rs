use super::{FieldModel, WildcardMask};
use crate::parser::FieldSelection;
use crate::Class;

#[derive(Clone, Default)]
enum Node {
    #[default]
    Skip,
    All,
    Children(Box<Children>),
}

#[derive(Clone, Default)]
struct Children {
    // Fixed array indices can be large, so store only selected entries.
    fixed: Vec<(u16, Node)>,
    any: Node,
}

impl Node {
    fn insert(&mut self, path: &[u16], wildcards: WildcardMask) {
        let Some((&index, rest)) = path.split_first() else {
            *self = Self::All;
            return;
        };
        if matches!(self, Self::Skip) {
            *self = Self::Children(Box::default());
        }
        let Self::Children(children) = self else {
            return;
        };
        let child = if wildcards.contains(0) {
            &mut children.any
        } else {
            let fixed = &mut children.fixed;
            let i = fixed
                .binary_search_by_key(&index, |&(key, _)| key)
                .unwrap_or_else(|i| {
                    fixed.insert(i, (index, Self::Skip));
                    i
                });
            &mut fixed[i].1
        };
        child.insert(rest, wildcards.without_root());
    }

    #[inline]
    fn retains(&self, path: &[u16]) -> bool {
        match self {
            Self::Skip => false,
            Self::All => true,
            Self::Children(children) => children.retains(path),
        }
    }
}

impl Children {
    fn retains(&self, path: &[u16]) -> bool {
        // Ancestors carry pointer state and vector lengths, including truncations.
        let Some((&index, rest)) = path.split_first() else {
            return true;
        };
        self.any.retains(rest)
            || self
                .fixed
                .binary_search_by_key(&index, |&(key, _)| key)
                .is_ok_and(|i| self.fixed[i].1.retains(rest))
    }
}

#[derive(Clone, Default)]
pub(crate) struct Selection {
    pub(crate) roots: Box<[bool]>,
    nested: Vec<(u16, Node)>,
}

impl Selection {
    fn insert(&mut self, count: usize, root: u16, path: &[u16], wildcards: WildcardMask) {
        if self.roots.is_empty() {
            self.roots = vec![false; count].into_boxed_slice();
        }
        let selected = &mut self.roots[root as usize];
        // A selected root without a nested mask retains its entire subtree.
        if path.is_empty() {
            self.nested.retain(|(index, _)| *index != root);
        } else if !*selected {
            let mut node = Node::Skip;
            node.insert(path, wildcards);
            self.nested.push((root, node));
        } else if let Some((_, node)) = self.nested.iter_mut().find(|(index, _)| *index == root) {
            node.insert(path, wildcards);
        }
        *selected = true;
    }

    #[inline]
    pub(crate) fn retains(&self, fp: &super::FieldPath) -> bool {
        let root = fp.path[0];
        self.roots.get(root as usize).copied().unwrap_or(false)
            && (fp.last == 0
                || self.nested.is_empty()
                || self.retains_child(root, &fp.as_slice()[1..]))
    }

    fn retains_child(&self, root: u16, path: &[u16]) -> bool {
        self.nested
            .iter()
            .find(|(index, _)| *index == root)
            .is_none_or(|(_, node)| node.retains(path))
    }
}

impl Class {
    pub(crate) fn selection_mask(&self, filters: &[FieldSelection]) -> Selection {
        let mut mask = Selection::default();
        let count = self.serializer.fields.len();
        let mut name = String::new();
        for filter in filters {
            for &(matches, paths) in filter.sets {
                if !matches(self.name()) {
                    continue;
                }
                for parts in paths {
                    let mut wildcards = WildcardMask::default();
                    let Some(path) =
                        self.serializer
                            .resolve_path(parts.iter().copied(), true, |slot| {
                                wildcards.record(slot);
                                Some(())
                            })
                    else {
                        continue;
                    };
                    mask.insert(
                        count,
                        path.path[0],
                        &path.as_slice()[1..],
                        wildcards.without_root(),
                    );
                }
            }
            if let Some(keep) = filter.roots {
                for (index, field) in self.serializer.fields.iter().enumerate() {
                    name.clear();
                    field.append_name(&mut name);
                    if keep(
                        self.name(),
                        &name,
                        !matches!(field.model, FieldModel::Value),
                    ) {
                        mask.insert(count, index as u16, &[], WildcardMask::default());
                    }
                }
            }
        }
        mask
    }
}
