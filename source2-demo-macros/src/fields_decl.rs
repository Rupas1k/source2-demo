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
            if body.peek(Token![,]) {
                body.parse::<Token![,]>()?;
            }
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
                if content.peek(Token![,]) {
                    content.parse::<Token![,]>()?;
                }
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
    let parsed = match parse2::<FieldsInput>(input) {
        Ok(parsed) => parsed,
        Err(err) => return err.to_compile_error(),
    };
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
    let direct = fields.iter().map(|field| direct_method(field, &vis));
    let bound = fields.iter().map(|field| bound_method(field, &vis));
    let view_doc = format!("Entity-bound reader for [`{name}`].");

    quote! {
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
            /// Resolve the declared fields for this class and replay.
            #vis fn new(class: &::source2_demo::Class) -> Self {
                <Self as ::source2_demo::__paths::FieldSet>::new(class)
            }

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
    }
}

fn direct_method(field: &FieldDecl, vis: &Visibility) -> TokenStream {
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
        #vis fn #name(&self, entity: &::source2_demo::Entity, #(#args),*) -> ::core::option::Option<#ty> {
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
