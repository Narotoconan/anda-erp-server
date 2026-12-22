//! 检查生产源码中的 Entity 访问和 CLI 特权入口引用约定。

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

use syn::{ext::IdentExt, visit::Visit, Expr, Item, ItemImpl, ItemUse, UseTree, Visibility};

const CLI_ENTRY: &str = "create_user_from_cli";
const USERS_MODULE: &str = "modules/users/mod.rs";
const USERS_SERVICE: &str = "modules/users/service.rs";
const USER_CREATE_TASK: &str = "tasks/user_create.rs";
const USER_REPOSITORY: &str = "modules/users/repository.rs";
const USER_MODEL: &str = "models/users.rs";
const BRAND_REPOSITORY: &str = "modules/brands/repository.rs";
const BRAND_MODEL: &str = "models/brands.rs";
const CUSTOMER_REPOSITORY: &str = "modules/customers/repository.rs";
const CUSTOMER_MODEL: &str = "models/customers.rs";
const GOODS_REPOSITORY: &str = "modules/goods/repository.rs";
const GOODS_QUERIES: &str = "modules/goods/queries.rs";
const GOODS_MODEL: &str = "models/goods.rs";
const GOODS_CATEGORY_REPOSITORY: &str = "modules/goods_categories/repository.rs";
const GOODS_CATEGORY_MODEL: &str = "models/goods_categories.rs";
const INVENTORY_REPOSITORY: &str = "modules/inventory/repository.rs";
const PURCHASE_REPOSITORY: &str = "modules/purchases/repository.rs";
const SKU_REPOSITORY: &str = "modules/skus/repository.rs";
const SKU_QUERIES: &str = "modules/skus/queries.rs";
const SKU_MODEL: &str = "models/skus.rs";
const SUPPLIER_REPOSITORY: &str = "modules/suppliers/repository.rs";
const SUPPLIER_MODEL: &str = "models/suppliers.rs";
const APP: &str = "app.rs";

#[test]
fn production_source_respects_entity_and_cli_boundaries() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&root, &mut files);
    let mut violations = Vec::new();
    for path in files {
        let name = path
            .strip_prefix(&root)
            .unwrap()
            .to_str()
            .unwrap()
            .replace('\\', "/");
        if name.starts_with("models/_entities/") {
            continue;
        }
        let source = fs::read_to_string(&path).unwrap();
        violations.extend(check(&name, &source));
    }
    violations.sort();
    assert!(violations.is_empty(), "{}", violations.join("\n"));
}

