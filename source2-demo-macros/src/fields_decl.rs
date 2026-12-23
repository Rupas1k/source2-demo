use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::parse::{Parse, ParseStream};
use syn::{braced, bracketed, parse2, Attribute, Ident, LitStr, Token, Type, Visibility};

struct FieldsInput {
    attrs: Vec<Attribute>,
    vis: Visibility,
    name: Ident,
    fields: Vec<FieldDecl>,
}

struct FieldDecl {
    attrs: Vec<Attribute>,
    name: Ident,
    indices: Vec<Ident>,
    ty: Type,
    path: LitStr,
}

impl Parse for FieldsInput {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let attrs = input.call(Attribute::parse_outer)?;
        let vis: Visibility = input.parse()?;
        let name: Ident = input.parse()?;
        let body;
        braced!(body in input);
        let mut fields = Vec::new();
        while !body.is_empty() {
            fields.push(body.parse()?);
            if body.is_empty() {
                break;
            }
            body.parse::<Token![,]>()?;
        }
        if fields.is_empty() {
            return Err(syn::Error::new(name.span(), "declare at least one field"));
        }
        Ok(Self {
            attrs,
            vis,
            name,
            fields,
        })
    }
}

impl Parse for FieldDecl {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let attrs = input.call(Attribute::parse_outer)?;
        let name: Ident = input.parse()?;
        let indices = if input.peek(syn::token::Bracket) {
            let content;
            bracketed!(content in input);
            let mut indices = Vec::new();
            while !content.is_empty() {
                indices.push(content.parse()?);
                if content.is_empty() {
                    break;
                }
                content.parse::<Token![,]>()?;
            }
            if indices.is_empty() {
                return Err(syn::Error::new(name.span(), "expected a wildcard parameter"));
            }
            indices
        } else {
            Vec::new()
        };
        input.parse::<Token![:]>()?;
        let ty = input.parse()?;
        input.parse::<Token![=]>()?;
        let path = input.parse()?;
        Ok(Self {
            attrs,
            name,
            indices,
            ty,
            path,
        })
    }
}

pub fn expand(input: TokenStream) -> TokenStream {
    match try_expand(input) {
        Ok(tokens) => tokens,
        Err(error) => error.to_compile_error(),
    }
}

fn try_expand(input: TokenStream) -> syn::Result<TokenStream> {
    let parsed = parse2::<FieldsInput>(input)?;
    validate(&parsed.fields)?;
    let FieldsInput {
        attrs,
        vis,
        name,
        fields,
    } = parsed;
    let view = format_ident!("{name}Ref");
    let compiled = fields.iter().map(|field| {
        let path = &field.path;
        let segments = path.value().bytes().filter(|byte| *byte == b'.').count() + 1;
        let indices = field.indices.len();
        quote! {
            &::source2_demo::__paths::compile::<#segments>(#path, #indices)
        }
    });
    let slots = fields.iter().map(|field| {
        let key = &field.name;
        let count = field.indices.len();
        quote! {
            #key: ::core::option::Option<::source2_demo::__paths::ResolvedField<#count>>
        }
    });
    let resolved = fields.iter().map(|field| {
        let key = &field.name;
        quote! {
            #key: paths.next().and_then(|parts| ::source2_demo::__paths::ResolvedField::resolve(class, parts))
        }
    });
    let direct = fields.iter().map(direct_method);
    let bound = fields.iter().map(|field| bound_method(field, &vis));
    let view_doc = format!("Entity-bound reader for [`{name}`].");

    Ok(quote! {
        #(#attrs)*
        #vis struct #name {
            #(#slots,)*
        }

        impl ::source2_demo::__paths::FieldSet for #name {
            const COMPILED: &'static [&'static [::source2_demo::__paths::Segment<'static>]] =
                &[#(#compiled,)*];

            fn new(class: &::source2_demo::Class) -> Self {
                let mut paths = Self::COMPILED.iter();
                Self { #(#resolved,)* }
            }
        }

        #[doc = #view_doc]
        #vis struct #view<'a> {
            fields: ::std::rc::Rc<#name>,
            entity: &'a ::source2_demo::Entity,
        }

        impl #name {
            /// Paths for this entity's class, resolved once and bound to `entity`.
            #[inline]
            #vis fn get(entity: &::source2_demo::Entity) -> #view<'_> {
                #view {
                    fields: entity.class().cached_field_set::<Self>(),
                    entity,
                }
            }

            #(#direct)*
        }

        impl #view<'_> {
            #(#bound)*
        }
    })
}

