//! Field filters are parsed from attributes, checked as predicates, then
//! turned into the methods observers and rewriters implement.

mod generate;
mod parse;
mod predicate;

pub(crate) use generate::{capture_methods, rewrite_method, tracking_method};
pub(crate) use parse::name_filter;

use proc_macro2::TokenStream;
use quote::quote;

#[derive(Default)]
pub(crate) struct FieldFilter {
    set: Option<syn::Path>,
    class: Option<TokenStream>,
    field: Option<TokenStream>,
    descendants: Option<TokenStream>,
}

impl FieldFilter {
    pub(crate) fn has_field(&self) -> bool {
        self.field.is_some()
    }

    pub(crate) fn matches_entity(&self) -> TokenStream {
        match &self.class {
            Some(class) => quote! {{ let _class_name = entity.class().name(); #class }},
            None => quote!(true),
        }
    }

    pub(crate) fn matches_field(&self) -> TokenStream {
        self.field.clone().unwrap_or_else(|| quote!(true))
    }

    fn matches_pair(&self, field: TokenStream) -> TokenStream {
        match &self.class {
            Some(class) => quote! { (#class) && (#field) },
            None => field,
        }
    }
}
