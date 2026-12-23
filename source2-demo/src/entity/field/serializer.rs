use crate::entity::field::*;
use crate::error::SerializerError;
use crate::HashMap;
use std::cell::{RefCell, UnsafeCell};
use std::fmt::Write;
use std::rc::Rc;

struct CacheCell<T>(UnsafeCell<T>);

impl<T> CacheCell<T> {
    fn new(value: T) -> Self {
        Self(UnsafeCell::new(value))
    }

    #[inline(always)]
    fn get(&self) -> &T {
        unsafe { &*self.0.get() }
    }
}

const MAX_MISSING_PATHS: usize = 64;

#[derive(Default)]
struct PathCache {
    first: Option<(Box<str>, Option<FieldPath>)>,
    others: HashMap<Box<str>, Option<FieldPath>>,
    misses: usize,
}

impl PathCache {
    #[inline]
    fn get(&self, name: &str) -> Option<Option<FieldPath>> {
        let (key, path) = self.first.as_ref()?;
        if key.as_ref() == name {
            Some(*path)
        } else {
            self.others.get(name).copied()
        }
    }

    fn insert(&mut self, name: &str, path: Option<FieldPath>) {
        if path.is_none() {
            if self.misses == MAX_MISSING_PATHS {
                return;
            }
            self.misses += 1;
        }
        if self.first.is_none() {
            self.first = Some((name.into(), path));
        } else {
            self.others.insert(name.into(), path);
        }
    }
}

#[derive(Clone)]
pub(crate) struct Serializer {
    pub(crate) fields: Vec<Rc<SerializerField>>,
    fp_cache: Rc<RefCell<PathCache>>,
    name_cache: Rc<CacheCell<HashMap<FieldPath, Rc<str>>>>,
}

impl Default for Serializer {
    fn default() -> Self {
        Self {
            fields: Vec::new(),
            fp_cache: Rc::default(),
            name_cache: Rc::new(CacheCell::new(HashMap::default())),
        }
    }
}

fn segments(name: &str) -> impl Iterator<Item = Segment<'_>> + Clone {
    name.split('.').map(|text| Segment {
        text,
        wildcard: text == "*",
        index: text.parse().ok(),
    })
}

enum Visit<'a> {
    Field(&'a SerializerField),
    /// `more` keeps the dot that separates a structured-vector index from its child.
    Index {
        value: u16,
        more: bool,
    },
    Dot,
}

struct Position<'a> {
    field: &'a SerializerField,
    /// The path ends on this value-vector element or structured-vector slot.
    at_element: bool,
}

impl Serializer {
    /// One descent for names, types, and decoders.
    ///
    /// A component past the field is an index. A structured vector then takes
    /// one more component for the child field. A pointer does not. A path that
    /// ends on a structured-vector slot stops there.
    #[inline(always)]
    fn walk<'a>(&'a self, fp: &FieldPath, mut visit: impl FnMut(Visit<'a>)) -> Position<'a> {
        let mut serializer = self;
        let mut field = &serializer.fields[fp.path[0] as usize];
        let mut i = 0usize;
        loop {
            visit(Visit::Field(field));
            let next = i + 1;
            match &field.model {
                FieldModel::Value => {
                    return Position {
                        field,
                        at_element: false,
                    };
                }
                FieldModel::Array => {
                    if next <= fp.last_index() {
                        visit(Visit::Index {
                            value: fp.path[next],
                            more: false,
                        });
                    }
                    return Position {
                        field,
                        at_element: false,
                    };
                }
                FieldModel::ValueVector(_) => {
                    let at_element = next == fp.last_index();
                    if next <= fp.last_index() {
                        visit(Visit::Index {
                            value: fp.path[next],
                            more: false,
                        });
                    }
                    return Position { field, at_element };
                }
                FieldModel::Vector(inner) => {
                    if next > fp.last_index() {
                        return Position {
                            field,
                            at_element: false,
                        };
                    }
                    let index = fp.path[next];
                    if next == fp.last_index() {
                        visit(Visit::Index {
                            value: index,
                            more: false,
                        });
                        return Position {
                            field,
                            at_element: true,
                        };
                    }
                    visit(Visit::Index {
                        value: index,
                        more: true,
                    });
                    i = next + 1;
                    serializer = inner;
                }
                FieldModel::Pointer(inner) => {
                    if next > fp.last_index() {
                        return Position {
                            field,
                            at_element: false,
                        };
                    }
                    visit(Visit::Dot);
                    i = next;
                    serializer = inner;
                }
            }
            field = &serializer.fields[fp.path[i] as usize];
        }
    }

    #[inline]
    pub(crate) fn get_name(&self, fp: &FieldPath) -> Rc<str> {
        if let Some(name) = self.name_cache.get().get(fp) {
            return name.clone();
        }

        let mut name = String::new();
        self.walk(fp, |visit| match visit {
            Visit::Field(field) => field.append_name(&mut name),
            Visit::Index { value, more } => {
                write!(name, ".{value:04}").unwrap();
                if more {
                    name.push('.');
                }
            }
            Visit::Dot => name.push('.'),
        });
        let name = Rc::<str>::from(name);
        unsafe {
            (*self.name_cache.0.get()).insert(*fp, name.clone());
        }
        name
    }

    #[inline]
    pub(crate) fn get_type(&self, fp: &FieldPath) -> &FieldType {
        let position = self.walk(fp, |_| {});
        match &position.field.model {
            FieldModel::ValueVector(_) if position.at_element => {
                position.field.field_type.generic.as_ref().unwrap()
            }
            _ => position.field.field_type.as_ref(),
        }
    }

    /// Returns the decoder and whether this write updates a container
    /// (a vector length or pointer presence flag).
    #[inline]
    pub(crate) fn get_decoder(&self, fp: &FieldPath) -> (&FieldDecoder, bool) {
        let position = self.walk(fp, |_| {});
        match &position.field.model {
            FieldModel::Value | FieldModel::Array => (&position.field.decoder, false),
            FieldModel::ValueVector(decoder) => {
                if position.at_element {
                    (decoder, false)
                } else {
                    (&position.field.decoder, true)
                }
            }
            FieldModel::Vector(_) => (&position.field.decoder, !position.at_element),
            FieldModel::Pointer(_) => (&position.field.decoder, true),
        }
    }

    #[inline]
    pub(crate) fn get_path(&self, name: &str) -> Result<FieldPath, SerializerError> {
        if let Some(path) = self.fp_cache.borrow().get(name) {
            return path.ok_or_else(|| SerializerError::NoFieldPath(name.to_string()));
        }
        let path = self.resolve::<0>(segments(name)).map(|(path, _)| path);
        self.fp_cache.borrow_mut().insert(name, path);
        path.ok_or_else(|| SerializerError::NoFieldPath(name.to_string()))
    }

    pub(crate) fn resolve<'a, const N: usize>(
        &self,
        parts: impl Iterator<Item = Segment<'a>> + Clone,
    ) -> Option<(FieldPath, [u8; N])> {
        let mut slots = [0; N];
        let mut next = slots.iter_mut();
        let fp = self.resolve_path(parts, false, |slot| {
            *next.next()? = slot;
            Some(())
        })?;
        (next.len() == 0).then_some((fp, slots))
    }

