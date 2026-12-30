//! The languages: which words, signs, comments and strings each has, and which files are written in it.

use crate::highlight::Kind;
use std::collections::HashMap;
use std::sync::LazyLock;

/// How a language's lines are read.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Family {
    Code,
    Css,
    Markup,
    Json,
    Yaml,
    /// name = value
    Pairs,
    Shell,
    Markdown,
    Diff,
}

/// Which word of a function's parameter is its name.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Params {
    /// They aren't coloured.
    None,
    First,
    Last,
}

/// What a language is made of.
pub struct Lang {
    pub id: &'static str,
    /// Its name where languages.js has none.
    pub(crate) label: &'static str,
    pub(crate) family: Family,
    pub(crate) red: &'static [&'static str],
    /// Keywords only with another word after them: "type X", but not "type: 1".
    pub(crate) soft: &'static [&'static str],
    /// Constants, and what is built in.
    pub(crate) blue: &'static [&'static str],
    pub(crate) amber: &'static [&'static str],
    pub line: &'static [&'static str],
    pub(crate) block: Option<(&'static str, &'static str)>,
    /// Quote characters; a backtick or a triple quote may span lines.
    pub(crate) quotes: &'static str,
    /// The characters of its operators.
    pub(crate) ops: &'static str,
    /// "->" is one of them.
    pub(crate) arrow: bool,
    /// A function that is called.
    pub(crate) call: Option<Kind>,
    /// A name with a capital.
    pub(crate) capital: Option<Kind>,
    pub(crate) params: Params,
    pub(crate) any_case: bool,
}

impl PartialEq for Lang {
    fn eq(&self, other: &Lang) -> bool {
        self.id == other.id
    }
}

impl Lang {
    /// Its brackets, as Monaco's configuration of the language names them.
    pub fn brackets(&self) -> &'static [u8] {
        match self.id {
            "xml" => b"<>",
            _ if self.family == Family::Markup => b"<>{}()",
            _ => BRACKETS,
        }
    }
}

/// Those of most languages, and of a text of none.
pub const BRACKETS: &[u8] = b"{}[]()";

const OPS: &str = "=+-*/%<>!&|?^~:";
/// A language like C in its comments, strings and operators.
const LIKE_C: Lang = Lang {
    id: "",
    label: "",
    family: Family::Code,
    red: &[],
    soft: &[],
    blue: &["true", "false", "null", "this", "super"],
    amber: &[],
    line: &["//"],
    block: Some(("/*", "*/")),
    quotes: "\"'",
    ops: OPS,
    arrow: false,
    call: Some(Kind::Func),
    capital: None,
    params: Params::None,
    any_case: false,
};
/// One whose comments start with "#".
const HASH: Lang = Lang { line: &["#"], block: None, ..LIKE_C };
/// Strings and comments, no words of its own.
const BARE: Lang = Lang { blue: &[], ops: "", call: None, ..HASH };
const JAVA: Lang = Lang { capital: Some(Kind::Type), params: Params::Last, ..LIKE_C };
const JS: Lang = Lang {
    id: "javascript",
    label: "JavaScript",
    red: &["break", "case", "catch", "class", "const", "constructor", "continue", "debugger", "default", "delete", "do", "else", "export", "extends", "finally", "for", "function", "if", "implements", "import", "in", "instanceof", "let", "new", "return", "switch", "throw", "try", "typeof", "var", "void", "while", "with", "yield"],
    soft: &["async", "await", "abstract", "accessor", "as", "asserts", "declare", "enum", "from", "get", "infer", "interface", "is", "keyof", "module", "namespace", "of", "override", "private", "protected", "public", "readonly", "satisfies", "set", "static", "type"],
    blue: &["true", "false", "null", "undefined", "NaN", "Infinity", "this", "super", "string", "number", "boolean", "any", "unknown", "never", "bigint", "symbol", "Math", "JSON", "String", "Number", "Boolean", "Object", "Array", "Promise", "Map", "Set", "Date", "RegExp", "Error", "Symbol", "WeakMap", "WeakSet", "Function", "Proxy", "Reflect", "ArrayBuffer", "BigInt", "DataView", "Float32Array", "Float64Array", "Int8Array", "Int16Array", "Int32Array", "Intl", "Uint8Array", "Uint16Array", "Uint32Array", "Uint8ClampedArray", "RangeError", "ReferenceError", "SyntaxError", "TypeError", "module", "exports", "require"],
    quotes: "\"'`",
    params: Params::First,
    ..LIKE_C
};
const CSS: Lang = Lang { id: "css", label: "CSS", family: Family::Css, blue: &[], line: &[], ops: "", ..LIKE_C };
const MARKUP: Lang = Lang { id: "html", label: "HTML", family: Family::Markup, line: &[], block: Some(("<!--", "-->")), ..BARE };
const PAIRS: Lang = Lang { family: Family::Pairs, blue: &["true", "false"], ..BARE };