fn rust_files(directory: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(directory).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if entry.file_type().unwrap().is_dir() {
            rust_files(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

fn check(file: &str, source: &str) -> Vec<String> {
    let syntax = syn::parse_file(source).unwrap_or_else(|error| panic!("{file}: {error}"));
    let mut imports = Imports::default();
    imports.visit_file(&syntax);
    let mut checker = Checker {
        file,
        imports,
        violations: Vec::new(),
        context: Context::Other,
    };
    checker.visit_file(&syntax);
    checker.violations
}

fn production(item: &Item) -> bool {
    match item {
        Item::Mod(module) => !module.attrs.iter().any(|attribute| {
            attribute.path().is_ident("cfg")
                && attribute
                    .parse_args::<syn::Ident>()
                    .is_ok_and(|predicate| predicate == "test")
        }),
        _ => true,
    }
}

type SourcePath = Vec<String>;

struct Import {
    path: SourcePath,
    alias: Option<String>,
}

// 将分组导入展开为具体路径，并统一原始标识符与普通标识符的写法。
fn use_paths(tree: &UseTree, mut prefix: SourcePath, paths: &mut Vec<Import>) {
    match tree {
        UseTree::Path(branch) => {
            prefix.push(branch.ident.unraw().to_string());
            use_paths(&branch.tree, prefix, paths);
        }
        UseTree::Group(group) => {
            for branch in &group.items {
                use_paths(branch, prefix.clone(), paths);
            }
        }
        UseTree::Name(name) => {
            if name.ident != "self" {
                prefix.push(name.ident.unraw().to_string());
            }
            let alias = prefix.last().cloned();
            paths.push(Import {
                path: prefix,
                alias,
            });
        }
        UseTree::Rename(rename) => {
            if rename.ident != "self" {
                prefix.push(rename.ident.unraw().to_string());
            }
            paths.push(Import {
                path: prefix,
                alias: Some(rename.rename.unraw().to_string()),
            });
        }
        UseTree::Glob(_) => {
            prefix.push("*".to_owned());
            paths.push(Import {
                path: prefix,
                alias: None,
            });
        }
    }
}

fn segments(path: &syn::Path) -> SourcePath {
    path.segments
        .iter()
        .map(|segment| segment.ident.unraw().to_string())
        .collect()
}

#[derive(Default)]
struct Imports(HashMap<String, Vec<SourcePath>>);

impl<'ast> Visit<'ast> for Imports {
    fn visit_item(&mut self, item: &'ast Item) {
        if production(item) {
            syn::visit::visit_item(self, item);
        }
    }

    fn visit_item_use(&mut self, item: &'ast ItemUse) {
        let mut paths = Vec::new();
        use_paths(&item.tree, Vec::new(), &mut paths);
        for Import { path, alias } in paths {
            if let Some(alias) = alias {
                self.0.entry(alias).or_default().push(path);
            }
        }
    }
}

impl Imports {
    fn candidates(&self, path: &[String]) -> Vec<SourcePath> {
        let mut paths = vec![path.to_vec()];
        self.resolve(path, &mut Vec::new(), &mut paths);
        paths
    }

    fn resolve<'a>(
        &'a self,
        path: &[String],
        chain: &mut Vec<&'a str>,
        paths: &mut Vec<SourcePath>,
    ) {
        let path = if path.first().is_some_and(|part| part == "self") {
            &path[1..]
        } else {
            path
        };
        let Some((head, rest)) = path.split_first() else {
            return;
        };
        let Some((alias, imports)) = self.0.get_key_value(head) else {
            return;
        };
        if chain.contains(&alias.as_str()) {
            return;
        }
        chain.push(alias);
        // 同一文件的不同作用域可能复用别名，检查每个可能对应的路径。
        for import in imports {
            let resolved = [import.as_slice(), rest].concat();
            if !paths.contains(&resolved) {
                paths.push(resolved.clone());
                self.resolve(&resolved, chain, paths);
            }
        }
        chain.pop();
    }
}

struct Checker<'a> {
    file: &'a str,
    imports: Imports,
    violations: Vec<String>,
    context: Context,
}

// 例外只在指定的 Loco 钩子或注册任务的方法体内生效。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Context {
    Other,
    AppHooks,
    Seed,
    Truncate,
    RegisterTasks,
    UserCreateTask,
    UserCreateRun,
}

