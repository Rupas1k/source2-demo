use quote::quote;
use syn::{GenericArgument, PathArguments, Type};

/// `Name`, `source2_demo::Name`, `source2_demo::prelude::Name`, and the
/// `proto`, `writer`, and `metadata` modules. A leading `::`, `crate`, `self`,
/// or `super` is ignored.
pub(crate) fn is_source2_type(ty: &Type, name: &str) -> bool {
    let Type::Path(path) = peel(ty) else {
        return false;
    };
    if path.qself.is_some() {
        return false;
    }
    let Some(last) = path.path.segments.last() else {
        return false;
    };
    if last.ident != name || !matches!(last.arguments, PathArguments::None) {
        return false;
    }
    path.path.segments.iter().rev().skip(1).all(|segment| {
        matches!(segment.arguments, PathArguments::None)
            && (segment.ident == "source2_demo"
                || segment.ident == "prelude"
                || segment.ident == "proto"
                || segment.ident == "writer"
                || segment.ident == "metadata"
                || segment.ident == "crate"
                || segment.ident == "self"
                || segment.ident == "super")
    })
}

pub(crate) fn referenced_or_owned_type(ty: &Type) -> (Type, bool) {
    if let Some(elem) = reference_elem(ty, false).or_else(|| reference_elem(ty, true)) {
        (elem.clone(), true)
    } else {
        (ty.clone(), false)
    }
}

pub(crate) fn is_context_type(ty: &Type) -> bool {
    shared_source2(ty, "Context")
}

pub(crate) fn is_entity_type(ty: &Type) -> bool {
    shared_source2(ty, "Entity")
}

pub(crate) fn is_entity_events_type(ty: &Type) -> bool {
    is_source2_type(ty, "EntityEvents")
}

pub(crate) fn is_entity_events_ref_type(ty: &Type) -> bool {
    shared_source2(ty, "EntityEvents")
}

pub(crate) fn is_game_event_type(ty: &Type) -> bool {
    shared_source2(ty, "GameEvent")
}

pub(crate) fn is_string_table_type(ty: &Type) -> bool {
    shared_source2(ty, "StringTable")
}

pub(crate) fn is_modified_indices_type(ty: &Type) -> bool {
    slice_of(ty, "i32")
}

#[cfg(any(feature = "dota", feature = "citadel"))]
pub(crate) fn is_combat_log_type(ty: &Type) -> bool {
    shared_source2(ty, "CombatLogEntry")
}

#[cfg(any(feature = "dota", feature = "citadel"))]
pub(crate) fn is_citadel_combat_log_type(ty: &Type) -> bool {
    shared_source2(ty, "CitadelCombatLogEntry")
}

pub(crate) fn is_field_value_ref_type(ty: &Type) -> bool {
    shared_source2(ty, "FieldValue")
}

pub(crate) fn is_field_value_type(ty: &Type) -> bool {
    is_source2_type(ty, "FieldValue")
}

pub(crate) fn is_raw_field_value_type(ty: &Type) -> bool {
    is_field_value_ref_type(ty) || is_field_value_type(ty)
}

pub(crate) fn is_demo_command_type(ty: &Type) -> bool {
    is_source2_type(ty, "EDemoCommands")
}

pub(crate) fn is_message_type(ty: &Type) -> bool {
    is_u32(ty) || is_message_enum(ty)
}

pub(crate) fn is_message_type_ref(ty: &Type) -> bool {
    reference_elem(ty, false).is_some_and(is_message_enum)
}

pub(crate) fn canonical_message_type(ty: &Type) -> Option<String> {
    if is_u32(ty) {
        return Some("u32".to_string());
    }
    let Type::Path(path) = peel(ty) else {
        return None;
    };
    let ident = path.path.segments.last()?.ident.to_string();
    is_message_enum(ty).then_some(ident)
}

pub(crate) fn is_payload_type(ty: &Type) -> bool {
    slice_of(ty, "u8")
}

pub(crate) fn is_u32(ty: &Type) -> bool {
    is_ident(ty, "u32")
}

pub(crate) fn is_i32(ty: &Type) -> bool {
    is_ident(ty, "i32")
}

pub(crate) fn is_shared_str(ty: &Type) -> bool {
    reference_elem(ty, false).is_some_and(|elem| is_ident(elem, "str"))
}

pub(crate) fn is_owned_string(ty: &Type) -> bool {
    is_ident(ty, "String")
}

pub(crate) fn is_shared_string(ty: &Type) -> bool {
    reference_elem(ty, false).is_some_and(|elem| is_ident(elem, "String"))
}

