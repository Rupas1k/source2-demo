//! Token streams for tracking, capture, and rewrite methods.

use super::predicate::Predicate;
use super::{FieldFilter, Tracking};
use proc_macro2::TokenStream;
use quote::quote;

mod capture;
mod rewrite;
mod selection;

pub(crate) use capture::capture_methods;
pub(crate) use rewrite::rewrite_method;
pub(crate) use selection::tracking_method;

fn emit(predicate: &Predicate, atom: &impl Fn(&Predicate) -> TokenStream) -> TokenStream {
    match predicate {
        Predicate::Any(predicates) => {
            let predicates = predicates.iter().map(|predicate| emit(predicate, atom));
            quote! { false #( || (#predicates) )* }
        }
        Predicate::All(predicates) => {
            let predicates = predicates.iter().map(|predicate| emit(predicate, atom));
            quote! { true #( && (#predicates) )* }
        }
        Predicate::Not(predicate) => {
            let predicate = emit(predicate, atom);
            quote! { !(#predicate) }
        }
        other => atom(other),
    }
}

pub(super) fn emit_predicate(target: &TokenStream, predicate: &Predicate) -> TokenStream {
    emit(predicate, &|atom| match atom {
        Predicate::Equal(value) => quote! { #target == #value },
        Predicate::StartsWith(value) => quote! { #target.starts_with(#value) },
        Predicate::EndsWith(value) => quote! { #target.ends_with(#value) },
        Predicate::Contains(value) => quote! { #target.contains(#value) },
        Predicate::Descriptor(expr) => quote! { #expr.matches(#target) },
        Predicate::Any(_) | Predicate::All(_) | Predicate::Not(_) => {
            unreachable!("combinators are walked by emit")
        }
    })
}

pub(super) fn emit_optional_class(class: Option<&Predicate>, target: &TokenStream) -> TokenStream {
    match class {
        Some(class) => emit_predicate(target, class),
        None => quote!(true),
    }
}

pub(super) fn emit_update(predicate: &Predicate) -> TokenStream {
    emit(predicate, &|atom| match atom {
        Predicate::Descriptor(expr) => {
            quote!(#expr.matches_components(entity.class(), update.path.as_slice()))
        }
        other => emit_predicate(&quote!(field_name), other),
    })
}

pub(super) fn emit_rewrite_field(predicate: &Predicate) -> TokenStream {
    emit(predicate, &|atom| match atom {
        Predicate::Descriptor(expr) => quote! {
            if *_field_path == ::source2_demo::__paths::FieldPath::default() {
                #expr.matches(field_name)
            } else {
                #expr.matches_path(entity.class(), _field_path)
            }
        },
        other => emit_predicate(&quote!(field_name), other),
    })
}

fn emit_path(predicate: &Predicate) -> TokenStream {
    emit(predicate, &|atom| match atom {
        Predicate::Equal(value) => name_compare(quote!(::source2_demo::__paths::NameCompare::Equal), value),
        Predicate::StartsWith(value) => name_compare(quote!(::source2_demo::__paths::NameCompare::StartsWith), value),
        Predicate::EndsWith(value) => name_compare(quote!(::source2_demo::__paths::NameCompare::EndsWith), value),
        Predicate::Contains(value) => name_compare(quote!(::source2_demo::__paths::NameCompare::Contains), value),
        Predicate::Descriptor(expr) => quote!(#expr.matches_path(class, path)),
        Predicate::Any(_) | Predicate::All(_) | Predicate::Not(_) => {
            unreachable!("combinators are walked by emit")
        }
    })
}

fn name_compare(compare: TokenStream, value: &syn::LitStr) -> TokenStream {
    quote!(::source2_demo::Field::name_matches(class, path, &mut cached_name, #value, #compare))
}

fn class_name_predicate(filter: &FieldFilter) -> TokenStream {
    emit_optional_class(filter.class.as_ref(), &quote!(_class_name))
}

fn with_class(filter: &FieldFilter, field: TokenStream) -> TokenStream {
    if filter.class_is_some() {
        let class = class_name_predicate(filter);
        quote!((#class) && (#field))
    } else {
        field
    }
}

// Observers and rewriters share the numeric prefilter. Mixed predicates
// resolve a name lazily and reuse it for all comparisons on this path.
fn field_path_filter(filters: &[FieldFilter]) -> TokenStream {
    let mut pairs = Vec::new();
    let mut needs_name = false;
    for filter in filters {
        let Some(predicate) = filter.field.as_ref().filter(|p| p.analysis.has_descriptor) else {
            continue;
        };
        let field = emit_path(&predicate.expr);
        let class = emit_optional_class(filter.class.as_ref(), &quote!(class.name()));
        pairs.push(quote!((#class) && (#field)));
        needs_name |= predicate.analysis.needs_name;
    }
    if pairs.is_empty() {
        return TokenStream::new();
    }
    let cached = needs_name.then(|| {
        quote! {
            let mut cached_name: ::core::option::Option<::std::rc::Rc<str>> = ::core::option::Option::None;
        }
    });
    quote! {
        fn field_path_filter(
            &self,
        ) -> ::core::option::Option<fn(&::source2_demo::Class, &::source2_demo::__paths::FieldPath) -> bool> {
            ::core::option::Option::Some(|class, path| {
                #cached
                false #( || (#pairs) )*
            })
        }
    }
}
