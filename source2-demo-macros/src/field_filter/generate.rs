//! Token streams for tracking, capture, and rewrite methods.

use super::predicate::Predicate;
use super::FieldFilter;
use proc_macro2::TokenStream;
use quote::quote;

pub(super) fn emit_predicate(target: &TokenStream, predicate: &Predicate) -> TokenStream {
    match predicate {
        Predicate::Equal(value) => quote! { #target == #value },
        Predicate::TrackRoot(value) => {
            let short_name = !value.value().contains('.');
            quote! {
                (#target == #value
                    || #target.starts_with(::core::concat!(#value, "."))
                    || (#short_name && #target.ends_with(::core::concat!(".", #value))))
            }
        }
        Predicate::StartsWith(value) => quote! { #target.starts_with(#value) },
        Predicate::EndsWith(value) => quote! { #target.ends_with(#value) },
        Predicate::Contains(value) => quote! { #target.contains(#value) },
        Predicate::Any(predicates) => {
            let predicates = predicates.iter().map(|predicate| emit_predicate(target, predicate));
            quote! { false #( || (#predicates) )* }
        }
        Predicate::All(predicates) => {
            let predicates = predicates.iter().map(|predicate| emit_predicate(target, predicate));
            quote! { true #( && (#predicates) )* }
        }
        Predicate::Not(predicate) => {
            let predicate = emit_predicate(target, predicate);
            quote! { !(#predicate) }
        }
    }
}

pub(crate) fn tracking_method(filters: &[FieldFilter], callbacks: &[FieldFilter]) -> TokenStream {
    if filters.is_empty()
        || filters
            .iter()
            .chain(callbacks)
            .any(|f| f.class.is_none() && f.set.is_none() && !f.has_field())
    {
        return TokenStream::new();
    }
    let sets = filters.iter().filter_map(|f| {
        let set = f.set.as_ref()?;
        let class = f.class.clone().unwrap_or_else(|| quote!(true));
        Some(quote!((|_class_name| #class, <#set as ::source2_demo::FieldSet>::COMPILED)))
    });
    let tracked = filters.iter().filter(|f| f.set.is_none()).map(|f| f.matches_pair(f.matches_field()));
    let required = callbacks.iter().map(|f| {
        let field = f.matches_field();
        f.matches_pair(match &f.descendants {
            Some(nested) => quote!((#field) || (_has_children && (#nested))),
            None => field,
        })
    });
    let paths = quote! {
        fn tracked_field_sets(&self) -> &'static [::source2_demo::__paths::TrackedFields] {
            &[#(#sets),*]
        }
    };
    if callbacks.is_empty() && filters.iter().all(|f| f.set.is_some()) {
        return paths;
    }
    quote! {
        #paths
        fn field_tracking_filter(&self) -> ::core::option::Option<fn(&str, &str, bool) -> bool> {
            ::core::option::Option::Some(|_class_name, field_name, _has_children| false #( || (#tracked) )* #( || (#required) )*)
        }
    }
}

fn capture_filter(filters: &[FieldFilter]) -> TokenStream {
    if filters.is_empty() || filters.iter().any(|f| f.class.is_none() && !f.has_field()) {
        return TokenStream::new();
    }
    let pairs = filters.iter().map(|f| f.matches_pair(f.matches_field()));
    quote! {
        fn field_capture_filter(&self) -> ::core::option::Option<fn(&str, &str) -> bool> {
            ::core::option::Option::Some(|_class_name, field_name| false #( || (#pairs) )*)
        }
    }
}

pub(crate) fn capture_methods(filters: &[FieldFilter], mut gate: Option<TokenStream>, contextual: bool) -> TokenStream {
    let mut methods = TokenStream::new();
    if !filters.is_empty() && filters.iter().all(|f| f.class.is_some()) {
        let classes = filters.iter().filter_map(|f| f.class.as_ref());
        let explicit = gate.unwrap_or_else(|| quote!(true));
        gate = Some(quote! {
            (#explicit) && {
                let _class_name = entity.class().name();
                false #( || (#classes) )*
            }
        });
    }
    if let Some(handler) = gate {
        let signature = if contextual {
            quote!(
                should_capture_entity_fields_with_context(
                    &self,
                    ctx: &::source2_demo::Context,
                    event: ::source2_demo::EntityEvents,
                    entity: &::source2_demo::Entity,
                )
            )
        } else {
            quote!(should_capture_entity_fields(&self, entity: &::source2_demo::Entity))
        };
        methods.extend(quote! {
            fn #signature -> bool {
                #handler
            }
        });
    }

    if filters.iter().any(FieldFilter::has_field) {
        methods.extend(capture_filter(filters));
    }
    methods
}

pub(crate) fn rewrite_method(filters: &[FieldFilter], raw_handler: bool) -> TokenStream {
    if raw_handler {
        return TokenStream::new();
    }
    let pairs = filters.iter().map(|filter| {
        let field = match &filter.field {
            Some(predicate) => quote! { _field.is_none_or(|field_name| #predicate) },
            None => quote!(true),
        };
        filter.matches_pair(field)
    });
    quote! {
        fn field_rewrite_filter(&self) -> fn(&str, ::core::option::Option<&str>) -> bool {
            |_class_name, _field| false #( || (#pairs) )*
        }
    }
}
