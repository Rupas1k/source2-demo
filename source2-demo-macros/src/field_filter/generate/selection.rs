use super::{class_name_predicate, emit_predicate, with_class, FieldFilter, Predicate, Tracking};
use proc_macro2::TokenStream;
use quote::{format_ident, quote};

/// Keep a container whenever a nested match is still possible.
fn emit_descendants(predicate: &Predicate) -> TokenStream {
    match predicate {
        Predicate::Equal(value) => descendant_below(value),
        Predicate::StartsWith(value) => {
            let below = descendant_below(value);
            quote!(field_name.starts_with(#value) || #below)
        }
        Predicate::Any(predicates) => {
            let parts = predicates.iter().map(emit_descendants);
            quote!(false #( || (#parts) )*)
        }
        Predicate::All(predicates) => {
            let parts = predicates.iter().map(emit_descendants);
            quote!(true #( && (#parts) )*)
        }
        Predicate::Descriptor(_) => quote!(false),
        Predicate::EndsWith(_) | Predicate::Contains(_) | Predicate::Not(_) => quote!(true),
    }
}

fn descendant_below(value: &syn::LitStr) -> TokenStream {
    quote!(#value.strip_prefix(field_name).is_some_and(|suffix| suffix.starts_with('.')))
}

fn precise_parts(predicate: &Predicate) -> Vec<TokenStream> {
    match predicate {
        Predicate::Descriptor(expr) => vec![quote!(#expr.parts())],
        Predicate::Any(predicates) | Predicate::All(predicates) => predicates.iter().flat_map(precise_parts).collect(),
        Predicate::Not(_) => Vec::new(),
        _ => Vec::new(),
    }
}

fn precise_set(index: usize, class: TokenStream, parts: &[TokenStream]) -> (TokenStream, TokenStream) {
    let name = format_ident!("PATHS_{index}");
    let declaration = quote! {
        const #name: &'static [&'static [::source2_demo::__paths::Segment<'static>]] =
            &[#(#parts),*];
    };
    let set = quote!((|_class_name| #class, #name));
    (declaration, set)
}

pub(crate) fn tracking_method(filters: &[Tracking], callbacks: &[FieldFilter]) -> TokenStream {
    if !cfg!(feature = "entity-field-selection") {
        return TokenStream::new();
    }
    tracking_sets(filters, callbacks)
}

pub(super) fn tracking_sets(filters: &[Tracking], callbacks: &[FieldFilter]) -> TokenStream {
    if filters.is_empty() || callbacks.iter().any(|filter| !filter.class_is_some() && !filter.has_field()) {
        return TokenStream::new();
    }
    let mut sets: Vec<TokenStream> = filters
        .iter()
        .map(|Tracking { class, set }| quote!((|_class_name| #class, <#set as ::source2_demo::__paths::FieldSet>::COMPILED)))
        .collect();
    let mut declarations = Vec::new();
    let mut broad = Vec::new();
    for callback in callbacks {
        let Some(field) = callback.field.as_ref() else {
            broad.push(class_name_predicate(callback));
            continue;
        };
        let parts = precise_parts(&field.expr);
        if !field.analysis.declared_only() {
            let name = emit_predicate(&quote!(field_name), &field.expr);
            let nested = emit_descendants(&field.expr);
            broad.push(with_class(callback, quote!((#name) || (_has_children && (#nested)))));
        }
        if !parts.is_empty() {
            let (declaration, set) = precise_set(declarations.len(), class_name_predicate(callback), &parts);
            declarations.push(declaration);
            sets.push(set);
        }
    }
    let paths = quote! {
        fn tracked_field_sets(&self) -> &'static [::source2_demo::__paths::TrackedFields] {
            #(#declarations)*
            &[#(#sets),*]
        }
    };
    if broad.is_empty() {
        return paths;
    }
    quote! {
        #paths
        fn field_tracking_filter(&self) -> ::core::option::Option<fn(&str, &str, bool) -> bool> {
            ::core::option::Option::Some(|_class_name, field_name, _has_children| false #( || (#broad) )*)
        }
    }
}
