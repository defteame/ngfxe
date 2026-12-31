// SPDX-License-Identifier: MPL-2.0

//! The module's ABI made: the functions' export names, the module with its imports, types, functions, exports and
//! names.

use super::*;

/// The name block `i` of a module is exported under.
#[must_use]
pub fn export_name(i: u32) -> String {
    alloc::format!("b{i}")
}

/// A module of `bodies` (each [`lower`]'s), block `i` exported as [`export_name`]`(i)`.
#[must_use]
pub fn module(bodies: &[Function]) -> Vec<u8> {
    module_named(bodies, None)
}

/// [`module`] with a name section when `names` gives the module's name and its functions' (a diagnostic: an engine's
/// profiler then names each generated function, where it says `wasm-function[4]` of every module else).
#[must_use]
pub fn module_named(bodies: &[Function], names: Option<(&str, &[String])>) -> Vec<u8> {
    module_of(bodies, names, IMPORTED)
}

/// [`module_named`] for blocks that call the coprocessor ([`super::COPR_FUNC`] imported after the others, so the
/// module's own functions are one place on: its groups lowered with their indices one on).
#[cfg(feature = "copr")]
#[must_use]
pub fn module_copr(bodies: &[Function], names: Option<(&str, &[String])>) -> Vec<u8> {
    module_of(bodies, names, COPR + 1)
}

/// [`module_named`] with the first `optional` optional imports after the others ([`super::optional_imports`]), so the
/// module's own functions are that many places on: its groups lowered with their indices that many on.
#[must_use]
pub fn module_with(bodies: &[Function], names: Option<(&str, &[String])>, optional: u32) -> Vec<u8> {
    module_of(bodies, names, IMPORTED + optional)
}

/// The module that takes a block on into another function: `jump(regs, mem, frame, cb, entry, func)` runs the core's
/// table's function `func` over the same arguments by a tail call (`return_call_indirect`). It alone imports the table
/// ([`TABLE`]), and every module whose links lead into other functions imports it ([`JUMP_FUNC`]). An engine without the
/// instruction refuses it.
#[must_use]
pub fn jumper() -> Vec<u8> {
    let mut m = Module::new();
    let mut types = TypeSection::new();
    types.ty().function([ValType::I32; 5], [ValType::I64]);
    types.ty().function([ValType::I32; 6], [ValType::I64]);
    m.section(&types);
    let mut imports = ImportSection::new();
    imports.import(
        IMPORT_MODULE,
        TABLE,
        EntityType::Table(TableType {
            element_type: RefType::FUNCREF,
            table64: false,
            minimum: 1,
            maximum: None,
            shared: false,
        }),
    );
    m.section(&imports);
    let mut funcs = FunctionSection::new();
    funcs.function(1);
    m.section(&funcs);
    let mut exports = ExportSection::new();
    exports.export(JUMP_FUNC, ExportKind::Func, 0);
    m.section(&exports);
    let mut f = Function::new([]);
    for p in 0..6 {
        f.instruction(&I::LocalGet(p));
    }
    f.instruction(&I::ReturnCallIndirect {
        type_index: T_BLOCK,
        table_index: 0,
    });
    f.instruction(&I::End);
    let mut code = CodeSection::new();
    code.function(&f);
    m.section(&code);
    m.finish()
}

/// The module of `bodies`, its own functions after `imported` imports: [`IMPORTED`], then the optional ones in their
/// order up to that count.
fn module_of(bodies: &[Function], names: Option<(&str, &[String])>, imported: u32) -> Vec<u8> {
    let mut m = Module::new();
    let mut types = TypeSection::new();
    types.ty().function(
        [ValType::I32, ValType::I32, ValType::I32, ValType::I32, ValType::I32],
        [ValType::I64],
    );
    types
        .ty()
        .function([ValType::I32, ValType::I64, ValType::I64], [ValType::I64]);
    types
        .ty()
        .function([ValType::I32, ValType::I64, ValType::I64, ValType::I64], [ValType::I64]);
    types.ty().function([ValType::I32, ValType::I32], []);
    types
        .ty()
        .function([ValType::I32, ValType::I32, ValType::I64, ValType::I64], [ValType::I64]);
    #[cfg(feature = "copr")]
    if imported > COPR {
        types.ty().function(
            [
                ValType::I32,
                ValType::I32,
                ValType::I64,
                ValType::I64,
                ValType::I64,
                ValType::I64,
            ],
            [ValType::I64],
        );
    }
    if imported > WAITS {
        types.ty().function([ValType::I32, ValType::I32], [ValType::I64]);
    }
    if imported > FAR_WRITE {
        types.ty().function(
            [ValType::I32, ValType::I32, ValType::I64, ValType::I64, ValType::I64],
            [ValType::I64],
        );
    }
    if imported > JUMP {
        types.ty().function([ValType::I32; 6], [ValType::I64]);
    }
    m.section(&types);
    let mut imports = ImportSection::new();
    imports.import(
        IMPORT_MODULE,
        "m",
        EntityType::Memory(MemoryType {
            minimum: 1,
            maximum: None,
            memory64: false,
            shared: false,
            page_size_log2: None,
        }),
    );
    for (name, ty) in IMPORTED_FUNCS
        .iter()
        .zip([T_READ, T_WRITE, T_READ, T_LOG, T_FILL, T_FILL])
    {
        imports.import(IMPORT_MODULE, name, EntityType::Function(ty));
    }
    #[cfg(feature = "copr")]
    if imported > COPR {
        imports.import(IMPORT_MODULE, COPR_FUNC, EntityType::Function(T_COPR));
    }
    if imported > FAR_READ2 {
        imports.import(IMPORT_MODULE, FAR_READ2_FUNC, EntityType::Function(T_READ));
    }
    if imported > WAITS {
        imports.import(IMPORT_MODULE, WAITS_FUNC, EntityType::Function(T_WAITS));
    }
    if imported > FAR_WRITE {
        imports.import(IMPORT_MODULE, FAR_WRITE_FUNC, EntityType::Function(T_FAR_WRITE));
    }
    if imported > ASK {
        imports.import(IMPORT_MODULE, ASK_FUNC, EntityType::Function(T_FAR_WRITE));
    }
    if imported > JUMP {
        imports.import(IMPORT_MODULE, JUMP_FUNC, EntityType::Function(T_JUMP));
    }
    m.section(&imports);
    let mut funcs = FunctionSection::new();
    for _ in bodies {
        funcs.function(T_BLOCK);
    }
    m.section(&funcs);
    let mut exports = ExportSection::new();
    for i in 0..bodies.len() as u32 {
        exports.export(&export_name(i), ExportKind::Func, imported + i);
    }
    m.section(&exports);
    let mut code = CodeSection::new();
    for b in bodies {
        code.function(b);
    }
    m.section(&code);
    if let Some((module, funcs)) = names {
        let mut n = NameSection::new();
        n.module(module);
        let mut fs = NameMap::new();
        for (i, f) in funcs.iter().enumerate() {
            fs.append(imported + i as u32, f);
        }
        n.functions(&fs);
        m.section(&n);
    }
    m.finish()
}