    pub(crate) fn resolve_pattern(
        &self,
        parts: &[Segment],
        allow_subtree: bool,
    ) -> Option<FieldPattern> {
        let mut wildcards = WildcardMask::default();
        let path = self.resolve_path(parts.iter().copied(), allow_subtree, |slot| {
            wildcards.record(slot);
            Some(())
        })?;
        Some(FieldPattern { path, wildcards })
    }

    fn resolve_path<'a>(
        &self,
        parts: impl Iterator<Item = Segment<'a>> + Clone,
        allow_subtree: bool,
        mut wildcard: impl FnMut(u8) -> Option<()>,
    ) -> Option<FieldPath> {
        let mut parts = parts.peekable();
        let mut serializer = self;
        let mut fp = FieldPath::default();
        loop {
            let first = parts.next()?.text;
            let (index, field) = serializer.fields.iter().enumerate().find(|(_, field)| {
                // Only consume a send-node prefix if the complete name matches.
                if let Some(node) = field.send_node.as_deref() {
                    let mut prefix = node.split('.');
                    if prefix.next() == Some(first) {
                        let mut rest = parts.clone();
                        if prefix.all(|name| rest.next().is_some_and(|p| p.text == name))
                            && rest
                                .next()
                                .is_some_and(|p| p.text == field.var_name.as_ref())
                        {
                            parts = rest;
                            return true;
                        }
                    }
                }
                first == field.var_name.as_ref()
            })?;
            *fp.path.get_mut(usize::from(fp.last))? = index as u16;
            if parts.peek().is_none() {
                break;
            }
            fp.last += 1;
            match &field.model {
                FieldModel::Value => return None,
                FieldModel::Pointer(inner) => serializer = inner,
                FieldModel::Array | FieldModel::ValueVector(_) | FieldModel::Vector(_) => {
                    let part = parts.next()?;
                    let value = if part.wildcard {
                        wildcard(fp.last)?;
                        0
                    } else {
                        part.index?
                    };
                    *fp.path.get_mut(usize::from(fp.last))? = value;
                    if let FieldModel::Vector(inner) = &field.model {
                        // A structured element is a selectable subtree, not a scalar handle.
                        if allow_subtree && parts.peek().is_none() {
                            break;
                        }
                        serializer = inner;
                        fp.last += 1;
                    } else {
                        if parts.next().is_some() {
                            return None;
                        }
                        break;
                    }
                }
            }
        }
        Some(fp)
    }

    pub(crate) fn get_paths<'a>(
        &'a self,
        fp: &'a mut FieldPath,
        st: &'a FieldState,
    ) -> Vec<FieldPath> {
        self.fields
            .iter()
            .enumerate()
            .flat_map(|(i, f)| {
                fp.path[fp.last_index()] = i as u16;
                f.get_paths(fp, st)
            })
            .collect::<Vec<_>>()
    }
}
