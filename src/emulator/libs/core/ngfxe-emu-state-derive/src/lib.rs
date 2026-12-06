// SPDX-License-Identifier: MPL-2.0

//! `#[derive(Visit)]` with a mandatory classification attribute on every field.
//!
//! Every field carries **exactly one** of `#[state]`, `#[whole]`, `#[fact("why")]` or
//! `#[skip(wiring|derived|transient|input)]`, and may add `#[wire(kind)]` or `#[mark(tag)]`; a field with no class, or
//! two, does not compile. `ngfxe-emu-state`'s crate docs give the semantics and an example. The expansion calls
//! `ngfxe_emu_state::__derive`.
//!
//! **Every field is named** for the schema writer: before its visit the expansion calls `dyn Visitor`'s `field` with
//! the field's schema name. That is the struct's `#[schema(prefix = "p->")]` before the Rust field's name
//! (`p->pllcr`), or the field's `#[schema(name = "p->cfg.base")]` where the reference expression differs. The call is
//! a no-op for every visitor but the schema writer, and compiled out without `ngfxe-emu-core`'s `schema-names` (the web
//! module).

use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as TokenStream2};
use quote::{quote, quote_spanned};
use syn::spanned::Spanned;
use syn::{Data, DeriveInput, Error, Fields, Ident, LitInt, LitStr, Member, Meta, parse_macro_input};

/// Derives `ngfxe_emu_state::Visit` (and `VisitElem`, so arrays of the type visit element by element).
#[proc_macro_derive(Visit, attributes(state, whole, fact, skip, wire, mark, schema))]
pub fn derive_visit(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match expand(&input) {
        Ok(ts) => ts.into(),
        Err(e) => e.to_compile_error().into(),
    }
}

const CLASSES: &str = "#[state], #[whole], #[fact(\"why\")] or #[skip(wiring|derived|transient|input)]";

enum Class {
    State,
    Whole,
    Fact(LitStr),
    Skip(Ident),
}

enum WireKind {
    Int(Ident),
    /// A C `int`: `i32` through `Visitor::int`, so a schema says `int`.
    CInt,
    /// A C `size_t`: `u64` through `Visitor::size`, so a schema says `size`.
    CSize,
    Bool8,
    Enum(u8),
    Bytes,
}

struct FieldSpec {
    member: Member,
    name: String,
    span: Span,
    class: Class,
    wire: Option<(WireKind, Span)>,
    marks: Vec<LitInt>,
    /// `#[schema(name = "...")]`: the field's name in a schema, verbatim.
    label: Option<LitStr>,
}

/// The string of `#[schema(prefix = "...")]` on the struct or `#[schema(name = "...")]` on a field.
fn schema_attr(attr: &syn::Attribute, key: &str) -> syn::Result<LitStr> {
    let mut found: Option<LitStr> = None;
    attr.parse_nested_meta(|m| {
        if m.path.is_ident(key) && found.is_none() {
            found = Some(m.value()?.parse()?);
            Ok(())
        } else {
            Err(m.error(format!("#[schema(...)] takes `{key} = \"...\"` here")))
        }
    })?;
    found.ok_or_else(|| Error::new(attr.path().span(), format!("#[schema({key} = \"...\")]")))
}