impl Checker<'_> {
    fn reject(&mut self, rule: &str, path: &[String]) {
        self.violations
            .push(format!("{}: {rule} ({})", self.file, path.join("::")));
    }

    fn entity(&mut self, path: &[String], exported: bool) {
        let Some(index) = path.iter().position(|part| part == "_entities") else {
            if self.glob_module(path).as_deref() == Some(&["models"]) {
                self.reject("import generated entities by concrete path", path);
            }
            return;
        };
        let tail = &path[index + 1..];
        let owner = match tail {
            [table, name, ..]
                if matches!(
                    table.as_str(),
                    "users"
                        | "brands"
                        | "customers"
                        | "goods"
                        | "goods_categories"
                        | "inventory_balances"
                        | "inventory_movements"
                        | "skus"
                        | "suppliers"
                        | "purchases"
                        | "purchase_orders"
                        | "purchase_lines"
                        | "purchase_supplier_reviews"
                        | "supplier_skus"
                ) && matches!(name.as_str(), "Entity" | "ActiveModel" | "Model" | "Column") =>
            {
                Some(table.as_str())
            }
            [module, name, ..] if module == "sea_orm_active_enums" => match name.as_str() {
                "UserRole" | "UserStatus" => Some("users"),
                "BrandStatus" => Some("brands"),
                "CustomerType" | "CustomerStatus" => Some("customers"),
                "GoodsStatus" => Some("goods"),
                "GoodsCategoryNodeType" | "GoodsCategoryStatus" => Some("goods_categories"),
                "SkuStatus" => Some("skus"),
                "SupplierSource" | "SupplierStatus" => Some("suppliers"),
                _ => None,
            },
            _ => None,
        };
        if exported {
            self.reject("generated entities may not be re-exported", path);
        } else if let Some(owner) = owner.filter(|_| !tail.iter().any(|part| part == "*")) {
            let module = tail[0].as_str();
            let name = tail[1].as_str();
            let allowed = match (self.file, owner) {
                (USER_REPOSITORY, "users")
                | (BRAND_REPOSITORY, "brands")
                | (CUSTOMER_REPOSITORY, "customers")
                | (GOODS_REPOSITORY, "goods")
                | (GOODS_CATEGORY_REPOSITORY, "goods_categories")
                | (INVENTORY_REPOSITORY, "inventory_balances" | "inventory_movements")
                | (SKU_REPOSITORY, "skus")
                | (SUPPLIER_REPOSITORY, "suppliers" | "supplier_skus")
                | (
                    PURCHASE_REPOSITORY,
                    "purchases"
                    | "purchase_orders"
                    | "purchase_lines"
                    | "purchase_supplier_reviews",
                ) => true,
                (USER_MODEL, "users")
                | (BRAND_MODEL, "brands")
                | (CUSTOMER_MODEL, "customers")
                | (GOODS_MODEL, "goods")
                | (GOODS_CATEGORY_MODEL, "goods_categories")
                | (SKU_MODEL, "skus")
                | (SUPPLIER_MODEL, "suppliers") => {
                    module == owner && matches!(name, "ActiveModel" | "Model")
                }
                (GOODS_QUERIES, "goods" | "brands" | "goods_categories") => {
                    matches!(
                        name,
                        "Entity" | "Column" | "GoodsStatus" | "BrandStatus" | "GoodsCategoryStatus"
                    )
                }
                (SKU_QUERIES, "skus" | "goods" | "brands" | "goods_categories") => {
                    matches!(name, "Entity" | "Column" | "SkuStatus" | "GoodsStatus")
                }
                (APP, _) => {
                    module == owner
                        && ((self.context == Context::Truncate && name == "Entity")
                            || (owner == "users"
                                && self.context == Context::Seed
                                && name == "ActiveModel"))
                }
                _ => false,
            };
            if !allowed {
                self.reject("entity access is limited to its owning repository, model and registered app hooks", path);
            }
        } else {
            self.reject(
                "import generated entities by concrete path without the prelude",
                path,
            );
        }
    }

    fn cli(&mut self, path: &[String], allowed: bool) {
        let contains_entry = path.iter().any(|part| part == CLI_ENTRY);
        let globs_entry = matches!(
            self.glob_module(path).as_deref(),
            Some(["modules", "users"] | ["modules", "users", "service"])
        );
        if (contains_entry || globs_entry) && !allowed {
            self.reject(
                "CLI creation is restricted to UserCreate::run and its explicit export",
                path,
            );
        }
        let references_task = path
            .windows(2)
            .any(|part| part == ["user_create", "UserCreate"])
            || self.glob_module(path).as_deref() == Some(&["tasks", "user_create"]);
        if references_task
            && self.file != USER_CREATE_TASK
            && self.context != Context::RegisterTasks
        {
            self.reject(
                "the privileged task type is reserved for Loco task registration",
                path,
            );
        }
    }

    fn glob_module<'a>(&'a self, path: &'a [String]) -> Option<Vec<&'a str>> {
        let (glob, module) = path.split_last()?;
        if glob != "*" {
            return None;
        }
        let mut module = module.iter().map(String::as_str).peekable();
        if module.next_if_eq(&"crate").is_some() {
            return Some(module.collect());
        }
        let stem = self.file.trim_end_matches(".rs");
        let mut current = if stem == "lib" {
            Vec::new()
        } else {
            stem.split('/').filter(|part| *part != "mod").collect()
        };
        module.next_if_eq(&"self");
        while module.next_if_eq(&"super").is_some() {
            current.pop();
        }
        current.extend(module);
        Some(current)
    }
}

