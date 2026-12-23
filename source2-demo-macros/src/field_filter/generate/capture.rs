use super::{class_name_predicate, emit_predicate, field_path_filter, with_class, FieldFilter};
use proc_macro2::TokenStream;
use quote::quote;

fn name_capture(filters: &[&FieldFilter]) -> TokenStream {
    let pairs = filters.iter().map(|filter| {
        let field = match filter.field.as_ref() {
            Some(predicate) => emit_predicate(&quote!(field_name), &predicate.expr),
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
        if !name_filters.is_empty() {
            methods.extend(name_capture(&name_filters));
        }
        methods.extend(field_path_filter(filters));
    }
    methods
}
