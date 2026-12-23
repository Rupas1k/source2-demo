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

/// Capture, selection and rewriting all inspect the same field expression.
pub(super) struct FieldPredicate {
    pub(super) expr: Predicate,
    pub(super) analysis: Analysis,
}

impl FieldPredicate {
    fn new(expr: Predicate) -> Self {
        let expr = normalize(expr);
        let mut analysis = Analysis::default();
        analysis.visit(&expr);
        Self { expr, analysis }
    }
}

/// Move `not` onto atoms. `not(not(x))` cancels. `not(any(...))` and
/// `not(all(...))` become `all(not(...))` and `any(not(...))`. Selection
/// cannot see a descriptor buried under `not`, so
/// `not(any(not(field), "other"))` would drop a qualified field the callback
/// still accepts.
fn normalize(predicate: Predicate) -> Predicate {
    match predicate {
        Predicate::Any(children) => Predicate::Any(children.into_iter().map(normalize).collect()),
        Predicate::All(children) => Predicate::All(children.into_iter().map(normalize).collect()),
        Predicate::Not(inner) => negate(normalize(*inner)),
        other => other,
    }
}

fn negate(predicate: Predicate) -> Predicate {
    match predicate {
        Predicate::Not(inner) => *inner,
        Predicate::Any(children) => Predicate::All(children.into_iter().map(negate).collect()),
        Predicate::All(children) => Predicate::Any(children.into_iter().map(negate).collect()),
        other => Predicate::Not(Box::new(other)),
    }
}

#[derive(Default)]
pub(super) struct Analysis {
    pub(super) has_descriptor: bool,
    pub(super) needs_name: bool,
    negated: bool,
}

impl Analysis {
    /// A negation can match paths outside the declared set.
    pub(super) fn declared_only(&self) -> bool {
        self.has_descriptor && !self.needs_name && !self.negated
    }

    fn visit(&mut self, predicate: &Predicate) {
        match predicate {
            Predicate::Descriptor(_) => self.has_descriptor = true,
            Predicate::Any(children) | Predicate::All(children) => {
                for child in children {
                    self.visit(child);
                }
            }
            Predicate::Not(child) => {
                self.negated = true;
                self.visit(child);
            }
            _ => self.needs_name = true,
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

pub(super) fn field_predicate(expr: &Expr) -> syn::Result<FieldPredicate> {
    parse_predicate(expr, true).map(FieldPredicate::new)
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