fn expand(input: &DeriveInput) -> syn::Result<TokenStream2> {
    let fields = match &input.data {
        Data::Struct(s) => &s.fields,
        Data::Enum(e) => {
            return Err(Error::new(
                e.enum_token.span,
                "derive(Visit) supports structs only; store an enum in a struct field with #[state] #[wire(...)]",
            ));
        }
        Data::Union(u) => return Err(Error::new(u.union_token.span, "derive(Visit) supports structs only")),
    };
    let mut prefix = String::new();
    for attr in input.attrs.iter().filter(|a| a.path().is_ident("schema")) {
        prefix = schema_attr(attr, "prefix")?.value();
    }
    let mut specs = Vec::new();
    let mut errors: Option<Error> = None;
    for (i, f) in fields.iter().enumerate() {
        match parse_field(f, i, matches!(fields, Fields::Named(_))) {
            Ok(s) => specs.push(s),
            Err(e) => match &mut errors {
                Some(all) => all.combine(e),
                None => errors = Some(e),
            },
        }
    }
    if let Some(e) = errors {
        return Err(e);
    }

    let root = quote!(::ngfxe_emu_state::__derive);
    let mut body = TokenStream2::new();
    for s in &specs {
        for tag in &s.marks {
            body.extend(quote_spanned!(tag.span()=> #root::Visitor::mark(&mut *v, #tag);));
        }
        let label = s
            .label
            .as_ref()
            .map_or_else(|| format!("{prefix}{}", s.name), LitStr::value);
        body.extend(quote_spanned!(s.span=> <dyn #root::Visitor>::field(&mut *v, #label);));
        body.extend(field_code(&root, s)?);
    }
    let ident = &input.ident;
    let (impl_g, ty_g, where_c) = input.generics.split_for_impl();
    Ok(quote! {
        impl #impl_g #root::Visit for #ident #ty_g #where_c {
            #[allow(unused_variables)]
            fn visit(&mut self, v: &mut dyn #root::Visitor) {
                #body
            }
        }
        impl #impl_g #root::VisitElem for #ident #ty_g #where_c {
            fn visit_slice(s: &mut [Self], v: &mut dyn #root::Visitor) {
                for x in s {
                    if !#root::Visitor::ok(&*v) {
                        break;
                    }
                    #root::Visit::visit(x, v);
                }
            }
        }
    })
}

fn field_code(root: &TokenStream2, s: &FieldSpec) -> syn::Result<TokenStream2> {
    let m = &s.member;
    let name = &s.name;
    let sp = s.span;
    let code = match (&s.class, &s.wire) {
        (Class::State, None) => quote_spanned!(sp=> #root::Visit::visit(&mut self.#m, v);),
        (Class::State, Some((WireKind::Int(t), _))) => {
            quote_spanned!(sp=> #root::visit_wire::<#t, _>(v, &mut self.#m, #name);)
        }
        (Class::State, Some((WireKind::CInt, _))) => {
            quote_spanned!(sp=> #root::visit_wire_int(v, &mut self.#m, #name);)
        }
        (Class::State, Some((WireKind::CSize, _))) => {
            quote_spanned!(sp=> #root::visit_wire_size(v, &mut self.#m, #name);)
        }
        (Class::State, Some((WireKind::Bool8, _))) => {
            quote_spanned!(sp=> #root::visit_wire::<bool, _>(v, &mut self.#m, #name);)
        }
        (Class::State, Some((WireKind::Enum(n), _))) => {
            quote_spanned!(sp=> #root::visit_enum(v, &mut self.#m, #n, #name);)
        }
        (Class::State, Some((WireKind::Bytes, wsp))) => {
            return Err(Error::new(
                *wsp,
                "#[wire(bytes)] is for a build fact: #[fact(\"why\")] #[wire(bytes)]",
            ));
        }
        (Class::Whole, None) => quote_spanned!(sp=> #root::visit_whole(v, &mut self.#m);),
        (Class::Whole, Some((_, wsp))) => {
            return Err(Error::new(
                *wsp,
                "#[whole] saves a buffer as it is; it takes no #[wire(...)]",
            ));
        }
        (Class::Fact(why), None) => quote_spanned!(sp=> #root::visit_fact(v, &self.#m, #why);),
        (Class::Fact(why), Some((WireKind::Int(t), _))) => {
            quote_spanned!(sp=> #root::visit_fact_as::<#t, _>(v, &self.#m, #why);)
        }
        (Class::Fact(why), Some((WireKind::CInt, _))) => {
            quote_spanned!(sp=> #root::visit_fact_as::<i32, _>(v, &self.#m, #why);)
        }
        (Class::Fact(why), Some((WireKind::CSize, _))) => {
            quote_spanned!(sp=> #root::visit_fact_as::<u64, _>(v, &self.#m, #why);)
        }
        (Class::Fact(why), Some((WireKind::Bool8, _))) => {
            quote_spanned!(sp=> #root::visit_fact_as::<bool, _>(v, &self.#m, #why);)
        }
        (Class::Fact(why), Some((WireKind::Enum(_), _))) => {
            quote_spanned!(sp=> #root::visit_fact_as::<u32, _>(v, &self.#m, #why);)
        }
        (Class::Fact(why), Some((WireKind::Bytes, _))) => {
            quote_spanned!(sp=> #root::visit_fact_bytes(v, &self.#m, #why);)
        }
        (Class::Skip(why), None) => {
            let variant = match why.to_string().as_str() {
                "wiring" => quote!(Wiring),
                "derived" => quote!(Derived),
                "transient" => quote!(Transient),
                _ => quote!(Input),
            };
            quote_spanned!(sp=> #root::visit_skip(v, #root::Skip::#variant);)
        }
        (Class::Skip(_), Some((_, wsp))) => {
            return Err(Error::new(
                *wsp,
                "a skipped field is not saved; it takes no #[wire(...)]",
            ));
        }
    };
    Ok(code)
}

fn parse_field(f: &syn::Field, index: usize, named: bool) -> syn::Result<FieldSpec> {
    let (member, name) = match &f.ident {
        Some(id) if named => (Member::Named(id.clone()), id.to_string()),
        _ => (Member::Unnamed(syn::Index::from(index)), index.to_string()),
    };
    let mut class: Option<(Class, Span)> = None;
    let mut wire: Option<(WireKind, Span)> = None;
    let mut marks = Vec::new();
    let mut label = None;
    for attr in &f.attrs {
        let path = attr.path();
        let found = if path.is_ident("schema") {
            if label.is_some() {
                return Err(Error::new(path.span(), "a field has one #[schema(name = \"...\")]"));
            }
            label = Some(schema_attr(attr, "name")?);
            None
        } else if path.is_ident("state") {
            bare(attr, "state")?;
            Some(Class::State)
        } else if path.is_ident("whole") {
            bare(attr, "whole")?;
            Some(Class::Whole)
        } else if path.is_ident("fact") {
            let why: LitStr = attr
                .parse_args()
                .map_err(|_| Error::new(path.span(), "a build fact says why it is one: #[fact(\"the reason\")]"))?;
            if why.value().trim().is_empty() {
                return Err(Error::new(
                    why.span(),
                    "a build fact says why it is one: the reason is empty",
                ));
            }
            Some(Class::Fact(why))
        } else if path.is_ident("skip") {
            let why: Ident = attr.parse_args().map_err(|_| {
                Error::new(
                    path.span(),
                    "#[skip(...)] says why: wiring, derived, transient or input",
                )
            })?;
            if !matches!(why.to_string().as_str(), "wiring" | "derived" | "transient" | "input") {
                return Err(Error::new(
                    why.span(),
                    format!("unknown skip reason `{why}`: wiring, derived, transient or input"),
                ));
            }
            Some(Class::Skip(why))
        } else if path.is_ident("wire") {
            if wire.is_some() {
                return Err(Error::new(path.span(), "a field has one #[wire(...)]"));
            }
            let kind: Ident = attr.parse_args().map_err(|_| {
                Error::new(
                    path.span(),
                    "#[wire(...)] names a wire encoding: u8..i64, int, size, bool8, enum8/16/32, bytes",
                )
            })?;
            wire = Some((wire_kind(&kind)?, path.span()));
            None
        } else if path.is_ident("mark") {
            let tag: LitInt = attr
                .parse_args()
                .map_err(|_| Error::new(path.span(), "#[mark(...)] takes the tag: #[mark(0x43540001)]"))?;
            tag.base10_parse::<u32>()
                .map_err(|_| Error::new(tag.span(), "a mark is a 32-bit tag"))?;
            marks.push(tag);
            None
        } else {
            None
        };
        if let Some(c) = found {
            if class.is_some() {
                return Err(Error::new(
                    path.span(),
                    format!("field `{name}` has two state attributes; it takes exactly one of {CLASSES}"),
                ));
            }
            class = Some((c, path.span()));
        }
    }
    let Some((class, _)) = class else {
        let at = f.ident.as_ref().map_or_else(|| f.ty.span(), Ident::span);
        return Err(Error::new(
            at,
            format!("field `{name}` has no state attribute; every field takes exactly one of {CLASSES}"),
        ));
    };
    Ok(FieldSpec {
        member,
        name,
        span: f.span(),
        class,
        wire,
        marks,
        label,
    })
}

fn bare(attr: &syn::Attribute, what: &str) -> syn::Result<()> {
    match &attr.meta {
        Meta::Path(_) => Ok(()),
        _ => Err(Error::new(attr.path().span(), format!("#[{what}] takes no arguments"))),
    }
}

fn wire_kind(k: &Ident) -> syn::Result<WireKind> {
    let s = k.to_string();
    Ok(match s.as_str() {
        "u8" | "u16" | "u32" | "u64" | "i8" | "i16" | "i32" | "i64" => WireKind::Int(k.clone()),
        "int" => WireKind::CInt,
        "size" => WireKind::CSize,
        "bool8" => WireKind::Bool8,
        "enum8" => WireKind::Enum(1),
        "enum16" => WireKind::Enum(2),
        "enum32" => WireKind::Enum(4),
        "bytes" => WireKind::Bytes,
        _ => {
            return Err(Error::new(
                k.span(),
                format!("unknown wire encoding `{s}`: u8..i64, int, size, bool8, enum8/16/32, bytes"),
            ));
        }
    })
}
