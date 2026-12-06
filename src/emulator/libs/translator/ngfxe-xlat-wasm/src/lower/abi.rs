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
    m.section(&imports);
    let mut funcs = FunctionSection::new();
    for _ in bodies {
        funcs.function(T_BLOCK);
    }
    m.section(&funcs);
    let mut exports = ExportSection::new();
    for i in 0..bodies.len() as u32 {
        exports.export(&export_name(i), ExportKind::Func, IMPORTED + i);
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
            fs.append(IMPORTED + i as u32, f);
        }
        n.functions(&fs);
        m.section(&n);
    }
    m.finish()
}