impl<'ast> Visit<'ast> for Checker<'_> {
    fn visit_item(&mut self, item: &'ast Item) {
        if production(item) {
            syn::visit::visit_item(self, item);
        }
    }

    fn visit_item_use(&mut self, item: &'ast ItemUse) {
        let mut paths = Vec::new();
        use_paths(&item.tree, Vec::new(), &mut paths);
        for Import { path, alias } in paths {
            let exported = !matches!(item.vis, Visibility::Inherited);
            let cli_export = self.file == USERS_MODULE
                && matches!(&item.vis, Visibility::Restricted(visibility) if visibility.path.is_ident("crate"))
                && alias.as_deref() == Some(CLI_ENTRY)
                && path == ["service", CLI_ENTRY];
            for candidate in self.imports.candidates(&path) {
                self.entity(&candidate, exported);
                self.cli(&candidate, cli_export);
            }
        }
    }

    fn visit_path(&mut self, path: &'ast syn::Path) {
        for candidate in self.imports.candidates(&segments(path)) {
            self.entity(&candidate, false);
            self.cli(&candidate, false);
        }
        syn::visit::visit_path(self, path);
    }

    fn visit_item_impl(&mut self, item: &'ast ItemImpl) {
        let self_type = match item.self_ty.as_ref() {
            syn::Type::Path(ty) => ty.path.segments.last(),
            _ => None,
        }
        .map(|segment| segment.ident.unraw().to_string());
        let trait_name = item
            .trait_
            .as_ref()
            .and_then(|(_, path, _)| path.segments.last())
            .map(|segment| segment.ident.unraw().to_string());
        let context = match (self.file, self_type.as_deref(), trait_name.as_deref()) {
            (APP, Some("App"), Some("Hooks")) => Context::AppHooks,
            (USER_CREATE_TASK, Some("UserCreate"), Some("Task")) => Context::UserCreateTask,
            _ => Context::Other,
        };
        let previous = std::mem::replace(&mut self.context, context);
        syn::visit::visit_item_impl(self, item);
        self.context = previous;
    }

    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        let context = match (self.context, item.sig.ident.unraw().to_string().as_str()) {
            (Context::AppHooks, "seed") => Context::Seed,
            (Context::AppHooks, "truncate") => Context::Truncate,
            (Context::AppHooks, "register_tasks") => Context::RegisterTasks,
            (Context::UserCreateTask, "run") => Context::UserCreateRun,
            _ => Context::Other,
        };
        let previous = std::mem::replace(&mut self.context, context);
        syn::visit::visit_impl_item_fn(self, item);
        self.context = previous;
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if item.sig.ident.unraw() == CLI_ENTRY && self.file != USERS_SERVICE {
            self.reject(
                "define the CLI entry in the users service",
                &[CLI_ENTRY.to_owned()],
            );
        }
        let previous = std::mem::replace(&mut self.context, Context::Other);
        syn::visit::visit_item_fn(self, item);
        self.context = previous;
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if self.context == Context::UserCreateRun
            && matches!(call.func.as_ref(), Expr::Path(path) if path.qself.is_none()
                && self.imports.candidates(&segments(&path.path)).iter()
                    .any(|path| path == &["crate", "modules", "users", CLI_ENTRY]))
        {
            for argument in &call.args {
                self.visit_expr(argument);
            }
        } else {
            syn::visit::visit_expr_call(self, call);
        }
    }
}

