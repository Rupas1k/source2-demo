use proc_macro2::TokenStream;
use quote::quote;
use syn::punctuated::Punctuated;
use syn::{Attribute, Expr, Lit, Meta, Token};

fn path_is(path: &syn::Path, name: &str) -> bool {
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

#[derive(Default)]
pub(crate) struct FieldFilter {
    class: Option<TokenStream>,
    field: Option<TokenStream>,
    descendants: Option<TokenStream>,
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

// A callback sees complete paths, but selection must decide at the root before
// dynamic indices are known. Keep a subtree whenever a match is possible.
fn may_match_descendant(expr: &Expr) -> syn::Result<TokenStream> {
    let (value, prefix) = match expr {
        Expr::Lit(syn::ExprLit { lit: Lit::Str(value), .. }) => (value, false),
        Expr::Call(call) => {
            let Expr::Path(path) = call.func.as_ref() else { return Ok(quote!(true)) };
            if path.path.is_ident("any") || path.path.is_ident("all") {
                let parts = call.args.iter().map(may_match_descendant).collect::<syn::Result<Vec<_>>>()?;
                return Ok(if path.path.is_ident("any") {
                    quote!(false #( || (#parts) )*)
                } else {
                    quote!(true #( && (#parts) )*)
                });
            }
            let prefix = path.path.is_ident("starts_with");
            if !prefix && !path.path.is_ident("exact") {
                return Ok(quote!(true));
            }
            (single_string_arg(expr, &call.args)?, prefix)
        }
        _ => return Ok(quote!(true)),
    };
    let below = quote!(#value.strip_prefix(field_name).is_some_and(|suffix| suffix.starts_with('.')));
    Ok(if prefix {
        quote!(field_name.starts_with(#value) || #below)
    } else {
        below
    })
}

pub(crate) fn tracking_method(filters: &[FieldFilter], callbacks: &[FieldFilter]) -> TokenStream {
    if filters.is_empty() || filters.iter().chain(callbacks).any(|f| f.class.is_none() && !f.has_field()) {
        return TokenStream::new();
    }
    let tracked = filters.iter().map(|f| f.matches_pair(f.matches_field()));
    let required = callbacks.iter().map(|f| {
        let field = f.matches_field();
        f.matches_pair(match &f.descendants {
            Some(nested) => quote!((#field) || (_has_children && (#nested))),
            None => field,
        })
    });
    quote! {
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

fn string_predicate(target: &TokenStream, expr: &Expr, track_root: bool) -> syn::Result<TokenStream> {
    match expr {
        Expr::Lit(expr_lit) => {
            let Lit::Str(value) = &expr_lit.lit else {
                return Err(syn::Error::new_spanned(expr, "expected string literal"));
            };
            if track_root {
                let short_name = !value.value().contains('.');
                return Ok(quote! {
                    (#target == #value
                        || #target.starts_with(::core::concat!(#value, "."))
                        || (#short_name && #target.ends_with(::core::concat!(".", #value))))
                });
            }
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
                        .map(|arg| string_predicate(target, arg, track_root))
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
                        .map(|arg| string_predicate(target, arg, track_root))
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
                    let predicate = string_predicate(target, arg, track_root)?;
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
