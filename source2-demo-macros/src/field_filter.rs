use proc_macro2::TokenStream;
use quote::quote;
use syn::punctuated::Punctuated;
use syn::{Attribute, Expr, Lit, Meta, Token};

fn path_is(path: &syn::Path, name: &str) -> bool {
    path.segments.last().is_some_and(|segment| segment.ident == name)
}

#[derive(Default)]
pub(crate) struct FieldFilter {
    class: Option<TokenStream>,
    field: Option<TokenStream>,
}

impl FieldFilter {
    pub(crate) fn parse(attr: &Attribute) -> syn::Result<Self> {
        let mut filter = Self::default();
        if matches!(attr.meta, Meta::Path(_)) {
            return Ok(filter);
        }
        attr.parse_nested_meta(|meta| {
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
            *slot = Some(string_predicate(&target, &meta.value()?.parse()?)?);
            Ok(())
        })?;
        Ok(filter)
    }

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

pub(crate) fn filter_method(name: TokenStream, filters: &[FieldFilter]) -> TokenStream {
    if filters.is_empty() || filters.iter().any(|f| f.class.is_none() && !f.has_field()) {
        return TokenStream::new();
    }
    let pairs = filters.iter().map(|f| f.matches_pair(f.matches_field()));
    quote! {
        fn #name(&self) -> ::core::option::Option<fn(&str, &str) -> bool> {
            ::core::option::Option::Some(|_class_name, field_name| false #( || (#pairs) )*)
        }
    }
}

pub(crate) fn capture_methods(filters: &[FieldFilter], mut gate: Option<TokenStream>) -> TokenStream {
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
        methods.extend(quote! {
            fn should_capture_entity_fields(&self, entity: &::source2_demo::Entity) -> bool {
                #handler
            }
        });
    }

    if filters.iter().any(FieldFilter::has_field) {
        methods.extend(filter_method(quote!(field_capture_filter), filters));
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

fn string_predicate(target: &TokenStream, expr: &Expr) -> syn::Result<TokenStream> {
    match expr {
        Expr::Lit(expr_lit) => {
            let Lit::Str(value) = &expr_lit.lit else {
                return Err(syn::Error::new_spanned(expr, "expected string literal"));
            };
            Ok(quote! { #target == #value })
        }
        Expr::Call(call) => {
            let Expr::Path(path) = call.func.as_ref() else {
                return Err(syn::Error::new_spanned(&call.func, "expected predicate name"));
            };
            let Some(ident) = path.path.get_ident() else {
                return Err(syn::Error::new_spanned(&path.path, "expected predicate name"));
            };
            let name = ident.to_string();
            match name.as_str() {
                "exact" => {
                    let value = single_string_arg(expr, &call.args)?;
                    Ok(quote! { #target == #value })
                }
                "starts_with" => {
                    let value = single_string_arg(expr, &call.args)?;
                    Ok(quote! { #target.starts_with(#value) })
                }
                "ends_with" => {
                    let value = single_string_arg(expr, &call.args)?;
                    Ok(quote! { #target.ends_with(#value) })
                }
                "contains" => {
                    let value = single_string_arg(expr, &call.args)?;
                    Ok(quote! { #target.contains(#value) })
                }
                "any" => {
                    if call.args.is_empty() {
                        return Err(syn::Error::new_spanned(expr, "`any` needs at least one argument"));
                    }
                    let predicates = call
                        .args
                        .iter()
                        .map(|arg| string_predicate(target, arg))
                        .collect::<syn::Result<Vec<_>>>()?;
                    Ok(quote! { false #( || (#predicates) )* })
                }
                "all" => {
                    if call.args.is_empty() {
                        return Err(syn::Error::new_spanned(expr, "`all` needs at least one argument"));
                    }
                    let predicates = call
                        .args
                        .iter()
                        .map(|arg| string_predicate(target, arg))
                        .collect::<syn::Result<Vec<_>>>()?;
                    Ok(quote! { true #( && (#predicates) )* })
                }
                "not" => {
                    if call.args.len() != 1 {
                        return Err(syn::Error::new_spanned(expr, "`not` needs exactly one argument"));
                    }
                    let Some(arg) = call.args.first() else {
                        return Err(syn::Error::new_spanned(expr, "`not` needs exactly one argument"));
                    };
                    let predicate = string_predicate(target, arg)?;
                    Ok(quote! { !(#predicate) })
                }
                _ => Err(syn::Error::new_spanned(
                    ident,
                    "unknown predicate; expected exact, starts_with, ends_with, contains, any, all, or not",
                )),
            }
        }
        _ => Err(syn::Error::new_spanned(expr, "expected string literal or predicate call")),
    }
}

fn single_string_arg<'a>(expr: &Expr, args: &'a Punctuated<Expr, Token![,]>) -> syn::Result<&'a syn::LitStr> {
    if args.len() != 1 {
        return Err(syn::Error::new_spanned(expr, "predicate needs exactly one argument"));
    }
    let Some(arg) = args.first() else {
        return Err(syn::Error::new_spanned(expr, "predicate needs exactly one argument"));
    };
    let Expr::Lit(expr_lit) = arg else {
        return Err(syn::Error::new_spanned(expr, "predicate argument must be a string literal"));
    };
    let Lit::Str(value) = &expr_lit.lit else {
        return Err(syn::Error::new_spanned(expr, "predicate argument must be a string literal"));
    };
    Ok(value)
}
