//! Field filters are parsed from attributes, checked as predicates, then
//! turned into the methods observers and rewriters implement.

mod generate;
mod parse;
mod predicate;

pub(crate) use generate::{capture_methods, rewrite_method, tracking_method};
pub(crate) use parse::{entity_callback, name_filter};
use predicate::Predicate;

use proc_macro2::TokenStream;
use quote::quote;

pub(crate) struct Tracking {
    class: TokenStream,
    set: syn::Path,
}

#[derive(Default)]
pub(crate) struct FieldFilter {
    class: Option<Predicate>,
    field: Option<predicate::FieldPredicate>,
}

impl FieldFilter {
    pub(crate) fn has_field(&self) -> bool {
        self.field.is_some()
    }

    pub(crate) fn contains_descriptor(&self) -> bool {
        self.field.as_ref().is_some_and(|p| p.analysis.has_descriptor)
    }

    pub(crate) fn class_is_some(&self) -> bool {
        self.class.is_some()
    }

    /// Class predicate against `entity.class().name()`, or `true`.
    pub(crate) fn matches_entity(&self) -> TokenStream {
        generate::emit_optional_class(self.class.as_ref(), &quote!(entity.class().name()))
    }

    /// Per-write check. Descriptors use the numeric path on `update`.
    pub(crate) fn matches_update(&self) -> TokenStream {
        match &self.field {
            Some(field) => generate::emit_update(&field.expr),
            None => quote!(true),
        }
    }

    pub(crate) fn update_needs_name(&self) -> bool {
        self.field.as_ref().is_some_and(|p| p.analysis.needs_name)
    }

    /// Rewrite callback check. A numeric path is authoritative for a descriptor.
    /// Textual matching is only the fallback when the caller has no path.
    pub(crate) fn matches_rewrite_field(&self) -> TokenStream {
        match &self.field {
            Some(field) => generate::emit_rewrite_field(&field.expr),
            None => quote!(true),
        }
    }
}
