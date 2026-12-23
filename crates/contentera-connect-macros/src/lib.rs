//! `#[served]`: calls of Database Connect that run here or in another process.
//!
//! ```ignore
//! #[served(Database)]
//! impl Database {
//!     /// The job `id`.
//!     pub async fn job(&self, id: Uuid) -> Result<Option<JobRow>> { .. }
//! }
//! ```
//!
//! keeps the block and adds, for every `pub async fn` in it:
//!
//! * the same call on `Database`, which runs it on `Database::Here` or sends
//!   its name and arguments through `Database::There`;
//! * an entry in the constant `DATABASE` of the module, with which the other
//!   process finds the call, reads the arguments and runs it.
//!
//! Arguments travel as owned data and arrive as what the call takes: `&str`
//! as text, `&[T]` as a list. Mistakes are compile errors: every argument and
//! answer has to be serializable.
//!
//! `#[here]` leaves a call out. `#[reads]` says that a call changes nothing,
//! so it may be sent a second time when a copy of the service goes away.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as Tokens;
use quote::{format_ident, quote};
use syn::{
    Attribute, Error, FnArg, GenericArgument, Ident, ImplItem, ItemImpl, Pat, PathArguments,
    Result, ReturnType, Type, Visibility, parse_macro_input,
};

#[proc_macro_attribute]
pub fn served(outside: TokenStream, block: TokenStream) -> TokenStream {
    let outside = parse_macro_input!(outside as Ident);
    let block = parse_macro_input!(block as ItemImpl);
    expand(&outside, block)
        .unwrap_or_else(Error::into_compile_error)
        .into()
}

fn expand(outside: &Ident, mut block: ItemImpl) -> Result<Tokens> {
    let inside = block.self_ty.clone();
    let (mut calls, mut entries) = (Vec::new(), Vec::new());
    for item in &mut block.items {
        let ImplItem::Fn(f) = item else { continue };
        let here_only = take(&mut f.attrs, "here");
        let repeatable = take(&mut f.attrs, "reads");
        if here_only || f.sig.asyncness.is_none() || !matches!(f.vis, Visibility::Public(_)) {
            continue;
        }
        let sig = &f.sig;
        let ReturnType::Type(_, answer) = &sig.output else {
            return Err(Error::new_spanned(sig, "a served call answers a `Result`"));
        };
        let mut inputs = sig.inputs.iter();
        let receiver = match inputs.next() {
            Some(FnArg::Receiver(r)) => r,
            _ => return Err(Error::new_spanned(sig, "a served call has a `self`")),
        };
        let (mut names, mut owned, mut given) = (Vec::new(), Vec::new(), Vec::new());
        for input in inputs {
            let FnArg::Typed(input) = input else { continue };
            let Pat::Ident(name) = &*input.pat else {
                return Err(Error::new_spanned(&input.pat, "give the argument a name"));
            };
            let name = &name.ident;
            let (ty, how) = own(&input.ty, name);
            names.push(name);
            owned.push(ty);
            given.push(how);
        }
        // Whatever is taken by value is changed by its last call.
        let bound = if receiver.reference.is_some() {
            quote!(on)
        } else {
            quote!(mut on)
        };
        let send = if repeatable {
            quote!(ask)
        } else {
            quote!(call)
        };
        let (docs, name, wire) = (docs(&f.attrs), &sig.ident, sig.ident.to_string());
        calls.push(quote! {
            #(#docs)*
            pub #sig {
                match self {
                    crate::#outside::Here(on) => on.#name(#(#names),*).await,
                    crate::#outside::There(#bound) => on.#send(#wire, &(#(&#names,)*)).await,
                }
            }
        });
        // A call that takes `self` ends what is held.
        let on = if receiver.reference.is_some() {
            quote!(held.as_mut())
        } else {
            quote!(held.take())
        };
        entries.push(quote! {
            (#wire, |held, body| Box::pin(async move {
                let on = #on.ok_or(crate::wire::Refused::Ended)?;
                let (#(#names,)*): (#(#owned,)*) = crate::wire::read(body)?;
                let answer: #answer = on.#name(#(#given),*).await;
                crate::wire::write(&answer)
            }))
        });
    }
    let table = format_ident!("{}", outside.to_string().to_uppercase());
    Ok(quote! {
        #block

        impl crate::#outside {
            #(#calls)*
        }

        /// What `#[served]` made callable from another process.
        pub(crate) const #table: &[crate::wire::Entry<#inside>] = &[#(#entries),*];
    })
}

/// Remove the mark `name`; says whether it was there.
fn take(attrs: &mut Vec<Attribute>, name: &str) -> bool {
    let before = attrs.len();
    attrs.retain(|a| !a.path().is_ident(name));
    attrs.len() < before
}

fn docs(attrs: &[Attribute]) -> Vec<&Attribute> {
    let kept = |a: &&Attribute| a.path().is_ident("doc") || a.path().is_ident("allow");
    attrs.iter().filter(kept).collect()
}

/// The type an argument is read as, and the expression that hands it on.
fn own(ty: &Type, name: &Ident) -> (Tokens, Tokens) {
    if let Type::Reference(r) = ty {
        return (owned(&r.elem), quote!(&#name));
    }
    if let Some(Type::Reference(r)) = optional(ty) {
        let inner = owned(&r.elem);
        let how = match &*r.elem {
            Type::Slice(_) => quote!(#name.as_deref()),
            e if is_str(e) => quote!(#name.as_deref()),
            _ => quote!(#name.as_ref()),
        };
        return (quote!(Option<#inner>), how);
    }
    (quote!(#ty), quote!(#name))
}

fn owned(ty: &Type) -> Tokens {
    match ty {
        Type::Slice(s) => {
            let of = &s.elem;
            quote!(Vec<#of>)
        }
        t if is_str(t) => quote!(String),
        t => quote!(#t),
    }
}

fn is_str(ty: &Type) -> bool {
    matches!(ty, Type::Path(p) if p.path.is_ident("str"))
}

/// The `T` of `Option<T>`.
fn optional(ty: &Type) -> Option<&Type> {
    let Type::Path(p) = ty else { return None };
    let last = p.path.segments.last().filter(|s| s.ident == "Option")?;
    match &last.arguments {
        PathArguments::AngleBracketed(a) => match a.args.first() {
            Some(GenericArgument::Type(t)) => Some(t),
            _ => None,
        },
        _ => None,
    }
}