static LANGS: &[Lang] = &[
    JS,
    Lang { id: "typescript", label: "TypeScript", ..JS },
    Lang {
        id: "rust",
        label: "Rust",
        red: &["as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return", "static", "struct", "trait", "type", "unsafe", "use", "where", "while"],
        blue: &["true", "false", "self", "Self", "super"],
        amber: &["u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize", "f32", "f64", "bool", "char", "str"],
        quotes: "\"",
        ops: "=+-*/%<>!&|?^:.",
        arrow: true,
        capital: Some(Kind::Type),
        ..LIKE_C
    },
    Lang {
        id: "python",
        label: "Python",
        red: &["and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif", "else", "except", "finally", "for", "from", "global", "if", "import", "in", "is", "lambda", "nonlocal", "not", "or", "pass", "raise", "return", "try", "while", "with", "yield"],
        soft: &["match", "case"],
        blue: &["True", "False", "None", "self", "cls", "int", "str", "float", "bool", "list", "dict", "set", "tuple", "bytes", "object", "type", "len", "print", "range", "sum", "min", "max", "abs", "round", "sorted", "reversed", "enumerate", "zip", "map", "filter", "any", "all", "open", "input", "isinstance", "issubclass", "hasattr", "getattr", "setattr", "super", "repr", "hash", "id", "iter", "next", "format", "Exception", "ValueError", "TypeError", "KeyError", "IndexError", "RuntimeError", "OSError", "StopIteration", "AttributeError", "ImportError", "NotImplementedError", "__name__", "__init__", "__file__", "property", "staticmethod", "classmethod"],
        amber: &["file"],
        ops: "=+-*/%<>!&|^~",
        call: None,
        ..HASH
    },
    Lang {
        id: "go",
        label: "Go",
        red: &["break", "case", "chan", "const", "continue", "default", "defer", "else", "fallthrough", "for", "func", "go", "goto", "if", "import", "interface", "map", "package", "range", "return", "select", "struct", "switch", "type", "var", "int", "int8", "int16", "int32", "int64", "uint", "uint8", "uint16", "uint32", "uint64", "uintptr", "float32", "float64", "complex64", "complex128", "string", "bool", "byte", "rune", "error", "any"],
        blue: &["true", "false", "nil", "iota"],
        quotes: "\"'`",
        params: Params::First,
        ..LIKE_C
    },
    Lang {
        id: "swift",
        label: "Swift",
        red: &["associatedtype", "class", "deinit", "enum", "extension", "fileprivate", "func", "import", "init", "inout", "internal", "let", "open", "operator", "private", "protocol", "public", "static", "struct", "subscript", "typealias", "var", "break", "case", "continue", "default", "defer", "do", "else", "fallthrough", "for", "guard", "if", "in", "repeat", "return", "switch", "where", "while", "as", "catch", "is", "rethrows", "throw", "throws", "try", "async", "await", "actor", "some", "any", "final", "override", "lazy", "weak", "unowned", "mutating", "nonisolated", "indirect", "convenience", "required"],
        blue: &["true", "false", "nil", "self", "Self", "super", "Int", "Int32", "Int64", "UInt", "UInt8", "UInt32", "UInt64", "Double", "Float", "Bool", "String", "Character", "Substring", "Any", "AnyObject", "Void", "Array", "Dictionary", "Set", "Optional", "Error", "MemoryLayout", "CommandLine"],
        quotes: "\"",
        ops: "=+-*/%<>!&|?^~:.",
        arrow: true,
        call: Some(Kind::Constant),
        ..LIKE_C
    },
    Lang {
        id: "java",
        label: "Java",
        red: &["abstract", "assert", "boolean", "break", "byte", "case", "catch", "char", "class", "const", "continue", "default", "do", "double", "else", "enum", "extends", "final", "finally", "float", "for", "goto", "if", "implements", "import", "instanceof", "int", "interface", "long", "native", "new", "package", "private", "protected", "public", "return", "short", "static", "strictfp", "switch", "synchronized", "throw", "throws", "transient", "try", "void", "volatile", "while", "var"],
        soft: &["record", "sealed", "permits", "yield"],
        ..JAVA
    },
    Lang {
        id: "kotlin",
        label: "Kotlin",
        red: &["abstract", "as", "break", "by", "catch", "class", "companion", "const", "constructor", "continue", "crossinline", "data", "do", "else", "enum", "final", "finally", "for", "fun", "if", "import", "in", "init", "inline", "interface", "internal", "is", "lateinit", "noinline", "object", "open", "operator", "out", "override", "package", "private", "protected", "public", "return", "sealed", "suspend", "throw", "try", "typealias", "val", "var", "vararg", "when", "where", "while"],
        ..JAVA
    },
    Lang {
        id: "scala",
        label: "Scala",
        red: &["abstract", "case", "catch", "class", "def", "do", "else", "enum", "extends", "final", "finally", "for", "given", "if", "implicit", "import", "lazy", "match", "new", "object", "override", "package", "private", "protected", "return", "sealed", "then", "throw", "trait", "try", "type", "using", "val", "var", "while", "with", "yield"],
        ..JAVA
    },
    Lang {
        id: "csharp",
        label: "C#",
        red: &["abstract", "as", "async", "await", "base", "bool", "break", "byte", "case", "catch", "char", "checked", "class", "const", "continue", "decimal", "default", "delegate", "do", "double", "else", "enum", "event", "explicit", "extern", "finally", "fixed", "float", "for", "foreach", "goto", "if", "implicit", "in", "int", "interface", "internal", "is", "lock", "long", "namespace", "new", "object", "operator", "out", "override", "params", "partial", "private", "protected", "public", "readonly", "ref", "return", "sbyte", "sealed", "short", "sizeof", "stackalloc", "static", "string", "struct", "switch", "throw", "try", "typeof", "uint", "ulong", "unchecked", "unsafe", "ushort", "using", "var", "virtual", "void", "volatile", "while", "yield"],
        soft: &["get", "set", "init", "record", "when", "where", "required"],
        ..JAVA
    },
    Lang { id: "c", label: "C", red: C, blue: C_BLUE, params: Params::Last, ..LIKE_C },
    Lang { id: "objc", label: "Objective-C", red: C, blue: C_BLUE, params: Params::Last, ..LIKE_C },
    Lang {
        id: "cpp",
        label: "C++",
        red: &["alignas", "alignof", "auto", "bool", "break", "case", "catch", "char", "class", "co_await", "co_return", "co_yield", "concept", "const", "consteval", "constexpr", "const_cast", "continue", "decltype", "default", "delete", "do", "double", "dynamic_cast", "else", "enum", "explicit", "export", "extern", "final", "float", "for", "friend", "goto", "if", "inline", "int", "long", "mutable", "namespace", "new", "noexcept", "operator", "override", "private", "protected", "public", "register", "reinterpret_cast", "requires", "return", "short", "signed", "sizeof", "static", "static_cast", "struct", "switch", "template", "throw", "try", "typedef", "typename", "union", "unsigned", "using", "virtual", "void", "volatile", "while"],
        blue: &["true", "false", "nullptr", "NULL", "this", "size_t", "int8_t", "int16_t", "int32_t", "int64_t", "uint8_t", "uint16_t", "uint32_t", "uint64_t"],
        params: Params::Last,
        ..LIKE_C
    },
    Lang { id: "shell", label: "Shell Script", family: Family::Shell, quotes: "\"'`", ..HASH },
    Lang {
        id: "ruby",
        label: "Ruby",
        red: &["alias", "and", "begin", "break", "case", "class", "def", "do", "else", "elsif", "end", "ensure", "for", "if", "in", "module", "next", "not", "or", "redo", "rescue", "retry", "return", "then", "undef", "unless", "until", "when", "while", "yield", "require", "require_relative", "include", "extend", "attr_accessor", "attr_reader", "attr_writer", "private", "protected", "public"],
        blue: &["true", "false", "nil", "self", "super", "puts", "print", "p", "raise", "loop", "format", "lambda", "proc"],
        ops: "=+-*/%<>!&",
        ..HASH
    },
    Lang {
        id: "php",
        label: "PHP",
        red: &["abstract", "and", "array", "as", "break", "case", "catch", "class", "clone", "const", "continue", "declare", "default", "do", "else", "elseif", "extends", "final", "finally", "fn", "for", "foreach", "function", "global", "if", "implements", "instanceof", "interface", "match", "namespace", "new", "or", "private", "protected", "public", "readonly", "return", "self", "static", "switch", "throw", "trait", "try", "use", "var", "while", "yield", "int", "float", "string", "bool", "void", "mixed", "callable", "iterable", "object"],
        blue: &["true", "false", "null", "echo", "print", "isset", "empty", "unset", "count", "parent", "require", "require_once", "include", "include_once", "exit", "die", "$this"],
        line: &["//", "#"],
        ops: "=+-*/%<>!&|?.:",
        arrow: true,
        ..LIKE_C
    },
    Lang {
        id: "sql",
        label: "MS SQL",
        red: &["action", "add", "address", "admin", "after", "all", "alter", "always", "and", "array", "as", "asc", "at", "before", "begin", "between", "bigint", "bigserial", "bit", "boolean", "by", "bytea", "cascade", "case", "char", "check", "commit", "constraint", "continue", "create", "cross", "data", "database", "date", "datetime", "day", "decimal", "declare", "default", "delete", "desc", "description", "disable", "distinct", "double", "drop", "else", "enable", "enabled", "end", "endpoint", "event", "execute", "exists", "filter", "first", "float", "following", "for", "force", "foreign", "from", "full", "function", "generated", "get", "go", "grant", "group", "hash", "having", "hidden", "hour", "identity", "if", "image", "in", "index", "inet", "inner", "insert", "int", "integer", "interval", "into", "is", "join", "json", "keep", "key", "language", "last", "left", "length", "level", "like", "limit", "local", "lock_timeout", "login", "loop", "message", "money", "name", "namespace", "no", "not", "now", "null", "nulls", "numeric", "offset", "on", "or", "order", "outer", "output", "over", "owner", "page", "partition", "password", "path", "policy", "primary", "procedure", "profile", "provider", "range", "raw", "real", "references", "replace", "required", "resource", "return", "returns", "right", "role", "rollback", "route", "row", "rows", "schema", "seconds", "secret", "security", "select", "sent", "serial", "set", "size", "skip", "smallint", "snapshot", "sql", "start_date", "state", "status", "stopped", "subject", "table", "target", "text", "then", "time", "timestamp", "timestamptz", "tinyint", "to", "top", "transaction", "trigger", "truncate", "type", "uid", "union", "unique", "update", "url", "use", "using", "value", "values", "varchar", "vector", "version", "view", "week", "when", "where", "while", "windows", "with", "zone"],
        blue: &[],
        line: &["--"],
        ops: "=<>*+",
        call: Some(Kind::Constant),
        any_case: true,
        ..LIKE_C
    },
    Lang { id: "json", label: "JSON", family: Family::Json, blue: &["true", "false", "null"], quotes: "\"", ops: "", call: None, ..LIKE_C },
    Lang { id: "yaml", label: "YAML", family: Family::Yaml, blue: &["true", "false", "null", "yes", "no", "on", "off", "True", "False", "Yes", "No"], ..BARE },
    Lang { id: "toml", label: "TOML", ..PAIRS },
    Lang { id: "ini", label: "Properties", line: &["#", ";"], ..PAIRS },
    Lang { id: "env", label: "Environment Variables", ops: "=", ..PAIRS },
    CSS,
    Lang { id: "scss", label: "SCSS", line: &["//"], ..CSS },
    MARKUP,
    Lang { id: "xml", label: "XML", ..MARKUP },
    Lang { id: "markdown", label: "Markdown", family: Family::Markdown, line: &[], ..BARE },
    Lang { id: "diff", label: "Diff", family: Family::Diff, line: &[], ..BARE },
    Lang { id: "ignore", label: "Ignore", quotes: "", ..BARE },
    Lang { id: "log", label: "Log", line: &[], ..BARE },
    Lang {
        id: "dockerfile",
        label: "Dockerfile",
        red: &["FROM", "AS", "RUN", "CMD", "LABEL", "MAINTAINER", "EXPOSE", "ENV", "ADD", "COPY", "ENTRYPOINT", "VOLUME", "USER", "WORKDIR", "ARG", "ONBUILD", "STOPSIGNAL", "HEALTHCHECK", "SHELL"],
        ..BARE
    },
    Lang { id: "makefile", label: "Makefile", red: &["ifeq", "ifneq", "ifdef", "ifndef", "else", "endif", "include", "define", "endef", "export"], ..BARE },
    Lang {
        id: "powershell",
        label: "PowerShell",
        red: &["begin", "break", "catch", "class", "continue", "do", "else", "elseif", "end", "enum", "exit", "filter", "finally", "for", "foreach", "function", "if", "in", "param", "process", "return", "switch", "throw", "trap", "try", "until", "using", "while", "eq", "ne", "gt", "lt", "ge", "le", "like", "notlike", "match", "notmatch", "contains", "and", "or", "not", "string", "int", "bool", "array", "hashtable"],
        blue: &["$true", "$false", "$null", "$_", "$this", "$args"],
        block: Some(("<#", "#>")),
        ops: "=+|",
        call: None,
        any_case: true,
        ..HASH
    },
    Lang {
        id: "batch",
        label: "Batch",
        red: &["@echo", "call", "cd", "copy", "del", "do", "echo", "else", "endlocal", "errorlevel", "exist", "exit", "for", "goto", "if", "in", "mkdir", "not", "off", "on", "pause", "rmdir", "set", "setlocal", "shift", "start"],
        line: &["::", "rem ", "REM ", "@rem ", "@REM "],
        quotes: "\"",
        ops: "=",
        any_case: true,
        ..BARE
    },
    Lang {
        id: "lua",
        label: "Lua",
        red: &["and", "break", "do", "else", "elseif", "end", "for", "function", "goto", "if", "in", "local", "not", "or", "repeat", "return", "then", "until", "while"],
        blue: &["true", "false", "nil", "self", "ipairs", "pairs", "print", "require", "type", "tostring", "tonumber", "pcall", "error", "assert", "setmetatable", "getmetatable", "select", "next", "string", "table", "math", "io", "os"],
        line: &["--"],
        block: Some(("--[[", "]]")),
        ops: "=+-*/%<>.~#",
        call: Some(Kind::Constant),
        ..LIKE_C
    },
    Lang {
        id: "dart",
        label: "Dart",
        red: &["abstract", "as", "assert", "async", "await", "break", "case", "catch", "class", "const", "continue", "covariant", "default", "do", "else", "enum", "export", "extends", "extension", "external", "factory", "final", "finally", "for", "get", "if", "implements", "import", "in", "interface", "is", "late", "library", "mixin", "new", "on", "operator", "part", "required", "return", "sealed", "set", "static", "switch", "sync", "throw", "try", "typedef", "var", "void", "while", "with", "yield"],
        blue: &["true", "false", "null", "this", "super", "int", "double", "num", "bool", "dynamic"],
        capital: Some(Kind::Constant),
        ..LIKE_C
    },
    Lang {
        id: "perl",
        label: "Perl",
        red: &["and", "do", "else", "elsif", "for", "foreach", "if", "last", "my", "next", "no", "not", "or", "our", "package", "redo", "require", "return", "sub", "unless", "until", "use", "while"],
        blue: &["chomp", "close", "defined", "delete", "die", "each", "exists", "join", "keys", "length", "map", "open", "pop", "print", "printf", "push", "ref", "say", "scalar", "shift", "sort", "split", "sprintf", "undef", "unshift", "values", "warn"],
        ops: "=+*/<>!&|?",
        call: None,
        ..HASH
    },
    Lang {
        id: "groovy",
        label: "Groovy",
        red: &["as", "assert", "break", "case", "catch", "class", "const", "continue", "def", "default", "do", "else", "enum", "extends", "final", "finally", "for", "if", "implements", "import", "in", "instanceof", "interface", "new", "package", "private", "protected", "public", "return", "static", "switch", "throw", "throws", "try", "void", "while", "int", "boolean", "long", "double"],
        ..JAVA
    },
    Lang { id: "r", label: "R", red: &["break", "else", "for", "function", "if", "in", "next", "repeat", "return", "while"], blue: &["TRUE", "FALSE", "NULL", "NA", "Inf", "NaN"], call: Some(Kind::Constant), ops: "=+-*/<>!&|~", arrow: true, ..HASH },
    Lang {
        id: "julia",
        label: "Julia",
        red: &["abstract", "baremodule", "begin", "break", "catch", "const", "continue", "do", "else", "elseif", "end", "export", "finally", "for", "function", "global", "if", "import", "in", "let", "local", "macro", "module", "mutable", "quote", "return", "struct", "try", "type", "using", "where", "while"],
        blue: &["true", "false", "nothing", "missing"],
        block: Some(("#=", "=#")),
        ..HASH
    },
    Lang { id: "clojure", label: "Clojure", red: &["def", "defn", "defn-", "defmacro", "fn", "let", "if", "when", "cond", "do", "loop", "recur", "ns", "require"], blue: &["true", "false", "nil"], line: &[";"], quotes: "\"", ops: "", call: None, ..HASH },
    Lang {
        id: "vb",
        label: "Visual Basic",
        red: &["and", "as", "boolean", "byref", "byval", "call", "case", "class", "const", "dim", "do", "double", "each", "else", "elseif", "end", "exit", "for", "function", "if", "imports", "in", "integer", "is", "long", "loop", "module", "namespace", "new", "next", "not", "on", "or", "private", "property", "public", "redim", "return", "select", "set", "string", "sub", "then", "to", "until", "wend", "while", "with"],
        blue: &["true", "false", "nothing", "null", "empty", "me"],
        line: &["'"],
        block: None,
        quotes: "\"",
        any_case: true,
        ..LIKE_C
    },
    Lang {
        id: "coffeescript",
        label: "CoffeeScript",
        red: &["and", "break", "by", "case", "catch", "class", "continue", "delete", "do", "else", "export", "extends", "finally", "for", "if", "import", "in", "instanceof", "is", "isnt", "loop", "new", "not", "of", "or", "return", "switch", "then", "throw", "try", "typeof", "unless", "until", "when", "while", "yield"],
        blue: &["true", "false", "null", "undefined", "this", "yes", "no", "on", "off"],
        block: Some(("###", "###")),
        ..HASH
    },
    Lang {
        id: "fsharp",
        label: "F#",
        red: &["abstract", "and", "as", "begin", "class", "do", "done", "downto", "elif", "else", "end", "exception", "for", "fun", "function", "if", "in", "inherit", "inline", "interface", "lazy", "let", "match", "member", "module", "mutable", "namespace", "new", "of", "open", "or", "override", "private", "public", "rec", "return", "static", "struct", "then", "to", "try", "type", "use", "val", "when", "while", "with", "yield"],
        block: Some(("(*", "*)")),
        quotes: "\"",
        ..LIKE_C
    },
    Lang { id: "hlsl", label: "HLSL", red: C, blue: C_BLUE, ..LIKE_C },
    Lang { id: "prisma", label: "Prisma", red: &["model", "enum", "datasource", "generator", "type"], blue: &["Int", "String", "Boolean", "DateTime", "Float", "Json", "Bytes", "BigInt", "Decimal"], ops: "?", ..LIKE_C },
    Lang { id: "latex", label: "LaTeX", line: &["%"], quotes: "", ..BARE },
];

