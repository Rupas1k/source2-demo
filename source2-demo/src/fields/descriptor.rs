use super::Segment;
use crate::entity::field::FieldPath;
use crate::Class;
use std::rc::Rc;

/// A field path declared by [`fields!`](crate::fields!).
///
/// Reading, observing, rewriting, and selective decoding all use this
/// descriptor. Its representation stays private so path compilation and
/// matching can change without an API break.
///
/// [`Field::matches`] compares the declared spelling. A `*` matches one
/// numeric component. Observers and rewriters resolve the path through the
/// class serializer, so a short name, a send-node prefix, a pointer, and a
/// nested vector refer to the same field as the reader.
pub struct Field {
    parts: &'static [Segment<'static>],
}

impl Field {
    #[doc(hidden)]
    pub const fn new(parts: &'static [Segment<'static>]) -> Self {
        Self { parts }
    }

    #[doc(hidden)]
    pub const fn parts(&self) -> &'static [Segment<'static>] {
        self.parts
    }

    /// Whether `name` is this field's declared spelling.
    ///
    /// Components separated by `.` must match. A wildcard matches one component
    /// made only of digits, including a zero-padded index such as `0001`.
    pub fn matches(&self, name: &str) -> bool {
        let mut components = name.split('.');
        for part in self.parts {
            let Some(component) = components.next() else {
                return false;
            };
            if part.wildcard {
                if component.is_empty() || !component.bytes().all(|byte| byte.is_ascii_digit()) {
                    return false;
                }
            } else if component != part.text {
                return false;
            }
        }
        components.next().is_none()
    }

    #[doc(hidden)]
    #[inline]
    pub fn matches_path(&self, class: &Class, path: &FieldPath) -> bool {
        class.matches_declared(self.parts, path)
    }

    #[doc(hidden)]
    #[inline]
    pub fn matches_components(&self, class: &Class, components: &[u16]) -> bool {
        if components.is_empty() || components.len() > 7 {
            return false;
        }
        let mut stored = FieldPath::default().path;
        stored[..components.len()].copy_from_slice(components);
        let path = FieldPath {
            path: stored,
            last: (components.len() - 1) as u8,
        };
        self.matches_path(class, &path)
    }

    #[doc(hidden)]
    #[inline]
    pub fn name_matches(
        class: &Class,
        path: &FieldPath,
        cached: &mut Option<Rc<str>>,
        needle: &str,
        compare: NameCompare,
    ) -> bool {
        let name = cached_name(class, path, cached);
        match compare {
            NameCompare::Equal => name == needle,
            NameCompare::StartsWith => name.starts_with(needle),
            NameCompare::EndsWith => name.ends_with(needle),
            NameCompare::Contains => name.contains(needle),
        }
    }
}

/// How a string predicate compares a resolved field name.
///
/// Generated observers and rewriters pass this to [`Field::name_matches`].
#[doc(hidden)]
#[derive(Clone, Copy)]
pub enum NameCompare {
    /// The field name equals the needle.
    Equal,
    /// The field name starts with the needle.
    StartsWith,
    /// The field name ends with the needle.
    EndsWith,
    /// The field name contains the needle.
    Contains,
}

fn cached_name<'a>(class: &Class, path: &FieldPath, cached: &'a mut Option<Rc<str>>) -> &'a str {
    if cached.is_none() {
        *cached = Some(class.serializer.get_name(path));
    }
    cached.as_deref().expect("cached field name")
}
