use crate::entity::field::*;
use crate::error::SerializerError;
use crate::fields::Segment;
use crate::HashMap;
use std::cell::{RefCell, UnsafeCell};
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
    pub(crate) fields: Vec<Rc<Field>>,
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

impl Serializer {
    #[inline]
    pub(crate) fn get_name(&self, fp: &FieldPath) -> Rc<str> {
        if let Some(name) = self.name_cache.get().get(fp) {
            return name.clone();
        }

        let mut i = 0;
        let mut current_serializer = self;
        let mut current_field = &current_serializer.fields[fp.path[i] as usize];
        let mut name = String::new();
        loop {
            current_field.append_name(&mut name);
            i += 1;
            match &current_field.model {
                FieldModel::Array | FieldModel::ValueVector(_) => {
                    if i > fp.last_index() {
                        break;
                    }

                    name += &format!(".{:04}", fp.path[i]);

                    break;
                }
                FieldModel::Vector(serializer) => {
                    if i > fp.last_index() {
                        break;
                    }

                    name += &format!(".{:04}.", fp.path[i]);

                    i += 1;

                    current_serializer = serializer;
                }
                FieldModel::Pointer(serializer) => {
                    if i > fp.last_index() {
                        break;
                    }

                    name += ".";

                    current_serializer = serializer;
                }
                FieldModel::Value => break,
            }
            current_field = &current_serializer.fields[fp.path[i] as usize];
        }
        let name = Rc::<str>::from(name);
        unsafe {
            (*self.name_cache.0.get()).insert(*fp, name.clone());
        }
        name
    }

    #[inline]
    pub(crate) fn get_type(&self, fp: &FieldPath) -> &FieldType {
        let mut i = 0;
        let mut current_serializer = self;
        let mut current_field = &current_serializer.fields[fp.path[i] as usize];
        loop {
            i += 1;
            match &current_field.model {
                FieldModel::Value | FieldModel::Array => return current_field.field_type.as_ref(),
                FieldModel::ValueVector(_) => {
                    if i == fp.last_index() {
                        return current_field.field_type.as_ref().generic.as_ref().unwrap();
                    }
                    return current_field.field_type.as_ref();
                }
                FieldModel::Vector(serializer) => {
                    if i >= fp.last_index() {
                        return current_field.field_type.as_ref();
                    }

                    i += 1;

                    current_serializer = serializer;
                }
                FieldModel::Pointer(serializer) => {
                    if i > fp.last_index() {
                        return current_field.field_type.as_ref();
                    }

                    current_serializer = serializer;
                }
            }
            current_field = &current_serializer.fields[fp.path[i] as usize];
        }
    }

    /// Returns the decoder and whether this write updates a container
    /// (a vector length or pointer presence flag).
    #[inline]
    pub(crate) fn get_decoder(&self, fp: &FieldPath) -> (&FieldDecoder, bool) {
        let mut field = &self.fields[fp.path[0] as usize];
        let mut i = 0;
        loop {
            i += 1;
            match &field.model {
                FieldModel::Value | FieldModel::Array => return (&field.decoder, false),
                FieldModel::ValueVector(decoder) => {
                    if i == fp.last_index() {
                        return (decoder, false);
                    }
                    return (&field.decoder, true);
                }
                FieldModel::Vector(serializer) => {
                    if i >= fp.last_index() {
                        return (&field.decoder, i > fp.last_index());
                    }
                    i += 1;
                    field = &serializer.fields[fp.path[i] as usize];
                }
                FieldModel::Pointer(serializer) => {
                    if i > fp.last_index() {
                        return (&field.decoder, true);
                    }
                    field = &serializer.fields[fp.path[i] as usize];
                }
            }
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

    pub(crate) fn indexed_path<const N: usize>(&self, name: &str) -> Option<(FieldPath, [u8; N])> {
        if N == 0 {
            return None;
        }
        self.resolve(segments(name))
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

    pub(crate) fn resolve_path<'a>(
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
