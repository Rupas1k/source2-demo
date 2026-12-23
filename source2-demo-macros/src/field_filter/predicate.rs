//! Predicate expressions. Parsing rejects unknown names and bad arguments.
//! Code generation of the resulting boolean expression lives in `generate`.

use super::generate::emit_predicate;
use proc_macro2::TokenStream;
use quote::quote;
use syn::punctuated::Punctuated;
use syn::{Expr, Lit, Token};

pub(super) enum Predicate {
    Equal(syn::LitStr),
    StartsWith(syn::LitStr),
    EndsWith(syn::LitStr),
    Contains(syn::LitStr),
    Descriptor(syn::Expr),
    Any(Vec<Predicate>),
    All(Vec<Predicate>),
    Not(Box<Predicate>),
}

impl Predicate {
    pub(super) fn contains_descriptor(&self) -> bool {
        match self {
            Self::Descriptor(_) => true,
            Self::Any(predicates) | Self::All(predicates) => predicates.iter().any(Self::contains_descriptor),
            Self::Not(predicate) => predicate.contains_descriptor(),
            _ => false,
        }
    }

    /// Every positive leaf is a descriptor, so selection can keep those paths
    /// and skip the broad root filter. `all` of descriptors qualifies: one
    /// write still cannot satisfy both, and selecting both is enough.
    /// `not` and any string atom do not.
    pub(super) fn declared_only(&self) -> bool {
        match self {
            Self::Descriptor(_) => true,
            Self::Any(predicates) | Self::All(predicates) => !predicates.is_empty() && predicates.iter().all(Self::declared_only),
            _ => false,
        }
    }

    pub(super) fn needs_name(&self) -> bool {
        match self {
            Self::Descriptor(_) => false,
            Self::Any(predicates) | Self::All(predicates) => predicates.iter().any(Self::needs_name),
            Self::Not(predicate) => predicate.needs_name(),
            _ => true,
        }
    }
}

pub(super) fn string_predicate(target: &TokenStream, expr: &Expr) -> syn::Result<TokenStream> {
    Ok(emit_predicate(target, &parse_predicate(expr, false)?))
}

pub(super) fn class_predicates(expr: &Expr) -> syn::Result<(TokenStream, TokenStream)> {
    let predicate = parse_predicate(expr, false)?;
    Ok((
        emit_predicate(&quote!(entity.class().name()), &predicate),
        emit_predicate(&quote!(_class_name), &predicate),
    ))
}

pub(super) fn field_predicate(expr: &Expr) -> syn::Result<Predicate> {
    parse_predicate(expr, true)
}

pub(super) fn class_predicate(expr: &Expr) -> syn::Result<Predicate> {
    parse_predicate(expr, false)
}

fn parse_predicate(expr: &Expr, allow_descriptor: bool) -> syn::Result<Predicate> {
    match expr {
        Expr::Lit(expr_lit) => {
            let Lit::Str(value) = &expr_lit.lit else {
                return Err(syn::Error::new_spanned(expr, "expected string literal"));
            };
            Ok(Predicate::Equal(value.clone()))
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
                            .map(|arg| parse_predicate(arg, allow_descriptor))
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
                            .map(|arg| parse_predicate(arg, allow_descriptor))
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
                    Ok(Predicate::Not(Box::new(parse_predicate(arg, allow_descriptor)?)))
                }
                _ => Err(syn::Error::new_spanned(
                    ident,
                    "unknown predicate; expected exact, starts_with, ends_with, contains, any, all, or not",
                )),
            }
        }
        Expr::Path(path) if allow_descriptor && (path.qself.is_some() || path.path.segments.len() >= 2) => Ok(Predicate::Descriptor(expr.clone())),
        Expr::Path(path) if path.qself.is_some() || path.path.segments.len() >= 2 => {
            Err(syn::Error::new_spanned(expr, "field descriptors belong in `field = ...`"))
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
