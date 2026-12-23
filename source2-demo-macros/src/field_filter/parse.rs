//! Attribute syntax: which keys are present, and that each key appears once.

use super::predicate::{class_predicates, may_match_descendant, string_predicate};
use super::{FieldFilter, Tracking};
use proc_macro2::TokenStream;
use quote::quote;
use syn::parse::{Parse, ParseStream};
use syn::{bracketed, Attribute, Expr, Ident, LitStr, Meta, Token};

pub(super) fn path_is(path: &syn::Path, name: &str) -> bool {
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
        predicate = Some(string_predicate(&target, &meta.value()?.parse()?)?);
        Ok(())
    })?;
    predicate.ok_or_else(|| syn::Error::new_spanned(attr, "expected a name filter"))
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
            *slot = Some(string_predicate(&target, &expr)?);
            if path_is(&meta.path, "field") {
                filter.descendants = Some(may_match_descendant(&expr)?);
            }
            Ok(())
        })?;
        Ok(filter)
    }
}

pub(crate) struct EntityCallback {
    pub(crate) dispatch: TokenStream,
    pub(crate) tracking: Vec<Tracking>,
}

pub(crate) fn entity_callback(attr: &Attribute) -> syn::Result<EntityCallback> {
    if matches!(attr.meta, Meta::Path(_)) || matches!(&attr.meta, Meta::List(list) if list.tokens.is_empty()) {
        return Ok(EntityCallback {
            dispatch: quote!(true),
            tracking: Vec::new(),
        });
    }
    let Meta::List(list) = &attr.meta else {
        return Err(syn::Error::new_spanned(attr, "expected `class` or `fields`"));
    };
    syn::parse2(list.tokens.clone())
}

impl Parse for EntityCallback {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        if input.peek(LitStr) {
            let name: LitStr = input.parse()?;
            if input.is_empty() {
                return Ok(Self {
                    dispatch: quote!(entity.class().name() == #name),
                    tracking: Vec::new(),
                });
            }
            return Err(syn::Error::new(
                name.span(),
                "write `class = \"...\"` when selecting fields",
            ));
        }
        let named = named_class_and_sets(input)?;
        if let Some(group) = &named.fields {
            if !cfg!(feature = "entity-field-selection") {
                return Err(syn::Error::new(
                    group.span,
                    "track_fields requires the entity-field-selection feature",
                ));
            }
        }
        let (dispatch, selection) = match named.class {
            Some(expr) => class_predicates(&expr)?,
            None => (quote!(true), quote!(true)),
        };
        let tracking = named
            .fields
            .map(|group| group.sets)
            .unwrap_or_default()
            .into_iter()
            .map(|set| Tracking {
                class: selection.clone(),
                set,
            })
            .collect();
        Ok(Self { dispatch, tracking })
    }
}

struct ParsedSets(Vec<Tracking>);

impl Tracking {
    pub(crate) fn parse(attr: &Attribute) -> syn::Result<Vec<Self>> {
        let Meta::List(list) = &attr.meta else {
            return Err(syn::Error::new_spanned(attr, "expected a field set"));
        };
        if list.tokens.is_empty() {
            return Err(syn::Error::new_spanned(attr, "expected a field set"));
        }
        syn::parse2::<ParsedSets>(list.tokens.clone()).map(|sets| sets.0)
    }
}

impl Parse for ParsedSets {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        if input.peek(syn::token::Bracket) {
            let sets = field_set_list(input)?;
            if !input.is_empty() {
                return Err(input.error("unexpected tokens after the field set list"));
            }
            return Ok(Self(
                sets.into_iter()
                    .map(|set| Tracking {
                        class: quote!(true),
                        set,
                    })
                    .collect(),
            ));
        }
        if input.peek(Ident) && input.peek2(Token![=]) {
            let named = named_class_and_sets(input)?;
            let sets = named
                .fields
                .ok_or_else(|| input.error("expected fields = MyFields"))?
                .sets;
            let class = match named.class {
                Some(expr) => string_predicate(&quote!(_class_name), &expr)?,
                None => quote!(true),
            };
            return Ok(Self(
                sets.into_iter()
                    .map(|set| Tracking {
                        class: class.clone(),
                        set,
                    })
                    .collect(),
            ));
        }
        let set = input.parse()?;
        if !input.is_empty() {
            return Err(input.error("expected one field set or a list such as `[A, B]`"));
        }
        Ok(Self(vec![Tracking {
            class: quote!(true),
            set,
        }]))
    }
}

struct FieldSetGroup {
    span: proc_macro2::Span,
    sets: Vec<syn::Path>,
}