fn validate(fields: &[FieldDecl]) -> syn::Result<()> {
    let mut names = Vec::new();
    for field in fields {
        let name = field.name.to_string();
        if matches!(name.as_str(), "get" | "new" | "fields") {
            return Err(syn::Error::new(
                field.name.span(),
                format!("`{name}` is a reserved accessor name"),
            ));
        }
        if names.iter().any(|seen: &String| seen == &name) {
            return Err(syn::Error::new(
                field.name.span(),
                format!("duplicate field `{name}`"),
            ));
        }
        names.push(name);
        check_wildcards(field)?;
    }
    Ok(())
}

fn check_wildcards(field: &FieldDecl) -> syn::Result<()> {
    let mut wildcards = 0usize;
    for component in field.path.value().split('.') {
        if component == "*" {
            wildcards += 1;
        } else if component.contains('*') {
            return Err(syn::Error::new(
                field.path.span(),
                "wildcard `*` must be its own path component",
            ));
        }
    }
    if wildcards != field.indices.len() {
        return Err(syn::Error::new(
            field.path.span(),
            "field parameters must match wildcard count",
        ));
    }
    Ok(())
}

fn direct_method(field: &FieldDecl) -> TokenStream {
    let FieldDecl {
        attrs,
        name,
        indices,
        ty,
        path,
    } = field;
    let args = index_args(indices);
    let read_args = indices.iter();
    quote! {
        #(#attrs)*
        #[doc = concat!("Read `", #path, "` from the current entity state.")]
        #[inline]
        fn #name(&self, entity: &::source2_demo::Entity, #(#args),*) -> ::core::option::Option<#ty> {
            self.#name.as_ref()?.read(entity, [#(#read_args),*])
        }
    }
}

fn bound_method(field: &FieldDecl, vis: &Visibility) -> TokenStream {
    let FieldDecl {
        attrs,
        name,
        indices,
        ty,
        path,
    } = field;
    let args = index_args(indices);
    let read_args = indices.iter();
    quote! {
        #(#attrs)*
        #[doc = concat!("Read `", #path, "` from the bound entity.")]
        #[inline]
        #vis fn #name(&self, #(#args),*) -> ::core::option::Option<#ty> {
            self.fields.#name(self.entity, #(#read_args),*)
        }
    }
}

fn index_args(indices: &[Ident]) -> Vec<TokenStream> {
    indices
        .iter()
        .map(|index| quote!(#index: usize))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::try_expand;

    fn message(input: &str) -> String {
        let tokens = input.parse().expect("test input");
        try_expand(tokens).expect_err("declaration should fail").to_string()
    }

    #[test]
    fn accepts_trailing_commas() {
        let tokens = r#"
            pub Stats {
                hp: i32 = "hp",
                kills[player, slot,]: u32 = "players.*.kills.*",
            }
        "#
        .parse()
        .expect("test input");
        try_expand(tokens).expect("trailing commas are valid");
    }

    #[test]
    fn rejects_duplicate_field_names() {
        let error = message(r#"Dup { hp: u32 = "a", hp: i32 = "b" }"#);
        assert!(error.contains("duplicate field `hp`"), "{error}");
    }

    #[test]
    fn requires_commas_between_declarations_and_parameters() {
        let fields = message(r#"Bad { hp: u32 = "a" mana: u32 = "b" }"#);
        assert!(fields.contains("expected `,`"), "{fields}");
        let indices = message(r#"Bad { kills[player index]: u32 = "players.*.kills" }"#);
        assert!(indices.contains("expected `,`"), "{indices}");
    }

    #[test]
    fn rejects_reserved_accessor_names() {
        for name in ["get", "new", "fields"] {
            let error = message(&format!(r#"Bad {{ {name}: u32 = "a" }}"#));
            assert!(
                error.contains(&format!("`{name}` is a reserved accessor name")),
                "{error}"
            );
        }
    }

    #[test]
    fn checks_wildcard_shape_on_the_path() {
        let count = message(r#"Bad { kills[player, slot]: u32 = "players.*.kills" }"#);
        assert!(
            count.contains("field parameters must match wildcard count"),
            "{count}"
        );
        let partial = message(r#"Bad { kills[player]: u32 = "players.*x.kills" }"#);
        assert!(
            partial.contains("wildcard `*` must be its own path component"),
            "{partial}"
        );
    }
}
