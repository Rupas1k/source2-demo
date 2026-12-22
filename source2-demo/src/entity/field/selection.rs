use super::FieldModel;
use crate::parser::FieldSelection;
use crate::Class;

#[derive(Clone, Default)]
pub(crate) enum Selection {
    #[default]
    Skip,
    All,
    Children(Box<Children>),
}

#[derive(Clone, Default)]
pub(crate) struct Children {
    // Fixed array indices can be large, so store only selected entries.
    fixed: Vec<(u16, Selection)>,
    any: Selection,
}

impl Selection {
    fn insert(&mut self, path: &[u16], wildcards: u8) {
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
        let child = if wildcards & 1 != 0 {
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
        child.insert(rest, wildcards >> 1);
    }

    #[inline]
    pub(crate) fn retains(&self, path: &[u16]) -> bool {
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

impl Class {
    pub(crate) fn selection_mask(&self, filters: &[FieldSelection]) -> Box<[Selection]> {
        let mut roots = vec![Selection::Skip; self.serializer.fields.len()];
        let mut name = String::new();
        for filter in filters {
            for &(matches, paths) in filter.sets {
                if !matches(self.name()) {
                    continue;
                }
                for parts in paths {
                    let mut wildcards = 0u8;
                    let Some(path) = self.serializer.resolve_path(parts.iter().copied(), |slot| {
                        wildcards |= 1 << slot;
                        Some(())
                    }) else {
                        continue;
                    };
                    let (root, rest) = path.as_slice().split_first().unwrap();
                    roots[*root as usize].insert(rest, wildcards >> 1);
                }
            }
            if let Some(keep) = filter.roots {
                for (root, field) in roots.iter_mut().zip(&self.serializer.fields) {
                    name.clear();
                    field.append_name(&mut name);
                    if keep(
                        self.name(),
                        &name,
                        !matches!(field.model, FieldModel::Value),
                    ) {
                        *root = Selection::All;
                    }
                }
            }
        }
        if roots.iter().all(|root| matches!(root, Selection::Skip)) {
            roots.clear();
        }
        roots.into_boxed_slice()
    }
}
