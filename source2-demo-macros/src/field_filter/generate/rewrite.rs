use super::{class_name_predicate, emit_predicate, field_path_filter, with_class, FieldFilter};
use proc_macro2::TokenStream;
use quote::quote;

pub(crate) fn rewrite_method(filters: &[FieldFilter], raw_handler: bool) -> TokenStream {
    if raw_handler {
        return TokenStream::new();
    }
    let mut name_pairs = Vec::new();
    let mut uses_name = false;
    for filter in filters {
        if filter.contains_descriptor() {
            // `None` asks whether this rewriter cares about the class.
            let class_name = class_name_predicate(filter);
            name_pairs.push(quote!(_field.is_none() && (#class_name)));
        } else {
            uses_name = true;
            let field = match filter.field.as_ref() {
                Some(predicate) => {
                    let predicate = emit_predicate(&quote!(field_name), &predicate.expr);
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
    let paths = field_path_filter(filters);
    if paths.is_empty() {
        return name_method;
    }
    let uses_name_method = (!uses_name).then(|| {
        quote! {
            fn field_rewrite_uses_name(&self) -> bool {
                false
            }
        }
    });
    quote! {
        #name_method
        #paths
        #uses_name_method
    }
}