const C: &[&str] = &["auto", "break", "case", "char", "const", "continue", "default", "do", "double", "else", "enum", "extern", "float", "for", "goto", "if", "inline", "int", "long", "register", "return", "short", "signed", "sizeof", "static", "struct", "switch", "typedef", "union", "unsigned", "void", "volatile", "while", "bool", "id", "BOOL", "size_t", "int8_t", "int16_t", "int32_t", "int64_t", "uint8_t", "uint16_t", "uint32_t", "uint64_t"];
/// The functions SQL's grammar knows; any other name before a bracket is a name.
pub(crate) const SQL_CALLS: &[&str] = &["avg", "count", "group", "max", "min", "sum", "lag", "lead", "first_value", "last_value", "cast", "convert", "parse", "day", "month", "year", "coalesce", "nullif", "json", "json_object", "json_array", "greatest", "least", "abs", "exp", "floor", "log", "pi", "power", "rand", "round", "sign", "sqrt", "rank", "dense_rank", "ntile", "row_number", "generate_series", "ascii", "char", "concat", "format", "left", "lower", "ltrim", "replace", "reverse", "right", "rtrim", "space", "string_agg", "substring", "translate", "trim", "upper", "user_name", "session_user", "current_user"];

const C_BLUE: &[&str] = &["true", "false", "NULL", "nil", "YES", "NO", "self", "super"];

