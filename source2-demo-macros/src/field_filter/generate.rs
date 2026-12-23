//! Token streams for tracking, capture, and rewrite methods.

use super::predicate::Predicate;
use super::FieldFilter;
use proc_macro2::TokenStream;
use quote::{format_ident, quote};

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
            #expr.matches(field_name) || #expr.matches_path(entity.class(), _field_path)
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

pub(crate) fn tracking_method(filters: &[super::Tracking], callbacks: &[FieldFilter]) -> TokenStream {
    if !cfg!(feature = "entity-field-selection") {
        return TokenStream::new();
    }
    tracking_sets(filters, callbacks)
}

fn tracking_sets(filters: &[super::Tracking], callbacks: &[FieldFilter]) -> TokenStream {
    if filters.is_empty() || callbacks.iter().any(|filter| !filter.class_is_some() && !filter.has_field()) {
        return TokenStream::new();
    }
    let mut sets: Vec<TokenStream> = filters
        .iter()
        .map(|super::Tracking { class, set }| quote!((|_class_name| #class, <#set as ::source2_demo::__paths::FieldSet>::COMPILED)))
        .collect();
    let mut declarations = Vec::new();
    let mut broad = Vec::new();
    for callback in callbacks {
        let Some(field) = callback.field.as_ref() else {
            broad.push(class_name_predicate(callback));
            continue;
        };
        let parts = precise_parts(field);
        if field.declared_only() {
            let (declaration, set) = precise_set(declarations.len(), class_name_predicate(callback), &parts);
            declarations.push(declaration);
            sets.push(set);
            continue;
        }
        let name = emit_predicate(&quote!(field_name), field);
        let nested = emit_descendants(field);
        broad.push(with_class(callback, quote!((#name) || (_has_children && (#nested)))));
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

fn name_capture(filters: &[&FieldFilter]) -> TokenStream {
    let pairs = filters.iter().map(|filter| {
        let field = match filter.field.as_ref() {
            Some(predicate) => emit_predicate(&quote!(field_name), predicate),
            None => quote!(true),
        };
        with_class(filter, field)
    });
    quote! {
        fn field_capture_filter(&self) -> ::core::option::Option<fn(&str, &str) -> bool> {
            ::core::option::Option::Some(|_class_name, field_name| false #( || (#pairs) )*)
        }
    }
}

fn field_path_filter(pairs: &[TokenStream], needs_name: bool) -> TokenStream {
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

fn path_capture(filters: &[&FieldFilter]) -> TokenStream {
    let needs_name = filters.iter().any(|filter| filter.update_needs_name());
    let pairs: Vec<_> = filters
        .iter()
        .map(|filter| {
            let field = emit_path(filter.field.as_ref().expect("descriptor filter"));
            let class = emit_optional_class(filter.class.as_ref(), &quote!(class.name()));
            quote!((#class) && (#field))
        })
        .collect();
    field_path_filter(&pairs, needs_name)
}

pub(crate) fn capture_methods(filters: &[FieldFilter], mut gate: Option<TokenStream>, contextual: bool) -> TokenStream {
    let mut methods = TokenStream::new();
    if !filters.is_empty() && filters.iter().all(FieldFilter::class_is_some) {
        let classes = filters.iter().map(class_name_predicate);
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

    let unrestricted = filters.iter().any(|filter| !filter.class_is_some() && !filter.has_field());
    if !unrestricted {
        let selective = filters.iter().any(FieldFilter::has_field);
        // A class-only handler keeps every field of that class. Include it in the
        // name filter only when another handler is already selecting fields.
        let name_filters: Vec<&FieldFilter> = filters
            .iter()
            .filter(|filter| !filter.contains_descriptor() && (filter.has_field() || selective))
            .collect();
        let path_filters: Vec<&FieldFilter> = filters.iter().filter(|filter| filter.contains_descriptor()).collect();
        if !name_filters.is_empty() {
            methods.extend(name_capture(&name_filters));
        }
        if !path_filters.is_empty() {
            methods.extend(path_capture(&path_filters));
        }
    }
    methods
}

pub(crate) fn rewrite_method(filters: &[FieldFilter], raw_handler: bool) -> TokenStream {
    if raw_handler {
        return TokenStream::new();
    }
    let mut name_pairs = Vec::new();
    let mut path_pairs = Vec::new();
    let mut uses_name = false;
    let mut path_needs_name = false;
    for filter in filters {
        if filter.contains_descriptor() {
            let field = emit_path(filter.field.as_ref().expect("descriptor filter"));
            let class = emit_optional_class(filter.class.as_ref(), &quote!(class.name()));
            path_pairs.push(quote!((#class) && (#field)));
            path_needs_name |= filter.update_needs_name();
            // `None` asks whether this rewriter cares about the class.
            let class_name = class_name_predicate(filter);
            name_pairs.push(quote!(_field.is_none() && (#class_name)));
        } else {
            uses_name = true;
            let field = match filter.field.as_ref() {
                Some(predicate) => {
                    let predicate = emit_predicate(&quote!(field_name), predicate);
                    quote!(_field.is_none_or(|field_name| #predicate))
                }
                None => quote!(true),
            };
            name_pairs.push(with_class(filter, field));
        }
    }
    let name_method = quote! {
        fn field_rewrite_filter(&self) -> fn(&str, ::core::option::Option<&str>) -> bool {
            |_class_name, _field| false #( || (#name_pairs) )*
        }
    };
    if path_pairs.is_empty() {
        return name_method;
    }
    let uses_name_method = (!uses_name).then(|| {
        quote! {
            fn field_rewrite_uses_name(&self) -> bool {
                false
            }
        }
    });
    let paths = field_path_filter(&path_pairs, path_needs_name);
    quote! {
        #name_method
        #paths
        #uses_name_method
    }
}
