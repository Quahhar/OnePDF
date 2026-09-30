//! The engine's API as the web side needs it: functions, and the value types
//! they carry, in the shape serde puts them on the wire.

use std::collections::{BTreeSet, HashMap, VecDeque};

use syn::{Attribute, Expr, Fields, FnArg, GenericArgument, Item, Lit, Pat, PathArguments, ReturnType, Type};

use crate::rename::{self, RenameRule};

pub struct Api {
    /// In the order the engine declares them.
    pub functions: Vec<Function>,
    /// Every type a function reaches, in declaration order.
    pub types: Vec<TypeDef>,
}

pub struct Function {
    /// `one_pdf::api` path segments after `api`, ending in the function name.
    pub module: Vec<String>,
    pub name: String,
    pub docs: Vec<String>,
    pub is_async: bool,
    pub params: Vec<Param>,
    pub output: Output,
}

impl Function {
    pub fn js_name(&self) -> String {
        rename::js_name(&self.name)
    }
}

pub struct Param {
    pub name: String,
    pub ty: Ty,
}

impl Param {
    pub fn js_name(&self) -> String {
        rename::js_name(&self.name)
    }
}

pub enum Output {
    /// Returns the value itself.
    Plain(Ty),
    /// Returns `Result<T, String>`; the error is the engine's refusal.
    Fallible(Ty),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ty {
    Unit,
    Bool,
    /// A Rust numeric primitive, by name.
    Number(String),
    String,
    /// A byte buffer, carried as one block (`Uint8Array`).
    Bytes,
    Option(Box<Ty>),
    List(Box<Ty>),
    /// A type declared in `api`, by name.
    Named(String),
}

impl Ty {
    pub fn contains_bytes(&self) -> bool {
        match self {
            Ty::Bytes => true,
            Ty::Option(inner) | Ty::List(inner) => inner.contains_bytes(),
            _ => false,
        }
    }