pub(crate) fn is_packet_messages_type(ty: &Type) -> bool {
    let Some(elem) = reference_elem(ty, true) else {
        return false;
    };
    let Type::Path(path) = peel(elem) else {
        return false;
    };
    let Some(segment) = path.path.segments.last() else {
        return false;
    };
    if segment.ident != "Vec" {
        return false;
    }
    let PathArguments::AngleBracketed(args) = &segment.arguments else {
        return false;
    };
    let mut types = args.args.iter().filter_map(|arg| match arg {
        GenericArgument::Type(ty) => Some(ty),
        _ => None,
    });
    let Some(element) = types.next() else {
        return false;
    };
    types.next().is_none() && is_source2_type(element, "PacketMessage")
}

pub(crate) fn is_string_table_entry_type(ty: &Type) -> bool {
    reference_elem(ty, true).is_some_and(|elem| is_source2_type(elem, "StringTableEntryUpdate"))
}

pub(crate) fn is_rewrite_field_value_type(ty: &Type) -> bool {
    is_shared_str(ty)
        || is_owned_string(ty)
        || is_shared_string(ty)
        || ["bool", "f32", "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64"]
            .into_iter()
            .any(|name| is_ident(ty, name))
        || is_f32_array(ty, 2)
        || is_f32_array(ty, 3)
        || is_f32_array(ty, 4)
        || is_raw_field_value_type(ty)
}

pub(crate) fn entity_args(method: &syn::ImplItemFn, attribute: &str) -> syn::Result<proc_macro2::TokenStream> {
    if method.sig.receiver().is_none() {
        return Err(syn::Error::new_spanned(&method.sig, format!("#[{attribute}] requires a self receiver")));
    }
    let mut args = Vec::new();
    for input in method.sig.inputs.iter().skip(1) {
        let syn::FnArg::Typed(pat_type) = input else {
            continue;
        };
        let ty = pat_type.ty.as_ref();
        let arg = if is_context_type(ty) {
            quote! { ctx }
        } else if is_entity_events_type(ty) {
            quote! { event }
        } else if is_entity_events_ref_type(ty) {
            quote! { &event }
        } else if is_entity_type(ty) {
            quote! { entity }
        } else {
            return Err(syn::Error::new_spanned(
                pat_type,
                format!("unsupported #[{attribute}] argument, expected &Context, EntityEvents or &Entity"),
            ));
        };
        args.push(arg);
    }
    Ok(quote! { #(#args),* })
}

fn shared_source2(ty: &Type, name: &str) -> bool {
    reference_elem(ty, false).is_some_and(|elem| is_source2_type(elem, name))
}

fn is_message_enum(ty: &Type) -> bool {
    [
        "EDemoCommands",
        "EBaseUserMessages",
        "EBaseGameEvents",
        "SvcMessages",
        "NetMessages",
        "EDotaUserMessages",
        "CitadelUserMessageIds",
        "ECitadelGameEvents",
        "ECstrike15UserMessages",
        "ECsgoGameEvents",
    ]
    .into_iter()
    .any(|name| is_source2_type(ty, name))
}

fn reference_elem(ty: &Type, mutable: bool) -> Option<&Type> {
    let Type::Reference(reference) = peel(ty) else {
        return None;
    };
    (reference.mutability.is_some() == mutable).then_some(reference.elem.as_ref())
}

fn slice_of(ty: &Type, element: &str) -> bool {
    let Some(elem) = reference_elem(ty, false) else {
        return false;
    };
    let Type::Slice(slice) = peel(elem) else {
        return false;
    };
    is_ident(&slice.elem, element)
}

fn is_ident(ty: &Type, name: &str) -> bool {
    match peel(ty) {
        Type::Path(path) if path.qself.is_none() => path.path.is_ident(name),
        _ => false,
    }
}

fn is_f32_array(ty: &Type, len: u64) -> bool {
    let Type::Array(array) = peel(ty) else {
        return false;
    };
    if !is_ident(&array.elem, "f32") {
        return false;
    }
    match &array.len {
        syn::Expr::Lit(expr) => match &expr.lit {
            syn::Lit::Int(value) => value.base10_parse::<u64>().ok() == Some(len),
            _ => false,
        },
        _ => false,
    }
}

fn peel(ty: &Type) -> &Type {
    match ty {
        Type::Paren(paren) => peel(&paren.elem),
        Type::Group(group) => peel(&group.elem),
        other => other,
    }
}