/// What the original knows of files: the grammar of an ending and of a name, and the grammars' names for the user.
struct Known {
    ext: HashMap<String, String>,
    names: HashMap<String, String>,
    labels: HashMap<String, String>,
}

static KNOWN: LazyLock<Known> = LazyLock::new(|| {
    let js = include_str!("../../../../mac/Resources/web/tm/languages.js");
    let table = js.split_once("= ").and_then(|(_, t)| serde_json::from_str::<serde_json::Value>(t.trim_end().trim_end_matches(';')).ok()).unwrap_or_else(|| {
        tracing::error!("the languages' table can't be read");
        serde_json::Value::Null
    });
    let map = |key: &str| table[key].as_object().map(|m| m.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect()).unwrap_or_default();
    Known { ext: map("ext"), names: map("names"), labels: map("labels") }
});

/// A file's grammar: its whole name, then its longest ending (VS Code's way).
fn scope_of(name: &str) -> Option<&'static str> {
    if let Some(s) = KNOWN.names.get(name) {
        return Some(s);
    }
    name.match_indices('.').find_map(|(i, _)| KNOWN.ext.get(&name[i..])).map(String::as_str)
}

pub(crate) fn lang(id: &str) -> Option<&'static Lang> {
    LANGS.iter().find(|l| l.id == id)
}