    fn named(&self, into: &mut Vec<String>) {
        match self {
            Ty::Named(name) => into.push(name.clone()),
            Ty::Option(inner) | Ty::List(inner) => inner.named(into),
            _ => {}
        }
    }
}

pub struct TypeDef {
    pub module: Vec<String>,
    pub name: String,
    pub docs: Vec<String>,
    pub kind: TypeKind,
}

pub enum TypeKind {
    Struct(Vec<Field>),
    /// Unit variants only, by their wire names.
    Enum(Vec<Variant>),
}

pub struct Field {
    pub wire_name: String,
    pub docs: Vec<String>,
    pub ty: Ty,
}

pub struct Variant {
    pub wire_name: String,
    pub docs: Vec<String>,
}

/// Read the expanded `api` module.
pub fn read(expanded: &str) -> Result<Api, String> {
    let file = syn::parse_file(expanded).map_err(|error| format!("cannot parse the expanded api: {error}"))?;
    let api = file
        .items
        .iter()
        .find_map(|item| match item {
            Item::Mod(module) if module.ident == "api" => module.content.as_ref(),
            _ => None,
        })
        .ok_or("the expanded source has no `api` module")?;

    let mut functions = Vec::new();
    let mut declared = Vec::new();
    walk(&api.1, &mut Vec::new(), &mut functions, &mut declared)?;

    let mut seen_functions = HashMap::new();
    for function in &functions {
        if let Some(other) = seen_functions.insert(function.js_name(), &function.module) {
            return Err(format!(
                "`{}` is declared in both api::{} and api::{}; the web exports share one namespace",
                function.name,
                other.join("::"),
                function.module.join("::")
            ));
        }
    }

    let types = reachable(&functions, declared)?;
    Ok(Api { functions, types })
}

fn walk(
    items: &[Item],
    path: &mut Vec<String>,
    functions: &mut Vec<Function>,
    declared: &mut Vec<(Vec<String>, Item)>,
) -> Result<(), String> {
    for item in items {
        match item {
            Item::Mod(module) => {
                if let Some((_, content)) = &module.content {
                    path.push(module.ident.to_string());
                    walk(content, path, functions, declared)?;
                    path.pop();
                }
            }
            Item::Fn(function) if is_public(&function.vis) => {
                let markers = frb_markers(&function.attrs)?;
                if markers.contains("init") || markers.contains("ignore") {
                    continue;
                }
                functions.push(read_function(path, function)?);
            }
            Item::Struct(item) if is_public(&item.vis) => declared.push((path.clone(), item.clone().into())),
            Item::Enum(item) if is_public(&item.vis) => declared.push((path.clone(), item.clone().into())),
            _ => {}
        }
    }
    Ok(())
}

fn is_public(vis: &syn::Visibility) -> bool {
    matches!(vis, syn::Visibility::Public(_))
}

fn read_function(path: &[String], function: &syn::ItemFn) -> Result<Function, String> {
    let name = function.sig.ident.to_string();
    let at = || format!("api::{}::{name}", path.join("::"));
    if !function.sig.generics.params.is_empty() {
        return Err(format!("{}: generic functions cannot be exported", at()));
    }
    let mut params = Vec::new();
    for input in &function.sig.inputs {
        let FnArg::Typed(typed) = input else {
            return Err(format!("{}: methods cannot be exported", at()));
        };
        let Pat::Ident(ident) = typed.pat.as_ref() else {
            return Err(format!("{}: parameters must be plain names", at()));
        };
        let ty = read_type(&typed.ty, Context::Signature).map_err(|error| format!("{}: parameter `{}`: {error}", at(), ident.ident))?;
        if ty == Ty::Unit {
            return Err(format!("{}: parameter `{}` is `()`", at(), ident.ident));
        }
        params.push(Param {
            name: ident.ident.to_string(),
            ty,
        });
    }
    let output = match &function.sig.output {
        ReturnType::Default => Output::Plain(Ty::Unit),
        ReturnType::Type(_, ty) => match result_ok_type(ty).map_err(|error| format!("{}: {error}", at()))? {
            Some(ok) => Output::Fallible(read_type(ok, Context::Signature).map_err(|error| format!("{}: return: {error}", at()))?),
            None => Output::Plain(read_type(ty, Context::Signature).map_err(|error| format!("{}: return: {error}", at()))?),
        },
    };
    Ok(Function {
        module: path.to_vec(),
        name,
        docs: docs(&function.attrs),
        is_async: function.sig.asyncness.is_some(),
        params,
        output,
    })
}

/// `T` of a `Result<T, String>`, `None` for any other type.
fn result_ok_type(ty: &Type) -> Result<Option<&Type>, String> {
    let Type::Path(path) = ty else { return Ok(None) };
    let Some(last) = path.path.segments.last() else { return Ok(None) };
    if last.ident != "Result" {
        return Ok(None);
    }
    let args = generic_types(&last.arguments);
    match args.as_slice() {
        [ok, error] if is_path_named(error, "String") => Ok(Some(ok)),
        _ => Err("only `Result<T, String>` can be exported; its error becomes the JavaScript error's message".into()),
    }
}

#[derive(Clone, Copy)]
enum Context {
    /// A parameter or return value: the generated export converts byte buffers.
    Signature,
    /// A struct field: serde alone writes it, so a byte buffer must say so.
    Field { serde_bytes: bool },
}

fn read_type(ty: &Type, context: Context) -> Result<Ty, String> {
    match ty {
        Type::Tuple(tuple) if tuple.elems.is_empty() => Ok(Ty::Unit),
        Type::Paren(inner) => read_type(&inner.elem, context),
        Type::Path(path) if path.qself.is_none() => {
            let last = path.path.segments.last().ok_or("empty type path")?;
            let name = last.ident.to_string();
            let args = generic_types(&last.arguments);
            match (name.as_str(), args.as_slice()) {
                ("bool", []) => Ok(Ty::Bool),
                ("u8" | "u16" | "u32" | "u64" | "i8" | "i16" | "i32" | "i64" | "f32" | "f64", []) => Ok(Ty::Number(name)),
                ("String", []) => Ok(Ty::String),
                ("Vec", [element]) if is_path_named(element, "u8") => match context {
                    Context::Signature | Context::Field { serde_bytes: true } => Ok(Ty::Bytes),
                    Context::Field { serde_bytes: false } => Err(
                        "a `Vec<u8>` field must be marked `#[serde(with = \"serde_bytes\")]`, or it crosses as an array of numbers".into(),
                    ),
                },
                ("Vec", [element]) => {
                    if let Context::Field { serde_bytes: true } = context {
                        return Err("`serde_bytes` applies only to `Vec<u8>` and `Option<Vec<u8>>`".into());
                    }
                    Ok(Ty::List(Box::new(read_type(element, context)?)))
                }
                ("Option", [inner]) => Ok(Ty::Option(Box::new(read_type(inner, context)?))),
                (_, []) if name.chars().next().is_some_and(char::is_uppercase) => {
                    if let Context::Field { serde_bytes: true } = context {
                        return Err("`serde_bytes` applies only to `Vec<u8>` and `Option<Vec<u8>>`".into());
                    }
                    Ok(Ty::Named(name))
                }
                _ => Err(format!("`{}` has no JavaScript counterpart here", quote::quote!(#ty))),
            }
        }
        _ => Err(format!("`{}` has no JavaScript counterpart here", quote::quote!(#ty))),
    }
}

fn generic_types(arguments: &PathArguments) -> Vec<&Type> {
    match arguments {
        PathArguments::AngleBracketed(args) => args
            .args
            .iter()
            .filter_map(|arg| match arg {
                GenericArgument::Type(ty) => Some(ty),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn is_path_named(ty: &Type, name: &str) -> bool {
    matches!(ty, Type::Path(path) if path.qself.is_none() && path.path.is_ident(name))
}

/// The value types the functions reach, each resolved once.
fn reachable(functions: &[Function], declared: Vec<(Vec<String>, Item)>) -> Result<Vec<TypeDef>, String> {
    let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
    for (index, (_, item)) in declared.iter().enumerate() {
        let ident = match item {
            Item::Struct(item) => &item.ident,
            Item::Enum(item) => &item.ident,
            _ => unreachable!("only structs and enums are collected"),
        };
        by_name.entry(ident.to_string()).or_default().push(index);
    }

    let mut queue = VecDeque::new();
    for function in functions {
        let mut names = Vec::new();
        for param in &function.params {
            param.ty.named(&mut names);
        }
        match &function.output {
            Output::Plain(ty) | Output::Fallible(ty) => ty.named(&mut names),
        }
        queue.extend(names.into_iter().map(|name| (name, format!("api::{}::{}", function.module.join("::"), function.name))));
    }

    let mut resolved: HashMap<usize, TypeDef> = HashMap::new();
    let mut visited = BTreeSet::new();
    while let Some((name, used_by)) = queue.pop_front() {
        if !visited.insert(name.clone()) {
            continue;
        }
        let index = match by_name.get(&name).map(Vec::as_slice) {
            Some([index]) => *index,
            Some(_) => return Err(format!("`{name}` (used by {used_by}) is declared more than once under api")),
            None => return Err(format!("`{name}` (used by {used_by}) is not declared under api, so it has no wire shape to export")),
        };
        let (module, item) = &declared[index];
        let def = read_type_def(module, item)?;
        if let TypeKind::Struct(fields) = &def.kind {
            let mut names = Vec::new();
            for field in fields {
                field.ty.named(&mut names);
            }
            queue.extend(names.into_iter().map(|field_type| (field_type, format!("api::{}::{}", module.join("::"), def.name))));
        }
        resolved.insert(index, def);
    }

    let mut order: Vec<usize> = resolved.keys().copied().collect();
    order.sort_unstable();
    Ok(order.into_iter().map(|index| resolved.remove(&index).expect("resolved above")).collect())
}

fn read_type_def(module: &[String], item: &Item) -> Result<TypeDef, String> {
    let (ident, attrs, generics) = match item {
        Item::Struct(item) => (&item.ident, &item.attrs, &item.generics),
        Item::Enum(item) => (&item.ident, &item.attrs, &item.generics),
        _ => unreachable!("only structs and enums are collected"),
    };
    let at = format!("api::{}::{ident}", module.join("::"));
    if !generics.params.is_empty() {
        return Err(format!("{at}: generic types cannot be exported"));
    }
    let container = serde_container(attrs).map_err(|error| format!("{at}: {error}"))?;
    let kind = match item {
        Item::Struct(item) => {
            let Fields::Named(named) = &item.fields else {
                return Err(format!("{at}: only structs with named fields can be exported"));
            };
            let mut fields = Vec::new();
            for field in &named.named {
                let rust_name = field.ident.as_ref().expect("named field").to_string();
                let serde = serde_field(&field.attrs).map_err(|error| format!("{at}.{rust_name}: {error}"))?;
                let ty = read_type(&field.ty, Context::Field { serde_bytes: serde.bytes })
                    .map_err(|error| format!("{at}.{rust_name}: {error}"))?;
                fields.push(Field {
                    wire_name: serde.rename.unwrap_or_else(|| container.apply_to_field(&rust_name)),
                    docs: docs(&field.attrs),
                    ty,
                });
            }
            TypeKind::Struct(fields)
        }
        Item::Enum(item) => {
            let mut variants = Vec::new();
            for variant in &item.variants {
                if !matches!(variant.fields, Fields::Unit) {
                    return Err(format!(
                        "{at}::{}: only enums of plain variants can be exported (a variant with data would need a tagged union)",
                        variant.ident
                    ));
                }
                let serde = serde_field(&variant.attrs).map_err(|error| format!("{at}::{}: {error}", variant.ident))?;
                if serde.bytes {
                    return Err(format!("{at}::{}: `with` has no meaning on a plain variant", variant.ident));
                }
                variants.push(Variant {
                    wire_name: serde.rename.unwrap_or_else(|| container.apply_to_variant(&variant.ident.to_string())),
                    docs: docs(&variant.attrs),
                });
            }
            TypeKind::Enum(variants)
        }
        _ => unreachable!("only structs and enums are collected"),
    };
    Ok(TypeDef {
        module: module.to_vec(),
        name: ident.to_string(),
        docs: docs(attrs),
        kind,
    })
}

/// The container's `#[serde(..)]` settings. Only renaming is understood;
/// anything else could change the wire shape, so it stops generation.
fn serde_container(attrs: &[Attribute]) -> Result<RenameRule, String> {
    let mut rule = RenameRule::None;
    for attr in attrs.iter().filter(|attr| attr.path().is_ident("serde")) {
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("rename_all") {
                let value: syn::LitStr = meta.value()?.parse()?;
                rule = RenameRule::parse(&value.value())
                    .ok_or_else(|| meta.error(format!("unknown rename rule `{}`", value.value())))?;
                Ok(())
            } else {
                Err(meta.error("this serde setting is not understood by the web codegen"))
            }
        })
        .map_err(|error| format!("#[serde]: {error}"))?;
    }
    Ok(rule)
}

#[derive(Default)]
struct SerdeField {
    rename: Option<String>,
    bytes: bool,
}

fn serde_field(attrs: &[Attribute]) -> Result<SerdeField, String> {
    let mut field = SerdeField::default();
    for attr in attrs.iter().filter(|attr| attr.path().is_ident("serde")) {
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("rename") {
                let value: syn::LitStr = meta.value()?.parse()?;
                field.rename = Some(value.value());
                Ok(())
            } else if meta.path.is_ident("with") {
                let value: syn::LitStr = meta.value()?.parse()?;
                if value.value() != "serde_bytes" {
                    return Err(meta.error("only `with = \"serde_bytes\"` is understood by the web codegen"));
                }
                field.bytes = true;
                Ok(())
            } else {
                Err(meta.error("this serde setting is not understood by the web codegen"))
            }
        })
        .map_err(|error| format!("#[serde]: {error}"))?;
    }
    Ok(field)
}

const FRB_ENCODED: &str = "frb_encoded(";

/// The words inside an item's `#[frb(..)]` markers, as `--cfg frb_expand`
/// leaves them: `#[doc = "frb_encoded(<hex of the attribute>)"]`.
fn frb_markers(attrs: &[Attribute]) -> Result<BTreeSet<String>, String> {
    let mut markers = BTreeSet::new();
    for text in doc_strings(attrs) {
        let Some(hex) = text.trim().strip_prefix(FRB_ENCODED).and_then(|rest| rest.strip_suffix(')')) else {
            continue;
        };
        let decoded = decode_hex(hex).ok_or_else(|| format!("malformed frb marker `{text}`"))?;
        let tokens: proc_macro2::TokenStream = decoded
            .parse()
            .map_err(|error| format!("malformed frb marker `{decoded}`: {error}"))?;
        collect_idents(tokens, &mut markers);
    }
    Ok(markers)
}

fn collect_idents(tokens: proc_macro2::TokenStream, into: &mut BTreeSet<String>) {
    for token in tokens {
        match token {
            proc_macro2::TokenTree::Ident(ident) => {
                into.insert(ident.to_string());
            }
            proc_macro2::TokenTree::Group(group) => collect_idents(group.stream(), into),
            _ => {}
        }
    }
}

fn decode_hex(hex: &str) -> Option<String> {
    if !hex.len().is_multiple_of(2) {
        return None;
    }
    let bytes = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok())
        .collect::<Option<Vec<u8>>>()?;
    String::from_utf8(bytes).ok()
}

fn doc_strings(attrs: &[Attribute]) -> impl Iterator<Item = String> + '_ {
    attrs.iter().filter_map(|attr| {
        if !attr.path().is_ident("doc") {
            return None;
        }
        let syn::Meta::NameValue(name_value) = &attr.meta else { return None };
        match &name_value.value {
            Expr::Lit(expr) => match &expr.lit {
                Lit::Str(text) => Some(text.value()),
                _ => None,
            },
            _ => None,
        }
    })
}

/// Documentation lines, without the frb markers.
fn docs(attrs: &[Attribute]) -> Vec<String> {
    // `split`, not `lines`: a blank `///` is an empty string, and it is the
    // paragraph break.
    let lines: Vec<String> = doc_strings(attrs)
        .filter(|text| !text.trim().starts_with(FRB_ENCODED))
        .flat_map(|text| {
            text.split('\n')
                .map(|line| line.strip_suffix('\r').unwrap_or(line))
                .map(|line| line.strip_prefix(' ').unwrap_or(line).trim_end().to_owned())
                .collect::<Vec<_>>()
        })
        .collect();
    let start = lines.iter().position(|line| !line.trim().is_empty()).unwrap_or(lines.len());
    let end = lines.iter().rposition(|line| !line.trim().is_empty()).map_or(start, |i| i + 1);
    lines[start..end].to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn api(source: &str) -> Result<Api, String> {
        read(&format!("pub mod api {{ {source} }}"))
    }

    fn encoded(attribute: &str) -> String {
        let hex: String = attribute.bytes().map(|byte| format!("{byte:02x}")).collect();
        format!("#[doc = \"frb_encoded({hex})\"]")
    }

    #[test]
    fn reads_functions_and_the_types_they_reach() {
        let api = api(&format!(
            r#"pub mod pages {{
                /// A page.
                #[serde(rename_all = "camelCase")]
                pub struct Page {{ pub page_index: u32, pub kind: Kind, #[serde(with = "serde_bytes")] pub png: Vec<u8> }}
                #[serde(rename_all = "camelCase")]
                pub enum Kind {{ Scanned, BornDigital }}
                pub struct Unused {{ pub x: u32 }}
                {init}
                pub fn init_app() {{}}
                /// Look one up.
                ///
                /// By index.
                {sync}
                pub fn page_at(id: u32, bytes: Vec<u8>) -> Result<Option<Page>, String> {{ todo!() }}
                pub async fn render(pages: Vec<Vec<u8>>) -> Vec<u8> {{ todo!() }}
            }}"#,
            init = encoded("#[frb(init)]"),
            sync = encoded("#[frb(sync)]"),
        ))
        .unwrap();

        let names: Vec<_> = api.functions.iter().map(Function::js_name).collect();
        assert_eq!(names, ["pageAt", "render"], "the bridge's init hook is not exported");
        assert_eq!(
            api.functions[0].docs,
            ["Look one up.", "", "By index."],
            "paragraph breaks are kept; frb markers are not documentation"
        );
        assert_eq!(api.functions[0].params[1].ty, Ty::Bytes);
        assert!(api.functions[1].is_async);
        assert_eq!(api.functions[1].params[0].ty, Ty::List(Box::new(Ty::Bytes)));

        let types: Vec<_> = api.types.iter().map(|def| def.name.as_str()).collect();
        assert_eq!(types, ["Page", "Kind"], "unreachable types are left out");
        let TypeKind::Struct(fields) = &api.types[0].kind else { panic!() };
        let wire: Vec<_> = fields.iter().map(|field| field.wire_name.as_str()).collect();
        assert_eq!(wire, ["pageIndex", "kind", "png"]);
        assert_eq!(fields[2].ty, Ty::Bytes);
        let TypeKind::Enum(variants) = &api.types[1].kind else { panic!() };
        assert_eq!(variants[1].wire_name, "bornDigital");
    }

    #[test]
    fn refuses_what_it_cannot_describe() {
        let unmarked = api("pub mod m { pub struct S { pub data: Vec<u8> } pub fn f() -> S { todo!() } }");
        assert!(unmarked.err().unwrap().contains("serde_bytes"));

        let tagged = api(r#"pub mod m { #[serde(tag = "type")] pub enum E { A } pub fn f() -> E { todo!() } }"#);
        assert!(tagged.err().unwrap().contains("not understood"));

        let data_variant = api("pub mod m { pub enum E { A(u32) } pub fn f() -> E { todo!() } }");
        assert!(data_variant.err().unwrap().contains("plain variants"));

        let other_error = api("pub mod m { pub fn f() -> Result<u32, Error> { todo!() } }");
        assert!(other_error.err().unwrap().contains("Result<T, String>"));

        let undeclared = api("pub mod m { pub fn f() -> Missing { todo!() } }");
        assert!(undeclared.err().unwrap().contains("not declared"));

        let clash = api("pub mod a { pub fn f() {} } pub mod b { pub fn f() {} }");
        assert!(clash.err().unwrap().contains("one namespace"));
    }
}
