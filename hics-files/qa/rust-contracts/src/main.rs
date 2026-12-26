//! Inspect source declarations before cfg expansion, including platform backends.
use quote::ToTokens;
use std::{env, fs};
use syn::spanned::Spanned;
use syn::{
    visit::{self, Visit},
    *,
};

struct Inventory<'a>(&'a str, usize);
fn compact(value: &impl ToTokens) -> String {
    value.to_token_stream().to_string().replace(' ', "")
}
impl Inventory<'_> {
    fn record(&self, class: &str, item: &impl Spanned, value: &str) {
        println!("{class} {}:{} {value}", self.0, item.span().start().line);
    }
    fn signature(&self, sig: &Signature) {
        for arg in &sig.inputs {
            if let FnArg::Typed(arg) = arg {
                let t = compact(&arg.ty);
                if matches!(
                    t.as_str(),
                    "String"
                        | "PathBuf"
                        | "std::string::String"
                        | "std::path::PathBuf"
                        | "&String"
                        | "&PathBuf"
                ) {
                    self.record("owned", arg, &format!("{} {}", sig.ident, compact(arg)));
                }
            }
        }
    }
    fn result(&self, sig: &Signature, attrs: &[Attribute]) {
        let name = sig.ident.to_string();
        if matches!(
            name.as_str(),
            "open"
                | "spawn"
                | "write_all"
                | "open_directory"
                | "open_picker_archive"
                | "spawn_desktop"
        ) && !matches!(sig.output, ReturnType::Default)
        {
            let protected = attrs.iter().any(|a| a.path().is_ident("must_use"));
            self.record(if protected { "checked" } else { "ignored" }, sig, &name);
        }
    }
}
fn testing(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("test")
            || compact(a) == "#[cfg(test)]"
            || compact(a).starts_with("#[tokio::test")
    })
}
// Keep macro sites separate so changes in coverage do not hide regressions.
// Parse only comma-separated Rust expressions, never expand arbitrary macros.
struct MacroIndices<'a>(&'a Inventory<'a>);
impl<'ast> Visit<'ast> for MacroIndices<'_> {
    fn visit_expr_index(&mut self, e: &'ast ExprIndex) {
        self.0.record("macro_index", e, "subscript");
        visit::visit_expr_index(self, e);
    }
    fn visit_macro(&mut self, m: &'ast Macro) {
        if let Ok(args) =
            m.parse_body_with(punctuated::Punctuated::<Expr, Token![,]>::parse_terminated)
        {
            for arg in &args {
                self.visit_expr(arg);
            }
        }
    }
}