#[test]
fn detects_direct_grouped_aliased_and_reexported_boundary_crossings() {
    for (file, source) in [
        ("controllers/users.rs", "fn read() { crate::models::_entities::users::Entity::find(); }"),
        ("controllers/users.rs", "use crate::models::r#_entities::users::Entity;"),
        ("modules/stock/repository.rs", "use crate::{models::{_entities::{users::{Entity as Accounts}}}};"),
        (USER_REPOSITORY, "use crate::models::_entities::prelude::Users;"),
        (USER_REPOSITORY, "use crate::models::_entities::users::*;"),
        (USER_REPOSITORY, "use crate::models::_entities::users::Entity as Accounts; pub(crate) use Accounts as Alias;"),
        (USER_REPOSITORY, "use crate::models::_entities::brands::Entity;"),
        (BRAND_REPOSITORY, "use crate::models::_entities::suppliers::Entity;"),
        (PURCHASE_REPOSITORY, "use crate::models::_entities::supplier_skus::ActiveModel;"),
        ("controllers/inventory.rs", "use crate::models::_entities::inventory_balances::Entity;"),
        (SUPPLIER_REPOSITORY, "use crate::models::_entities::purchase_lines::Model;"),
        ("controllers/goods_categories.rs", "use crate::models::_entities::goods_categories::Entity;"),
        ("controllers/customers.rs", "use crate::models::_entities::customers::Entity;"),
        (SUPPLIER_REPOSITORY, "use crate::models::_entities::sea_orm_active_enums::CustomerType;"),
        (GOODS_CATEGORY_REPOSITORY, "use crate::models::_entities::sea_orm_active_enums::SupplierStatus;"),
        (GOODS_REPOSITORY, "use crate::models::_entities::skus::Entity;"),
        (SKU_QUERIES, "use crate::models::_entities::goods::ActiveModel;"),
        (BRAND_REPOSITORY, "use crate::models::_entities::sea_orm_active_enums::UserStatus;"),
        (APP, "impl Hooks for App { fn routes() { crate::models::_entities::users::Entity::find(); } }"),
        ("controllers/users.rs", "use crate::{modules::users::{create_user_from_cli as bypass}};"),
        ("controllers/users.rs", "fn forward() { crate::modules::users::r#create_user_from_cli(); }"),
        ("tasks/another.rs", "fn forward() { crate::modules::users::create_user_from_cli(); }"),
        ("tasks/another.rs", "use crate::tasks::user_create::UserCreate as Bootstrap; fn forward() { Bootstrap.run(); }"),
        (USER_CREATE_TASK, "fn forward() { crate::modules::users::create_user_from_cli(); }"),
        (USER_CREATE_TASK, "impl Task for UserCreate { fn run() { let f = crate::modules::users::create_user_from_cli; } }"),
        (USERS_MODULE, "pub(crate) use service::create_user_from_cli as bypass;"),
        ("modules/stock/mod.rs", "use crate::modules::users as accounts; pub(crate) use accounts::*;"),
        ("modules/stock/mod.rs", "use super::users::*;"),
    ] {
        assert!(!check(file, source).is_empty(), "{file}: {source}");
    }
    for (file, source) in [
        (USER_REPOSITORY, "use crate::models::{_entities::users::{Entity as Accounts, Model}}; fn read() { Accounts::find(); }"),
        (BRAND_REPOSITORY, "use crate::models::{_entities::{brands::Entity, sea_orm_active_enums::BrandStatus}};"),
        (CUSTOMER_REPOSITORY, "use crate::models::{_entities::{customers::Entity, sea_orm_active_enums::CustomerType}};"),
        (GOODS_CATEGORY_REPOSITORY, "use crate::models::{_entities::{goods_categories::Entity, sea_orm_active_enums::GoodsCategoryStatus}};"),
        (SKU_QUERIES, "use crate::models::_entities::{skus::Entity, goods::Column, sea_orm_active_enums::SkuStatus};"),
        (SUPPLIER_REPOSITORY, "use crate::models::{_entities::{suppliers::Entity, sea_orm_active_enums::SupplierSource}};"),
        (INVENTORY_REPOSITORY, "use crate::models::_entities::{inventory_balances::Entity, inventory_movements::ActiveModel};"),
        (APP, "impl Hooks for App { fn truncate() { use crate::models::_entities::users::Entity; remove(Entity); } }"),
        (APP, "impl Hooks for App { fn seed() { load::<crate::models::_entities::users::ActiveModel>(); } }"),
        (USERS_MODULE, "pub(crate) use service::{create_user_from_cli, list_users};"),
        (USER_CREATE_TASK, "use crate::modules::users::{self, UserError}; impl Task for UserCreate { fn run() { users::create_user_from_cli(db, params); } }"),
        ("modules/stock/mod.rs", "use crate::modules::sales::service::*;"),
    ] {
        assert!(check(file, source).is_empty(), "{file}: {source}");
    }
}