struct ClassAndSets {
    class: Option<Expr>,
    fields: Option<FieldSetGroup>,
}

fn named_class_and_sets(input: ParseStream) -> syn::Result<ClassAndSets> {
    let mut class = None;
    let mut fields = None;
    while !input.is_empty() {
        let key: Ident = input.parse()?;
        input.parse::<Token![=]>()?;
        if key == "class" {
            if class.is_some() {
                return Err(syn::Error::new(key.span(), "duplicate `class`"));
            }
            class = Some(input.parse()?);
        } else if key == "fields" {
            if fields.is_some() {
                return Err(syn::Error::new(key.span(), "duplicate `fields`"));
            }
            fields = Some(FieldSetGroup {
                span: key.span(),
                sets: field_set_list(input)?,
            });
        } else {
            return Err(syn::Error::new(
                key.span(),
                "expected one field set and an optional class predicate",
            ));
        }
        if input.is_empty() {
            break;
        }
        input.parse::<Token![,]>()?;
    }
    Ok(ClassAndSets { class, fields })
}

fn field_set_list(input: ParseStream) -> syn::Result<Vec<syn::Path>> {
    if !input.peek(syn::token::Bracket) {
        return Ok(vec![input.parse()?]);
    }
    let content;
    bracketed!(content in input);
    if content.is_empty() {
        return Err(syn::Error::new(content.span(), "expected a field set"));
    }
    let mut sets = Vec::new();
    while !content.is_empty() {
        sets.push(content.parse()?);
        if content.is_empty() {
            break;
        }
        content.parse::<Token![,]>()?;
    }
    Ok(sets)
}

#[cfg(test)]
mod tests {
    use super::{entity_callback, Tracking};
    use syn::parse::Parser;

    fn attribute(source: &str) -> syn::Attribute {
        let tokens: proc_macro2::TokenStream = source.parse().expect("tokens");
        let mut attrs = syn::Attribute::parse_outer
            .parse2(tokens)
            .expect("attribute");
        attrs.pop().expect("one attribute")
    }

    #[test]
    fn one_predicate_covers_each_set_in_a_list() {
        let sets = Tracking::parse(&attribute(
            r#"#[track_fields(class = starts_with("CDOTA_Unit_Hero_"), fields = [Hero, Position])]"#,
        ))
        .expect("list");
        assert_eq!(sets.len(), 2);
        assert!(sets[0].class.to_string().contains("CDOTA_Unit_Hero_"));
        assert_eq!(sets[0].class.to_string(), sets[1].class.to_string());
        assert_eq!(sets[0].set.get_ident().unwrap(), "Hero");
        assert_eq!(sets[1].set.get_ident().unwrap(), "Position");

        let short = Tracking::parse(&attribute("#[track_fields([Life, Name,])]")).expect("short list");
        assert_eq!(short.len(), 2);
        assert_eq!(short[0].class.to_string(), "true");
        assert_eq!(short[1].set.get_ident().unwrap(), "Name");

        let single = Tracking::parse(&attribute("#[track_fields(sets::Players)]")).expect("path");
        assert_eq!(single.len(), 1);
        assert_eq!(single[0].set.segments.len(), 2);
    }

    #[test]
    fn an_empty_field_set_list_is_an_error() {
        let error = match Tracking::parse(&attribute("#[track_fields(fields = [])]")) {
            Err(error) => error.to_string(),
            Ok(_) => panic!("empty list should fail"),
        };
        assert!(error.contains("expected a field set"), "{error}");
    }

    #[test]
    fn a_positional_class_cannot_also_select_fields() {
        let attr = attribute(r#"#[on_entity("CDOTA_Item", fields = Equipment)]"#);
        let error = match entity_callback(&attr) {
            Err(error) => error.to_string(),
            Ok(_) => panic!("positional class should not select fields"),
        };
        assert!(
            error.contains("write `class = \"...\"` when selecting fields"),
            "{error}"
        );
    }

    #[test]
    fn fields_on_a_callback_need_the_selection_feature() {
        let attr = attribute("#[on_entity(fields = Life)]");
        let result = entity_callback(&attr);
        if cfg!(feature = "entity-field-selection") {
            let callback = result.expect("feature on");
            assert_eq!(callback.tracking.len(), 1);
            assert_eq!(callback.dispatch.to_string(), "true");
        } else {
            let error = match result {
                Err(error) => error.to_string(),
                Ok(_) => panic!("fields need the selection feature"),
            };
            assert!(
                error.contains("track_fields requires the entity-field-selection feature"),
                "{error}"
            );
        }
    }
}
