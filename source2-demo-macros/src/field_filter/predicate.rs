//! Predicate expressions. Parsing rejects unknown names and bad arguments.
//! Code generation of the resulting boolean expression lives in `generate`.

use super::generate::emit_predicate;
use proc_macro2::TokenStream;
use quote::quote;
use syn::punctuated::Punctuated;
use syn::{Expr, Lit, Token};

pub(super) enum Predicate {
    Equal(syn::LitStr),
    TrackRoot(syn::LitStr),
    StartsWith(syn::LitStr),
    EndsWith(syn::LitStr),
    Contains(syn::LitStr),
    Any(Vec<Predicate>),
    All(Vec<Predicate>),
    Not(Box<Predicate>),
}

pub(super) fn string_predicate(target: &TokenStream, expr: &Expr, track_root: bool) -> syn::Result<TokenStream> {
    Ok(emit_predicate(target, &parse_predicate(expr, track_root)?))
}

fn parse_predicate(expr: &Expr, track_root: bool) -> syn::Result<Predicate> {
    match expr {
        Expr::Lit(expr_lit) => {
            let Lit::Str(value) = &expr_lit.lit else {
                return Err(syn::Error::new_spanned(expr, "expected string literal"));
            };
            Ok(if track_root {
                Predicate::TrackRoot(value.clone())
            } else {
                Predicate::Equal(value.clone())
            })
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
                "exact" => Ok(Predicate::Equal(single_string_arg(expr, &call.args)?.clone())),
                "starts_with" => Ok(Predicate::StartsWith(single_string_arg(expr, &call.args)?.clone())),
                "ends_with" => Ok(Predicate::EndsWith(single_string_arg(expr, &call.args)?.clone())),
                "contains" => Ok(Predicate::Contains(single_string_arg(expr, &call.args)?.clone())),
                "any" => {
                    if call.args.is_empty() {
                        return Err(syn::Error::new_spanned(expr, "`any` needs at least one argument"));
                    }
                    Ok(Predicate::Any(
                        call.args
                            .iter()
                            .map(|arg| parse_predicate(arg, track_root))
                            .collect::<syn::Result<Vec<_>>>()?,
                    ))
                }
                "all" => {
                    if call.args.is_empty() {
                        return Err(syn::Error::new_spanned(expr, "`all` needs at least one argument"));
                    }
                    Ok(Predicate::All(
                        call.args
                            .iter()
                            .map(|arg| parse_predicate(arg, track_root))
                            .collect::<syn::Result<Vec<_>>>()?,
                    ))
                }
                "not" => {
                    if call.args.len() != 1 {
                        return Err(syn::Error::new_spanned(expr, "`not` needs exactly one argument"));
                    }
                    let Some(arg) = call.args.first() else {
                        return Err(syn::Error::new_spanned(expr, "`not` needs exactly one argument"));
                    };
                    Ok(Predicate::Not(Box::new(parse_predicate(arg, track_root)?)))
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

// A callback sees complete paths, but selection must decide at the root before
// dynamic indices are known. Keep a subtree whenever a match is possible.
pub(super) fn may_match_descendant(expr: &Expr) -> syn::Result<TokenStream> {
    let (value, prefix) = match expr {
        Expr::Lit(syn::ExprLit { lit: Lit::Str(value), .. }) => (value, false),
        Expr::Call(call) => {
            let Expr::Path(path) = call.func.as_ref() else {
                return Ok(quote!(true));
            };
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