pub fn language_of(path: &str) -> Option<&'static Lang> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_lowercase();
    let id = match scope_of(&name) {
        Some(scope) => match scope {
            "source.js" | "source.js.jsx" => "javascript",
            "source.ts" | "source.tsx" => "typescript",
            "source.cs" => "csharp",
            "source.css.scss" | "source.css.less" => "scss",
            "source.json.comments" => "json",
            "source.json.lines" => return None,
            "source.batchfile" => "batch",
            "source.coffee" => "coffeescript",
            "source.asp.vb.net" => "vb",
            "source.shaderlab" => "hlsl",
            "source.perl.6" => "perl",
            "text.html.markdown" => "markdown",
            "text.html.derivative" | "text.html.handlebars" => "html",
            "text.xml.xsl" => "xml",
            "text.tex" | "text.tex.latex" | "text.bibtex" => "latex",
            "text.git-commit" | "text.git-rebase" => "ignore",
            _ => scope.rsplit('.').next().unwrap_or(scope),
        },
        // Files the original has no grammar for.
        None => match name.rsplit_once('.').map(|(_, e)| e)? {
            "toml" => "toml",
            "h" => "c",
            "cc" | "cpp" | "cxx" | "hpp" | "hh" | "mm" => "cpp",
            "kt" | "kts" => "kotlin",
            "scala" => "scala",
            "vue" | "svelte" | "astro" => "html",
            "command" => "shell",
            "json5" => "json",
            "mdx" => "markdown",
            "plist" | "entitlements" => "xml",
            _ if name == "cargo.lock" => "toml",
            _ => return None,
        },
    };
    lang(id)
}

/// The language a file is typed in: none where the original has no grammar, it takes such a file for plain text.
pub(crate) fn typed_as(path: &str) -> Option<&'static Lang> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_lowercase();
    scope_of(&name).and_then(|_| language_of(path))
}

/// The language a code block's fence names.
pub fn by_name(name: &str) -> Option<&'static Lang> {
    let name = name.to_lowercase();
    lang(&name).or_else(|| LANGS.iter().find(|l| l.label.eq_ignore_ascii_case(&name))).or_else(|| language_of(&format!("x.{name}")))
}

/// The language's name for the status bar.
pub fn label_of(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_lowercase();
    match scope_of(&name) {
        Some(s) => KNOWN.labels.get(s).cloned().unwrap_or_else(|| s.to_string()),
        None => language_of(path).map_or_else(|| orbiterm_base::t("git.ed.plainText"), |l| l.label.to_string()),
    }
}