// Nested test modules still have placement constraints. Do not apply production
// expression checks to their bodies.
struct TestModules<'a>(&'a Inventory<'a>);
impl<'ast> Visit<'ast> for TestModules<'_> {
    fn visit_item_mod(&mut self, module: &'ast ItemMod) {
        if module.content.is_none() {
            self.0.record("nested_external_test", module, &module.ident.to_string());
        } else {
            visit::visit_item_mod(self, module);
        }
    }
}
impl<'ast> Visit<'ast> for Inventory<'_> {
    fn visit_path(&mut self, path: &'ast Path) {
        let mut segments = path.segments.iter();
        if segments.next().is_some_and(|s| s.ident == "crate") {
            if let Some(name) = segments.next() {
                self.record("edge", path, &name.ident.to_string());
            }
        }
        visit::visit_path(self, path);
    }
    fn visit_item_mod(&mut self, m: &'ast ItemMod) {
        if testing(&m.attrs) {
            self.record(
                if m.content.is_some() { "inline_test" } else { "external_test" },
                m,
                &m.ident.to_string(),
            );
            if m.content.is_some() {
                visit::visit_item_mod(&mut TestModules(self), m);
            }
        } else {
            visit::visit_item_mod(self, m);
        }
    }
    fn visit_macro(&mut self, m: &'ast Macro) {
        if let Some(name) = m.path.segments.last() {
            if matches!(name.ident.to_string().as_str(), "println" | "eprintln" | "dbg") {
                self.record("console", m, &name.ident.to_string());
            }
        }
        MacroIndices(self).visit_macro(m);
    }
    fn visit_type_trait_object(&mut self, t: &'ast TypeTraitObject) {
        self.record("dispatch", t, &compact(t));
        visit::visit_type_trait_object(self, t);
    }
    fn visit_expr_index(&mut self, e: &'ast ExprIndex) {
        self.record("index", e, "subscript");
        visit::visit_expr_index(self, e);
    }
    fn visit_signature(&mut self, sig: &'ast Signature) {
        for arg in &sig.inputs {
            if let FnArg::Typed(a) = arg {
                if matches!(
                    compact(&a.ty).as_str(),
                    "String" | "std::string::String" | "&String" | "alloc::string::String"
                ) {
                    self.record("string_input", a, &format!("{} {}", sig.ident, compact(a)));
                }
            }
        }
        visit::visit_signature(self, sig);
    }
    fn visit_field(&mut self, field: &'ast Field) {
        if let Some(name) = &field.ident {
            if matches!(
                name.to_string().as_str(),
                "name" | "file_name" | "filename" | "raw_name" | "basename"
            ) && matches!(
                compact(&field.ty).as_str(),
                "String" | "std::string::String" | "Option<String>"
            ) {
                self.record("string_name", field, &name.to_string());
            }
        }
        visit::visit_field(self, field);
    }
    fn visit_item_struct(&mut self, s: &'ast ItemStruct) {
        let name = s.ident.to_string();
        if matches!(s.vis, Visibility::Public(_))
            && [
                "Options",
                "Config",
                "Policy",
                "Settings",
                "Limits",
                "QtProfile",
                "SearchPaths",
                "StoragePaths",
                "NameSort",
                "EntrySort",
                "BatchRenameSpec",
                "Numbering",
                "ViewState",
            ]
            .iter()
            .any(|suffix| name.ends_with(suffix))
            && !s.attrs.iter().any(|a| a.path().is_ident("non_exhaustive"))
        {
            self.record("config", s, &name);
        }
        visit::visit_item_struct(self, s);
    }

    fn visit_item_fn(&mut self, f: &'ast ItemFn) {
        if f.attrs.iter().any(|a| a.path().segments.last().is_some_and(|s| s.ident == "test")) {
            self.record("loose_test", f, &f.sig.ident.to_string());
            return;
        }
        self.result(&f.sig, &f.attrs);
        if testing(&f.attrs) {
            return;
        }

        if matches!(f.vis, Visibility::Public(_)) {
            self.signature(&f.sig);
        }
        visit::visit_item_fn(self, f);
    }
    fn visit_impl_item_fn(&mut self, f: &'ast ImplItemFn) {
        self.result(&f.sig, &f.attrs);
        if testing(&f.attrs) {
            return;
        }

        if matches!(f.vis, Visibility::Public(_)) {
            self.signature(&f.sig);
        }
        visit::visit_impl_item_fn(self, f);
    }
    fn visit_trait_item_fn(&mut self, f: &'ast TraitItemFn) {
        self.result(&f.sig, &f.attrs);
        if testing(&f.attrs) {
            return;
        }

        self.signature(&f.sig);
        visit::visit_trait_item_fn(self, f);
    }
    fn visit_item_enum(&mut self, e: &'ast ItemEnum) {
        if matches!(e.vis, Visibility::Public(_))
            && !e.attrs.iter().any(|a| a.path().is_ident("non_exhaustive"))
        {
            self.record("closed", e, &e.ident.to_string());
        }
        visit::visit_item_enum(self, e);
    }
    fn visit_type_path(&mut self, t: &'ast TypePath) {
        if t.path.segments.last().is_some_and(|s| s.ident == "Arc")
            && compact(t).replace("std::sync::", "").contains("Arc<Mutex<")
        {
            self.record("mutex", t, &compact(t));
        }
        visit::visit_type_path(self, t);
    }
    fn visit_expr(&mut self, e: &'ast Expr) {
        let repeated = usize::from(matches!(
            e,
            Expr::ForLoop(_) | Expr::While(_) | Expr::Loop(_) | Expr::Closure(_)
        ));
        self.1 += repeated;
        visit::visit_expr(self, e);
        self.1 -= repeated;
    }
    fn visit_expr_call(&mut self, e: &'ast ExprCall) {
        if let Expr::Path(p) = &*e.func {
            if self.1 > 0 && compact(p).ends_with("::clone") {
                self.record("repeat_clone", e, &compact(e));
            }
            if compact(p).ends_with("Arc::new")
                && e.args
                    .first()
                    .is_some_and(|a| compact(a).replace("std::sync::", "").starts_with("Mutex::"))
            {
                self.record("construct", e, "ArcMutex");
            }
        }
        visit::visit_expr_call(self, e);
    }
    fn visit_expr_method_call(&mut self, e: &'ast ExprMethodCall) {
        if self.1 > 0 && (e.method == "clone" || e.method == "cloned") {
            self.record("repeat_clone", e, &compact(e));
        }
        if e.method == "block_on" {
            self.record("blocking", e, &compact(&e.receiver));
        }
        visit::visit_expr_method_call(self, e);
    }
}
fn main() {
    for name in env::args().skip(1) {
        let source = fs::read_to_string(&name).unwrap();
        let file = syn::parse_file(&source).unwrap_or_else(|e| panic!("{name}: {e}"));
        Inventory(&name, 0).visit_file(&file);
    }
}
