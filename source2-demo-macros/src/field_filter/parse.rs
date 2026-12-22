//! Attribute syntax: which keys are present, and that each key appears once.

use super::predicate::{may_match_descendant, string_predicate};
use super::FieldFilter;
use proc_macro2::TokenStream;
use quote::quote;
use syn::{Attribute, Meta};

pub(super) fn path_is(path: &syn::Path, name: &str) -> bool {
    path.segments.last().is_some_and(|segment| segment.ident == name)
}

pub(crate) fn name_filter(attr: &Attribute, key: &str, target: TokenStream) -> syn::Result<TokenStream> {
    if matches!(attr.meta, Meta::Path(_)) || matches!(&attr.meta, Meta::List(list) if list.tokens.is_empty()) {
        return Ok(quote!(true));
    }
    if let Ok(name) = attr.parse_args::<syn::LitStr>() {
        return Ok(quote!(#target == #name));
    }
    let mut predicate = None;
    attr.parse_nested_meta(|meta| {
        if !meta.path.is_ident(key) || predicate.is_some() {
            return Err(meta.error(format!("expected a single `{key} = ...` filter")));
        }
        predicate = Some(string_predicate(&target, &meta.value()?.parse()?, false)?);
        Ok(())
    })?;
    predicate.ok_or_else(|| syn::Error::new_spanned(attr, "expected a name filter"))
}

impl FieldFilter {
    pub(crate) fn parse(attr: &Attribute) -> syn::Result<Self> {
        let mut filter = Self::default();
        if matches!(attr.meta, Meta::Path(_)) {
            return Ok(filter);
        }
        attr.parse_nested_meta(|meta| {
            if path_is(attr.path(), "track_field") && meta.path.is_ident("fields") {
                if filter.field.is_some() {
                    return Err(meta.error("use one field or fields filter per track_field attribute"));
                }
                let set: syn::Path = meta.value()?.parse()?;
                filter.field = Some(quote!(<#set as ::source2_demo::FieldSet>::matches_root(field_name)));
                return Ok(());
            }
            let (slot, target) = if path_is(&meta.path, "class") {
                (&mut filter.class, quote!(_class_name))
            } else if path_is(&meta.path, "field") {
                (&mut filter.field, quote!(field_name))
            } else {
                return Err(meta.error("expected `class = ...` or `field = ...`"));
            };
            if slot.is_some() {
                return Err(meta.error("duplicate filter"));
            }
            let expr = meta.value()?.parse()?;
            let track_root = path_is(attr.path(), "track_field") && path_is(&meta.path, "field");
            *slot = Some(string_predicate(&target, &expr, track_root)?);
            if path_is(&meta.path, "field") {
                filter.descendants = Some(may_match_descendant(&expr)?);
            }
            Ok(())
        })?;
        Ok(filter)
    }
}
