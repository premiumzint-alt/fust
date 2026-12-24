use std::collections::{BTreeSet, HashMap, HashSet};
use fust_ast::*;
use fust_diagnostics::{Diagnostic, Span};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Type {
    I64,
    I32,
    U64,
    U32,
    F64,
    F32,
    Bool,
    Str,
    Unit,
    Array(Box<Type>, usize),
    Vec(Box<Type>),
    Slice(Box<Type>),
    FustString,
    Thread,
    HashMap(Box<Type>, Box<Type>),
    TcpListener,
    TcpStream,
    Mutex(Box<Type>),
    Channel(Box<Type>),
    FnRef(String),
    Struct(String, Vec<Type>),
    Enum(String, Vec<Type>),
    Param(String),
    Unknown,
}

impl Type {
    pub fn is_int(&self) -> bool {
        matches!(self, Type::I64 | Type::I32 | Type::U64 | Type::U32)
    }

    pub fn is_float(&self) -> bool {
        matches!(self, Type::F64 | Type::F32)
    }

    pub fn is_numeric(&self) -> bool {
        self.is_int() || self.is_float()
    }

    pub fn display(&self) -> String {
        match self {
            Type::I64 => "i64".into(),
            Type::I32 => "i32".into(),
            Type::U64 => "u64".into(),
            Type::U32 => "u32".into(),
            Type::F64 => "f64".into(),
            Type::F32 => "f32".into(),
            Type::Bool => "bool".into(),
            Type::Str => "str".into(),
            Type::Unit => "()".into(),
            Type::Array(elem, len) => format!("[{}; {len}]", elem.display()),
            Type::Vec(elem) => format!("Vec<{}>", elem.display()),
            Type::Slice(elem) => format!("Slice<{}>", elem.display()),
            Type::FustString => "String".into(),
            Type::Thread => "Thread".into(),
            Type::HashMap(k, v) => format!("HashMap<{}, {}>", k.display(), v.display()),
            Type::TcpListener => "TcpListener".into(),
            Type::TcpStream => "TcpStream".into(),
            Type::Mutex(t) => format!("Mutex<{}>", t.display()),
            Type::Channel(t) => format!("Channel<{}>", t.display()),
            Type::FnRef(n) => format!("fn({n})"),
            Type::Param(p) => p.clone(),
            Type::Struct(n, args) | Type::Enum(n, args) => {
                if args.is_empty() {
                    n.clone()
                } else {
                    let inner: Vec<String> = args.iter().map(|a| a.display()).collect();
                    format!("{n}<{}>", inner.join(", "))
                }
            }
            Type::Unknown => "<unknown>".into(),
        }
    }

    pub fn mangle(&self) -> String {
        match self {
            Type::I64 => "i64".into(),
            Type::I32 => "i32".into(),
            Type::U64 => "u64".into(),
            Type::U32 => "u32".into(),
            Type::F64 => "f64".into(),
            Type::F32 => "f32".into(),
            Type::Bool => "bool".into(),
            Type::Str => "str".into(),
            Type::Unit => "unit".into(),
            Type::Array(elem, len) => format!("arr_{}_{len}", elem.mangle()),
            Type::Vec(elem) => format!("vec_{}", elem.mangle()),
            Type::Slice(elem) => format!("slice_{}", elem.mangle()),
            Type::FustString => "String".into(),
            Type::Thread => "Thread".into(),
            Type::HashMap(k, v) => format!("map_{}_{}", k.mangle(), v.mangle()),
            Type::TcpListener => "TcpListener".into(),
            Type::TcpStream => "TcpStream".into(),
            Type::Mutex(t) => format!("mutex_{}", t.mangle()),
            Type::Channel(t) => format!("chan_{}", t.mangle()),
            Type::FnRef(n) => format!("fn_{n}"),
            Type::Param(p) => p.clone(),
            Type::Struct(n, args) | Type::Enum(n, args) => {
                if args.is_empty() {
                    n.clone()
                } else {
                    let inner: Vec<String> = args.iter().map(|a| a.mangle()).collect();
                    format!("{n}__G_{}", inner.join("_"))
                }
            }
            Type::Unknown => "unknown".into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct FnSig {
    pub type_params: Vec<String>,
    pub has_self: bool,
    pub self_inout: bool,
    pub params: Vec<(bool, Type)>,
    pub ret: Type,
}

#[derive(Debug, Clone)]
pub struct StructInfo {
    pub is_copy: bool,
    pub type_params: Vec<String>,
    pub fields: Vec<(String, Type)>,
}

#[derive(Debug, Clone)]
pub struct EnumInfo {
    pub is_copy: bool,
    pub type_params: Vec<String>,
    pub variants: Vec<(String, Vec<Type>)>,
}

#[derive(Debug, Clone)]
pub struct TraitInfo {
    pub methods: HashMap<String, FnSig>,
}

#[derive(Debug, Default)]
pub struct CheckedProgram {
    pub structs: HashMap<String, StructInfo>,
    pub enums: HashMap<String, EnumInfo>,
    pub traits: HashMap<String, TraitInfo>,
    pub functions: HashMap<String, FnSig>,
    pub extern_fns: HashSet<String>,
    pub methods: HashMap<(String, String), FnSig>, // (type_name, method_name) -> FnSig
    pub expr_types: HashMap<(usize, usize), Type>,
    pub bounds_elided: HashSet<(usize, usize)>,
    pub moved_spans: HashSet<(usize, usize)>,
    pub array_types: HashMap<String, (Type, usize)>, // mangled -> (elem_ty, len)
    pub vec_types: HashMap<String, Type>,            // mangled -> elem_ty
    pub slice_types: HashMap<String, Type>,          // mangled -> elem_ty
    pub hashmap_types: HashMap<String, (Type, Type)>, // mangled -> (key_ty, val_ty)
    pub mutex_types: HashMap<String, Type>,           // mangled -> inner_ty
    pub channel_types: HashMap<String, Type>,         // mangled -> inner_ty
    pub spawned_arg_fns: HashMap<String, Type>,       // fn_name -> arg_ty
    pub mono_structs: BTreeSet<(String, Vec<String>)>,
    pub mono_enums: BTreeSet<(String, Vec<String>)>,
    pub mono_fns: BTreeSet<(String, Vec<String>)>,
    pub mono_struct_types: HashMap<String, Vec<Type>>,
    pub mono_enum_types: HashMap<String, Vec<Type>>,
    pub mono_fn_types: HashMap<String, Vec<Type>>,
}

#[derive(Debug, Clone)]
struct VarInfo {
    ty: Type,
    is_mut: bool,
    moved: bool,
}

pub fn check(program: &Program) -> Result<CheckedProgram, Vec<Diagnostic>> {
    let mut checker = TypeChecker {
        structs: HashMap::new(),
        enums: HashMap::new(),
        traits: HashMap::new(),
        functions: HashMap::new(),
        extern_fns: HashSet::new(),
        methods: HashMap::new(),
        expr_types: HashMap::new(),
        bounds_elided: HashSet::new(),
        moved_spans: HashSet::new(),
        array_types: HashMap::new(),
        vec_types: HashMap::new(),
        slice_types: HashMap::new(),
        hashmap_types: HashMap::new(),
        mutex_types: HashMap::new(),
        channel_types: HashMap::new(),
        spawned_arg_fns: HashMap::new(),
        mono_struct_types: HashMap::new(),
        mono_enum_types: HashMap::new(),
        mono_fn_types: HashMap::new(),
        scopes: Vec::new(),
        int_bounds: Vec::new(),
        current_type_params: HashSet::new(),
        current_self_ty: None,
        current_ret: Type::Unit,
        loop_depth: 0,
        errors: Vec::new(),
    };

    // Pass 1: register struct & enum names
    for item in &program.items {
        match item {
            Item::Struct(s) => {
                if checker.structs.contains_key(&s.name) || checker.enums.contains_key(&s.name) {
                    checker.errors.push(Diagnostic::error(
                        format!("duplicate type `{}`", s.name),
                        s.span,
                    ));
                    continue;
                }
                checker.structs.insert(
                    s.name.clone(),
                    StructInfo {
                        is_copy: s.is_copy,
                        type_params: s.type_params.clone(),
                        fields: Vec::new(),
                    },
                );
            }
            Item::Enum(e) => {
                if checker.structs.contains_key(&e.name) || checker.enums.contains_key(&e.name) {
                    checker.errors.push(Diagnostic::error(
                        format!("duplicate type `{}`", e.name),
                        e.span,
                    ));
                    continue;
                }
                checker.enums.insert(
                    e.name.clone(),
                    EnumInfo {
                        is_copy: e.is_copy,
                        type_params: e.type_params.clone(),
                        variants: Vec::new(),
                    },
                );
            }
            _ => {}
        }
    }

    // Pass 1b: resolve struct fields & enum variants
    for item in &program.items {
        match item {
            Item::Struct(s) => {
                checker.current_type_params = s.type_params.iter().cloned().collect();
                let mut fields = Vec::new();
                for f in &s.fields {
                    let ty = checker.resolve_type(&f.ty);
                    fields.push((f.name.clone(), ty));
                }
                if let Some(info) = checker.structs.get_mut(&s.name) {
                    info.fields = fields;
                }
                checker.current_type_params.clear();
            }
            Item::Enum(e) => {
                checker.current_type_params = e.type_params.iter().cloned().collect();
                let mut variants = Vec::new();
                for v in &e.variants {
                    let fields = v.fields.iter().map(|t| checker.resolve_type(t)).collect();
                    variants.push((v.name.clone(), fields));
                }
                if let Some(info) = checker.enums.get_mut(&e.name) {
                    info.variants = variants;
                }
                checker.current_type_params.clear();
            }
            _ => {}
        }
    }

    // Pass 2: register traits, functions, and impl methods
    for item in &program.items {
        match item {
            Item::Trait(t) => {
                let mut methods = HashMap::new();
                for m in &t.methods {
                    let params = m
                        .params
                        .iter()
                        .map(|p| (p.is_inout, checker.resolve_type(&p.ty)))
                        .collect();
                    let ret = m
                        .ret_ty
                        .as_ref()
                        .map(|rt| checker.resolve_type(rt))
                        .unwrap_or(Type::Unit);
                    methods.insert(
                        m.name.clone(),
                        FnSig {
                            type_params: Vec::new(),
                            has_self: m.has_self,
                            self_inout: m.self_inout,
                            params,
                            ret,
                        },
                    );
                }
                checker.traits.insert(t.name.clone(), TraitInfo { methods });
            }
            Item::ExternFn(ef) => {
                if checker.functions.contains_key(&ef.name) {
                    checker.errors.push(Diagnostic::error(
                        format!("duplicate function `{}`", ef.name),
                        ef.span,
                    ));
                    continue;
                }
                let params = ef
                    .params
                    .iter()
                    .map(|p| (p.is_inout, checker.resolve_type(&p.ty)))
                    .collect();
                let ret = ef
                    .ret_ty
                    .as_ref()
                    .map(|t| checker.resolve_type(t))
                    .unwrap_or(Type::Unit);
                checker.extern_fns.insert(ef.name.clone());
                checker.functions.insert(
                    ef.name.clone(),
                    FnSig {
                        type_params: Vec::new(),
                        has_self: false,
                        self_inout: false,
                        params,
                        ret,
                    },
                );
            }
            Item::Function(f) => {
                if checker.functions.contains_key(&f.name) {
                    checker.errors.push(Diagnostic::error(
                        format!("duplicate function `{}`", f.name),
                        f.span,
                    ));
                    continue;
                }
                checker.current_type_params = f.type_params.iter().cloned().collect();
                let params = f
                    .params
                    .iter()
                    .map(|p| (p.is_inout, checker.resolve_type(&p.ty)))
                    .collect();
                let ret = f
                    .ret_ty
                    .as_ref()
                    .map(|t| checker.resolve_type(t))
                    .unwrap_or(Type::Unit);
                checker.functions.insert(
                    f.name.clone(),
                    FnSig {
                        type_params: f.type_params.clone(),
                        has_self: false,
                        self_inout: false,
                        params,
                        ret,
                    },
                );
                checker.current_type_params.clear();
            }
            Item::Impl(im) => {
                let self_ty = if checker.structs.contains_key(&im.target_type) {
                    Type::Struct(im.target_type.clone(), Vec::new())
                } else if checker.enums.contains_key(&im.target_type) {
                    Type::Enum(im.target_type.clone(), Vec::new())
                } else {
                    checker.errors.push(Diagnostic::error(
                        format!("unknown target type `{}` in `impl`", im.target_type),
                        im.span,
                    ));
                    Type::Unknown
                };
                checker.current_self_ty = Some(self_ty);
                for m in &im.methods {
                    let params = m
                        .params
                        .iter()
                        .map(|p| (p.is_inout, checker.resolve_type(&p.ty)))
                        .collect();
                    let ret = m
                        .ret_ty
                        .as_ref()
                        .map(|t| checker.resolve_type(t))
                        .unwrap_or(Type::Unit);
                    checker.methods.insert(
                        (im.target_type.clone(), m.name.clone()),
                        FnSig {
                            type_params: m.type_params.clone(),
                            has_self: m.has_self,
                            self_inout: m.self_inout,
                            params,
                            ret,
                        },
                    );
                }
                if let Some(trait_name) = &im.trait_name {
                    if let Some(tinfo) = checker.traits.get(trait_name).cloned() {
                        for (mname, tsig) in &tinfo.methods {
                            match checker.methods.get(&(im.target_type.clone(), mname.clone())) {
                                None => {
                                    checker.errors.push(Diagnostic::error(
                                        format!(
                                            "missing trait method `{mname}` in `impl {trait_name} for {}`",
                                            im.target_type
                                        ),
                                        im.span,
                                    ));
                                }
                                Some(msig) => {
                                    if msig.has_self != tsig.has_self
                                        || msig.self_inout != tsig.self_inout
                                        || msig.params.len() != tsig.params.len()
                                        || msig.ret != tsig.ret
                                    {
                                        checker.errors.push(Diagnostic::error(
                                            format!(
                                                "method `{mname}` signature does not match trait `{trait_name}`"
                                            ),
                                            im.span,
                                        ));
                                    }
                                }
                            }
                        }
                    } else {
                        checker.errors.push(Diagnostic::error(
                            format!("unknown trait `{trait_name}`"),
                            im.span,
                        ));
                    }
                }
                checker.current_self_ty = None;
            }
            _ => {}
        }
    }

    // Pass 3: typecheck function & method bodies
    for item in &program.items {
        match item {
            Item::Function(f) => checker.check_function(f, None),
            Item::Impl(im) => {
                let self_ty = if checker.structs.contains_key(&im.target_type) {
                    Type::Struct(im.target_type.clone(), Vec::new())
                } else if checker.enums.contains_key(&im.target_type) {
                    Type::Enum(im.target_type.clone(), Vec::new())
                } else {
                    Type::Unknown
                };
                for m in &im.methods {
                    checker.check_function(m, Some((&im.target_type, &self_ty)));
                }
            }
            _ => {}
        }
    }

    if checker.errors.is_empty() {
        Ok(CheckedProgram {
            structs: checker.structs,
            enums: checker.enums,
            traits: checker.traits,
            functions: checker.functions,
            extern_fns: checker.extern_fns,
            methods: checker.methods,
            expr_types: checker.expr_types,
            bounds_elided: checker.bounds_elided,
            moved_spans: checker.moved_spans,
            array_types: checker.array_types,
            vec_types: checker.vec_types,
            slice_types: checker.slice_types,
            hashmap_types: checker.hashmap_types,
            mutex_types: checker.mutex_types,
            channel_types: checker.channel_types,
            spawned_arg_fns: checker.spawned_arg_fns,
            mono_structs: BTreeSet::new(),
            mono_enums: BTreeSet::new(),
            mono_fns: BTreeSet::new(),
            mono_struct_types: checker.mono_struct_types,
            mono_enum_types: checker.mono_enum_types,
            mono_fn_types: checker.mono_fn_types,
        })
    } else {
        Err(checker.errors)
    }
}

struct TypeChecker {
    structs: HashMap<String, StructInfo>,
    enums: HashMap<String, EnumInfo>,
    traits: HashMap<String, TraitInfo>,
    functions: HashMap<String, FnSig>,
    extern_fns: HashSet<String>,
    methods: HashMap<(String, String), FnSig>,
    expr_types: HashMap<(usize, usize), Type>,
    bounds_elided: HashSet<(usize, usize)>,
    moved_spans: HashSet<(usize, usize)>,
    array_types: HashMap<String, (Type, usize)>,
    vec_types: HashMap<String, Type>,
    slice_types: HashMap<String, Type>,
    hashmap_types: HashMap<String, (Type, Type)>,
    mutex_types: HashMap<String, Type>,
    channel_types: HashMap<String, Type>,
    spawned_arg_fns: HashMap<String, Type>,
    mono_struct_types: HashMap<String, Vec<Type>>,
    mono_enum_types: HashMap<String, Vec<Type>>,
    mono_fn_types: HashMap<String, Vec<Type>>,
    scopes: Vec<HashMap<String, VarInfo>>,
    int_bounds: Vec<HashMap<String, (i64, Option<i64>)>>,
    current_type_params: HashSet<String>,
    current_self_ty: Option<Type>,
    current_ret: Type,
    loop_depth: usize,
    errors: Vec<Diagnostic>,
}

impl TypeChecker {
    fn is_copy_type(&self, ty: &Type) -> bool {
        match ty {
            Type::I64
            | Type::I32
            | Type::U64
            | Type::U32
            | Type::F64
            | Type::F32
            | Type::Bool
            | Type::Str
            | Type::Unit
            | Type::Slice(_)
            | Type::FnRef(_)
            | Type::Unknown => true,
            Type::Array(elem, _) => self.is_copy_type(elem),
            Type::Vec(_)
            | Type::FustString
            | Type::Thread
            | Type::HashMap(_, _)
            | Type::TcpListener
            | Type::TcpStream
            | Type::Mutex(_)
            | Type::Channel(_)
            | Type::Param(_) => false,
            Type::Struct(n, _) => self.structs.get(n).map(|s| s.is_copy).unwrap_or(false),
            Type::Enum(n, _) => self.enums.get(n).map(|e| e.is_copy).unwrap_or(false),
        }
    }

    fn is_send_type(&self, ty: &Type) -> bool {
        match ty {
            Type::I64
            | Type::I32
            | Type::U64
            | Type::U32
            | Type::F64
            | Type::F32
            | Type::Bool
            | Type::Str
            | Type::Unit
            | Type::FustString
            | Type::TcpListener
            | Type::TcpStream => true,
            Type::Slice(_) | Type::FnRef(_) | Type::Thread | Type::Param(_) | Type::Unknown => false,
            Type::Array(elem, _) | Type::Vec(elem) | Type::Mutex(elem) | Type::Channel(elem) => {
                self.is_send_type(elem)
            }
            Type::HashMap(k, v) => self.is_send_type(k) && self.is_send_type(v),
            Type::Struct(n, _) => self
                .structs
                .get(n)
                .map(|s| s.fields.iter().all(|(_, ft)| self.is_send_type(ft)))
                .unwrap_or(false),
            Type::Enum(n, _) => self
                .enums
                .get(n)
                .map(|e| {
                    e.variants
                        .iter()
                        .all(|(_, fs)| fs.iter().all(|ft| self.is_send_type(ft)))
                })
                .unwrap_or(false),
        }
    }

    fn root_var_of(expr: &Expr) -> Option<String> {
        match &expr.kind {
            ExprKind::Ident(n) => Some(n.clone()),
            ExprKind::SelfVal => Some("self".into()),
            ExprKind::Field { base, .. } | ExprKind::Index { base, .. } => Self::root_var_of(base),
            _ => None,
        }
    }

    fn record_type(&mut self, span: Span, ty: &Type) {
        self.expr_types.insert((span.start, span.end), ty.clone());
        self.register_concrete_type(ty);
    }

    fn register_concrete_type(&mut self, ty: &Type) {
        match ty {
            Type::Array(elem, len) => {
                self.register_concrete_type(elem);
                if !matches!(**elem, Type::Param(_) | Type::Unknown) {
                    self.array_types.insert(ty.mangle(), ((**elem).clone(), *len));
                }
            }
            Type::Vec(elem) => {
                self.register_concrete_type(elem);
                if !matches!(**elem, Type::Param(_) | Type::Unknown) {
                    self.vec_types.insert(ty.mangle(), (**elem).clone());
                }
            }
            Type::Slice(elem) => {
                self.register_concrete_type(elem);
                if !matches!(**elem, Type::Param(_) | Type::Unknown) {
                    self.slice_types.insert(ty.mangle(), (**elem).clone());
                }
            }
            Type::Mutex(elem) => {
                self.register_concrete_type(elem);
                if !matches!(**elem, Type::Param(_) | Type::Unknown) {
                    self.mutex_types.insert(ty.mangle(), (**elem).clone());
                }
            }
            Type::Channel(elem) => {
                self.register_concrete_type(elem);
                if !matches!(**elem, Type::Param(_) | Type::Unknown) {
                    self.channel_types.insert(ty.mangle(), (**elem).clone());
                }
            }
            Type::HashMap(k, v) => {
                self.register_concrete_type(k);
                self.register_concrete_type(v);
                if !matches!(**k, Type::Param(_) | Type::Unknown)
                    && !matches!(**v, Type::Param(_) | Type::Unknown)
                {
                    self.hashmap_types
                        .insert(ty.mangle(), ((**k).clone(), (**v).clone()));
                }
            }
            Type::Struct(name, args) => {
                for a in args {
                    self.register_concrete_type(a);
                }
                if !args.is_empty() && args.iter().all(|a| !matches!(a, Type::Param(_) | Type::Unknown)) {
                    self.mono_struct_types.insert(ty.mangle(), args.clone());
                } else if args.is_empty() {
                    self.mono_struct_types.insert(name.clone(), Vec::new());
                }
            }
            Type::Enum(name, args) => {
                for a in args {
                    self.register_concrete_type(a);
                }
                if !args.is_empty() && args.iter().all(|a| !matches!(a, Type::Param(_) | Type::Unknown)) {
                    self.mono_enum_types.insert(ty.mangle(), args.clone());
                } else if args.is_empty() {
                    self.mono_enum_types.insert(name.clone(), Vec::new());
                }
            }
            _ => {}
        }
    }

    fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
        self.int_bounds.push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
        self.int_bounds.pop();
    }

    fn set_bounds(&mut self, name: String, min: i64, max_excl: Option<i64>) {
        if let Some(m) = self.int_bounds.last_mut() {
            m.insert(name, (min, max_excl));
        }
    }

    fn lookup_bounds(&self, name: &str) -> Option<(i64, Option<i64>)> {
        for m in self.int_bounds.iter().rev() {
            if let Some(b) = m.get(name) {
                return Some(*b);
            }
        }
        None
    }

    fn insert_var(&mut self, name: String, ty: Type, is_mut: bool) {
        self.register_concrete_type(&ty);
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(
                name,
                VarInfo {
                    ty,
                    is_mut,
                    moved: false,
                },
            );
        }
    }

    fn lookup_var(&self, name: &str) -> Option<&VarInfo> {
        for scope in self.scopes.iter().rev() {
            if let Some(v) = scope.get(name) {
                return Some(v);
            }
        }
        None
    }

    fn mark_moved(&mut self, name: &str) {
        for scope in self.scopes.iter_mut().rev() {
            if let Some(v) = scope.get_mut(name) {
                v.moved = true;
                return;
            }
        }
    }

    fn unmark_moved(&mut self, name: &str) {
        for scope in self.scopes.iter_mut().rev() {
            if let Some(v) = scope.get_mut(name) {
                v.moved = false;
                return;
            }
        }
    }

    fn resolve_type(&mut self, te: &TypeExpr) -> Type {
        match te {
            TypeExpr::Unit(_) => Type::Unit,
            TypeExpr::Array { elem, len, .. } => {
                let et = self.resolve_type(elem);
                let ty = Type::Array(Box::new(et), *len);
                self.register_concrete_type(&ty);
                ty
            }
            TypeExpr::Named { name, args, span } => {
                if name == "Self" {
                    if let Some(st) = &self.current_self_ty {
                        return st.clone();
                    }
                    self.errors
                        .push(Diagnostic::error("`Self` outside of `impl` block", *span));
                    return Type::Unknown;
                }
                if args.is_empty() && self.current_type_params.contains(name) {
                    return Type::Param(name.clone());
                }
                let resolved_args: Vec<Type> = args.iter().map(|a| self.resolve_type(a)).collect();
                match name.as_str() {
                    "i64" => Type::I64,
                    "i32" => Type::I32,
                    "u64" => Type::U64,
                    "u32" => Type::U32,
                    "f64" => Type::F64,
                    "f32" => Type::F32,
                    "bool" => Type::Bool,
                    "str" => Type::Str,
                    "String" => Type::FustString,
                    "Thread" => Type::Thread,
                    "TcpListener" => Type::TcpListener,
                    "TcpStream" => Type::TcpStream,
                    "Mutex" => {
                        if resolved_args.len() != 1 {
                            self.errors.push(Diagnostic::error(
                                format!("`Mutex` expects 1 generic argument, found {}", resolved_args.len()),
                                *span,
                            ));
                            return Type::Unknown;
                        }
                        let ty = Type::Mutex(Box::new(resolved_args.into_iter().next().unwrap()));
                        self.register_concrete_type(&ty);
                        ty
                    }
                    "Channel" => {
                        if resolved_args.len() != 1 {
                            self.errors.push(Diagnostic::error(
                                format!("`Channel` expects 1 generic argument, found {}", resolved_args.len()),
                                *span,
                            ));
                            return Type::Unknown;
                        }
                        let ty = Type::Channel(Box::new(resolved_args.into_iter().next().unwrap()));
                        self.register_concrete_type(&ty);
                        ty
                    }
                    "HashMap" => {
                        if resolved_args.len() != 2 {
                            self.errors.push(Diagnostic::error(
                                format!(
                                    "`HashMap` expects 2 generic arguments, found {}",
                                    resolved_args.len()
                                ),
                                *span,
                            ));
                            return Type::Unknown;
                        }
                        let mut it = resolved_args.into_iter();
                        let k = it.next().unwrap();
                        let v = it.next().unwrap();
                        let ty = Type::HashMap(Box::new(k), Box::new(v));
                        self.register_concrete_type(&ty);
                        ty
                    }
                    "Vec" => {
                        if resolved_args.len() != 1 {
                            self.errors.push(Diagnostic::error(
                                format!("`Vec` expects 1 generic argument, found {}", resolved_args.len()),
                                *span,
                            ));
                            return Type::Unknown;
                        }
                        let ty = Type::Vec(Box::new(resolved_args.into_iter().next().unwrap()));
                        self.register_concrete_type(&ty);
                        ty
                    }
                    "Slice" => {
                        if resolved_args.len() != 1 {
                            self.errors.push(Diagnostic::error(
                                format!("`Slice` expects 1 generic argument, found {}", resolved_args.len()),
                                *span,
                            ));
                            return Type::Unknown;
                        }
                        let ty = Type::Slice(Box::new(resolved_args.into_iter().next().unwrap()));
                        self.register_concrete_type(&ty);
                        ty
                    }
                    _ if self.structs.contains_key(name) => {
                        let expected = self.structs[name].type_params.len();
                        if resolved_args.len() != expected {
                            self.errors.push(Diagnostic::error(
                                format!(
                                    "struct `{name}` expects {expected} generic argument(s), found {}",
                                    resolved_args.len()
                                ),
                                *span,
                            ));
                        }
                        let ty = Type::Struct(name.clone(), resolved_args);
                        self.register_concrete_type(&ty);
                        ty
                    }
                    _ if self.enums.contains_key(name) => {
                        let expected = self.enums[name].type_params.len();
                        if resolved_args.len() != expected {
                            self.errors.push(Diagnostic::error(
                                format!(
                                    "enum `{name}` expects {expected} generic argument(s), found {}",
                                    resolved_args.len()
                                ),
                                *span,
                            ));
                        }
                        let ty = Type::Enum(name.clone(), resolved_args);
                        self.register_concrete_type(&ty);
                        ty
                    }
                    _ => {
                        self.errors.push(Diagnostic::error(
                            format!("unknown type `{name}`"),
                            *span,
                        ));
                        Type::Unknown
                    }
                }
            }
        }
    }

    fn subst_type(&self, ty: &Type, map: &HashMap<String, Type>) -> Type {
        match ty {
            Type::Param(p) => map.get(p).cloned().unwrap_or_else(|| ty.clone()),
            Type::Array(elem, len) => Type::Array(Box::new(self.subst_type(elem, map)), *len),
            Type::Struct(n, args) => {
                Type::Struct(n.clone(), args.iter().map(|a| self.subst_type(a, map)).collect())
            }
            Type::Enum(n, args) => {
                Type::Enum(n.clone(), args.iter().map(|a| self.subst_type(a, map)).collect())
            }
            _ => ty.clone(),
        }
    }

    fn unify(&self, pattern: &Type, concrete: &Type, map: &mut HashMap<String, Type>) {
        match (pattern, concrete) {
            (Type::Param(p), c) if !matches!(c, Type::Unknown) => {
                map.entry(p.clone()).or_insert_with(|| c.clone());
            }
            (Type::Array(e1, l1), Type::Array(e2, l2)) if l1 == l2 => {
                self.unify(e1, e2, map);
            }
            (Type::Struct(n1, a1), Type::Struct(n2, a2)) if n1 == n2 && a1.len() == a2.len() => {
                for (x, y) in a1.iter().zip(a2.iter()) {
                    self.unify(x, y, map);
                }
            }
            (Type::Enum(n1, a1), Type::Enum(n2, a2)) if n1 == n2 && a1.len() == a2.len() => {
                for (x, y) in a1.iter().zip(a2.iter()) {
                    self.unify(x, y, map);
                }
            }
            _ => {}
        }
    }

    fn check_function(&mut self, f: &Function, method_ctx: Option<(&str, &Type)>) {
        self.current_type_params = f.type_params.iter().cloned().collect();
        self.current_self_ty = method_ctx.map(|(_, st)| st.clone());
        let ret = if let Some((tname, _)) = method_ctx {
            self.methods
                .get(&(tname.to_string(), f.name.clone()))
                .map(|s| s.ret.clone())
                .unwrap_or(Type::Unit)
        } else {
            self.functions
                .get(&f.name)
                .map(|s| s.ret.clone())
                .unwrap_or(Type::Unit)
        };
        self.current_ret = ret.clone();
        self.push_scope();

        if f.has_self {
            if let Some((_, st)) = method_ctx {
                self.insert_var("self".into(), st.clone(), f.self_inout);
            }
        }
        for p in &f.params {
            let ty = self.resolve_type(&p.ty);
            self.insert_var(p.name.clone(), ty, p.is_mut || p.is_inout);
        }

        let body_ty = self.check_block(&f.body, Some(&ret));
        if ret != Type::Unit && body_ty != Type::Unknown && body_ty != Type::Unit && body_ty != ret {
            self.errors.push(Diagnostic::error(
                format!(
                    "mismatched return type: expected `{}`, found `{}`",
                    ret.display(),
                    body_ty.display()
                ),
                f.body.span,
            ));
        }

        self.pop_scope();
        self.current_self_ty = None;
        self.current_type_params.clear();
    }

    fn check_block(&mut self, block: &Block, expected: Option<&Type>) -> Type {
        self.push_scope();
        for stmt in &block.stmts {
            self.check_stmt(stmt);
        }
        let ty = if let Some(tail) = &block.tail {
            self.check_expr(tail, expected)
        } else {
            Type::Unit
        };
        self.pop_scope();
        ty
    }

    fn eval_const_int(&self, expr: &Expr) -> Option<i64> {
        match &expr.kind {
            ExprKind::Int(v) => Some(*v),
            ExprKind::Unary {
                op: UnaryOp::Neg,
                expr: inner,
            } => self.eval_const_int(inner).map(|v| -v),
            _ => None,
        }
    }

    fn check_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Let {
                is_mut,
                name,
                ty,
                init,
                span,
            } => {
                let declared = ty.as_ref().map(|te| self.resolve_type(te));
                let init_ty = self.check_expr(init, declared.as_ref());
                let final_ty = if let Some(dec) = declared {
                    if dec != Type::Unknown && init_ty != Type::Unknown && dec != init_ty {
                        self.errors.push(Diagnostic::error(
                            format!(
                                "type mismatch in `let {name}`: expected `{}`, found `{}`",
                                dec.display(),
                                init_ty.display()
                            ),
                            *span,
                        ));
                    }
                    dec
                } else {
                    init_ty
                };
                self.insert_var(name.clone(), final_ty, *is_mut);
            }
            Stmt::Assign {
                target,
                value,
                span,
            } => {
                let target_ty = self.check_lvalue(target, true);
                let val_ty = self.check_expr(value, Some(&target_ty));
                if target_ty != Type::Unknown && val_ty != Type::Unknown && target_ty != val_ty {
                    self.errors.push(Diagnostic::error(
                        format!(
                            "cannot assign `{}` to `{}`",
                            val_ty.display(),
                            target_ty.display()
                        ),
                        *span,
                    ));
                }
            }
            Stmt::While { cond, body, .. } => {
                let cty = self.check_expr(cond, Some(&Type::Bool));
                if cty != Type::Unknown && cty != Type::Bool {
                    self.errors.push(Diagnostic::error(
                        format!("`while` condition must be `bool`, found `{}`", cty.display()),
                        cond.span,
                    ));
                }
                self.loop_depth += 1;
                self.check_block(body, None);
                self.loop_depth -= 1;
            }
            Stmt::ForRange {
                var,
                start,
                end,
                body,
                ..
            } => {
                let sty = self.check_expr(start, Some(&Type::I64));
                let ety = self.check_expr(end, Some(&Type::I64));
                if sty != Type::Unknown && !sty.is_int() {
                    self.errors.push(Diagnostic::error(
                        format!("range start must be an integer, found `{}`", sty.display()),
                        start.span,
                    ));
                }
                if ety != Type::Unknown && !ety.is_int() {
                    self.errors.push(Diagnostic::error(
                        format!("range end must be an integer, found `{}`", ety.display()),
                        end.span,
                    ));
                }
                self.push_scope();
                self.insert_var(var.clone(), Type::I64, false);
                if let Some(s_val) = self.eval_const_int(start) {
                    let e_val = self.eval_const_int(end);
                    self.set_bounds(var.clone(), s_val, e_val);
                }
                self.loop_depth += 1;
                self.check_block(body, None);
                self.loop_depth -= 1;
                self.pop_scope();
            }
            Stmt::Loop { body, .. } => {
                self.loop_depth += 1;
                self.check_block(body, None);
                self.loop_depth -= 1;
            }
            Stmt::Arena { body, .. } => {
                self.check_block(body, None);
            }
            Stmt::Return { value, span } => {
                let ret_expected = self.current_ret.clone();
                let vty = value
                    .as_ref()
                    .map(|e| self.check_expr(e, Some(&ret_expected)))
                    .unwrap_or(Type::Unit);
                if ret_expected != Type::Unknown
                    && vty != Type::Unknown
                    && vty != ret_expected
                {
                    self.errors.push(Diagnostic::error(
                        format!(
                            "return type mismatch: expected `{}`, found `{}`",
                            ret_expected.display(),
                            vty.display()
                        ),
                        *span,
                    ));
                }
            }
            Stmt::Become { call, span } => {
                if !matches!(call.kind, ExprKind::Call { .. }) {
                    self.errors.push(Diagnostic::error(
                        "`become` requires a direct function call for guaranteed tail-call optimization",
                        *span,
                    ));
                    return;
                }
                let ret_expected = self.current_ret.clone();
                let cty = self.check_expr(call, Some(&ret_expected));
                if ret_expected != Type::Unknown
                    && cty != Type::Unknown
                    && cty != ret_expected
                {
                    self.errors.push(Diagnostic::error(
                        format!(
                            "`become` return type mismatch: expected `{}`, found `{}`",
                            ret_expected.display(),
                            cty.display()
                        ),
                        *span,
                    ));
                }
            }
            Stmt::Break(span) => {
                if self.loop_depth == 0 {
                    self.errors
                        .push(Diagnostic::error("`break` outside of a loop", *span));
                }
            }
            Stmt::Continue(span) => {
                if self.loop_depth == 0 {
                    self.errors
                        .push(Diagnostic::error("`continue` outside of a loop", *span));
                }
            }
            Stmt::Expr(expr) => {
                self.check_expr(expr, None);
            }
        }
    }

    fn check_lvalue(&mut self, expr: &Expr, is_reassignment: bool) -> Type {
        match &expr.kind {
            ExprKind::SelfVal => match self.lookup_var("self").cloned() {
                Some(v) => {
                    if !v.is_mut {
                        self.errors.push(Diagnostic::error(
                            "cannot mutate `self` unless declared `inout self`",
                            expr.span,
                        ));
                    }
                    self.record_type(expr.span, &v.ty);
                    v.ty
                }
                None => {
                    self.errors
                        .push(Diagnostic::error("`self` used outside of method", expr.span));
                    Type::Unknown
                }
            },
            ExprKind::Ident(name) => match self.lookup_var(name).cloned() {
                Some(v) => {
                    if !v.is_mut {
                        self.errors.push(
                            Diagnostic::error(
                                format!("cannot assign twice to immutable variable `{name}`"),
                                expr.span,
                            )
                            .with_note(format!("consider changing `let {name}` to `let mut {name}`")),
                        );
                    }
                    if is_reassignment {
                        self.unmark_moved(name);
                    } else if v.moved {
                        self.errors.push(Diagnostic::error(
                            format!("use of moved value `{name}`"),
                            expr.span,
                        ));
                    }
                    self.record_type(expr.span, &v.ty);
                    v.ty
                }
                None => {
                    self.errors.push(Diagnostic::error(
                        format!("cannot find variable `{name}` in this scope"),
                        expr.span,
                    ));
                    Type::Unknown
                }
            },
            ExprKind::Field { base, field } => {
                let base_ty = self.check_lvalue(base, false);
                let ft = self.lookup_field_type(&base_ty, field, expr.span);
                self.record_type(expr.span, &ft);
                ft
            }
            ExprKind::Index { base, index } => {
                let base_ty = self.check_lvalue(base, false);
                let elem_ty = self.check_index_access(&base_ty, index, expr.span);
                self.record_type(expr.span, &elem_ty);
                elem_ty
            }
            _ => {
                self.errors
                    .push(Diagnostic::error("invalid assignment target", expr.span));
                Type::Unknown
            }
        }
    }

    fn check_index_access(&mut self, base_ty: &Type, index: &Expr, span: Span) -> Type {
        let ity = self.check_expr(index, Some(&Type::I64));
        if ity != Type::Unknown && !ity.is_int() {
            self.errors.push(Diagnostic::error(
                format!("array index must be an integer, found `{}`", ity.display()),
                index.span,
            ));
        }
        match base_ty {
            Type::Array(elem, len) => {
                if let Some(c) = self.eval_const_int(index) {
                    if c < 0 || (c as usize) >= *len {
                        self.errors.push(Diagnostic::error(
                            format!("index out of bounds: length is {len} but index is {c}"),
                            index.span,
                        ));
                    } else {
                        self.bounds_elided.insert((index.span.start, index.span.end));
                    }
                } else if let ExprKind::Ident(vname) = &index.kind {
                    if let Some((min, Some(max_excl))) = self.lookup_bounds(vname) {
                        if min >= 0 && (max_excl as usize) <= *len {
                            self.bounds_elided.insert((index.span.start, index.span.end));
                        }
                    }
                }
                (**elem).clone()
            }
            Type::Vec(elem) | Type::Slice(elem) => (**elem).clone(),
            Type::Unknown => Type::Unknown,
            other => {
                self.errors.push(Diagnostic::error(
                    format!("cannot index into value of type `{}`", other.display()),
                    span,
                ));
                Type::Unknown
            }
        }
    }

    fn lookup_field_type(&mut self, base_ty: &Type, field: &str, span: Span) -> Type {
        match base_ty {
            Type::Struct(sname, args) => {
                if let Some(sinfo) = self.structs.get(sname).cloned() {
                    let mut map = HashMap::new();
                    for (tp, arg) in sinfo.type_params.iter().zip(args.iter()) {
                        map.insert(tp.clone(), arg.clone());
                    }
                    if let Some((_, fty)) = sinfo.fields.iter().find(|(n, _)| n == field) {
                        return self.subst_type(fty, &map);
                    }
                    self.errors.push(Diagnostic::error(
                        format!("no field `{field}` on struct `{sname}`"),
                        span,
                    ));
                }
                Type::Unknown
            }
            Type::Unknown => Type::Unknown,
            other => {
                self.errors.push(Diagnostic::error(
                    format!("cannot access field `{field}` on `{}`", other.display()),
                    span,
                ));
                Type::Unknown
            }
        }
    }

    fn check_expr(&mut self, expr: &Expr, expected: Option<&Type>) -> Type {
        let ty = self.check_expr_inner(expr, expected);
        self.record_type(expr.span, &ty);
        ty
    }

    fn check_expr_inner(&mut self, expr: &Expr, expected: Option<&Type>) -> Type {
        match &expr.kind {
            ExprKind::Int(_) => {
                if let Some(exp) = expected {
                    if exp.is_int() {
                        return exp.clone();
                    }
                }
                Type::I64
            }
            ExprKind::Float(_) => {
                if let Some(exp) = expected {
                    if exp.is_float() {
                        return exp.clone();
                    }
                }
                Type::F64
            }
            ExprKind::Str(_) => Type::Str,
            ExprKind::Bool(_) => Type::Bool,
            ExprKind::SelfVal => match self.lookup_var("self").cloned() {
                Some(v) => v.ty,
                None => {
                    self.errors
                        .push(Diagnostic::error("`self` used outside of method", expr.span));
                    Type::Unknown
                }
            },
            ExprKind::Ident(name) => match self.lookup_var(name).cloned() {
                Some(v) => {
                    if v.moved {
                        self.errors.push(
                            Diagnostic::error(format!("use of moved value `{name}`"), expr.span)
                                .with_note("value was moved earlier; mark struct/enum `copy` or pass via `inout`"),
                        );
                    } else if !self.is_copy_type(&v.ty) {
                        self.mark_moved(name);
                        self.moved_spans.insert((expr.span.start, expr.span.end));
                    }
                    v.ty
                }
                None => {
                    if self.functions.contains_key(name) {
                        Type::FnRef(name.clone())
                    } else {
                        self.errors.push(Diagnostic::error(
                            format!("cannot find variable `{name}` in this scope"),
                            expr.span,
                        ));
                        Type::Unknown
                    }
                }
            },
            ExprKind::ArrayLit { elems } => {
                if elems.is_empty() {
                    if let Some(Type::Array(elem_t, 0)) = expected {
                        return Type::Array(elem_t.clone(), 0);
                    }
                    return Type::Array(Box::new(Type::I64), 0);
                }
                let first_ty = self.check_expr(&elems[0], None);
                for e in &elems[1..] {
                    let et = self.check_expr(e, Some(&first_ty));
                    if first_ty != Type::Unknown && et != Type::Unknown && et != first_ty {
                        self.errors.push(Diagnostic::error(
                            format!(
                                "mismatched array element type: expected `{}`, found `{}`",
                                first_ty.display(),
                                et.display()
                            ),
                            e.span,
                        ));
                    }
                }
                let ty = Type::Array(Box::new(first_ty), elems.len());
                self.register_concrete_type(&ty);
                ty
            }
            ExprKind::ArrayRepeat { val, count } => {
                let vty = self.check_expr(val, None);
                let ty = Type::Array(Box::new(vty), *count);
                self.register_concrete_type(&ty);
                ty
            }
            ExprKind::Index { base, index } => {
                if let ExprKind::Ident(name) = &base.kind {
                    if let Some(v) = self.lookup_var(name).cloned() {
                        if v.moved {
                            self.errors.push(Diagnostic::error(
                                format!("use of moved value `{name}`"),
                                base.span,
                            ));
                        }
                        self.record_type(base.span, &v.ty);
                        return self.check_index_access(&v.ty, index, expr.span);
                    }
                }
                let bty = self.check_expr(base, None);
                self.check_index_access(&bty, index, expr.span)
            }
            ExprKind::Unary { op, expr: inner } => {
                let ty = self.check_expr(inner, expected);
                match op {
                    UnaryOp::Neg => {
                        if ty != Type::Unknown && !ty.is_numeric() {
                            self.errors.push(Diagnostic::error(
                                format!("cannot apply unary `-` to `{}`", ty.display()),
                                expr.span,
                            ));
                        }
                        ty
                    }
                    UnaryOp::Not => {
                        if ty != Type::Unknown && ty != Type::Bool {
                            self.errors.push(Diagnostic::error(
                                format!("cannot apply `!` to `{}`", ty.display()),
                                expr.span,
                            ));
                        }
                        Type::Bool
                    }
                }
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let lty = self.check_expr(lhs, None);
                let rty = self.check_expr(rhs, Some(&lty));
                if lty != Type::Unknown && rty != Type::Unknown && lty != rty {
                    self.errors.push(Diagnostic::error(
                        format!(
                            "mismatched types in binary operation: `{}` and `{}`",
                            lty.display(),
                            rty.display()
                        ),
                        expr.span,
                    ));
                    return Type::Unknown;
                }
                match op {
                    BinaryOp::Add
                    | BinaryOp::Sub
                    | BinaryOp::Mul
                    | BinaryOp::Div
                    | BinaryOp::Rem => lty,
                    BinaryOp::Eq
                    | BinaryOp::Ne
                    | BinaryOp::Lt
                    | BinaryOp::Le
                    | BinaryOp::Gt
                    | BinaryOp::Ge
                    | BinaryOp::And
                    | BinaryOp::Or => Type::Bool,
                }
            }
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => {
                // Non-moving borrow check for receiver
                let rec_ty = if let ExprKind::Ident(rname) = &receiver.kind {
                    if let Some(v) = self.lookup_var(rname).cloned() {
                        if v.moved {
                            self.errors.push(Diagnostic::error(
                                format!("use of moved value `{rname}`"),
                                receiver.span,
                            ));
                        }
                        self.record_type(receiver.span, &v.ty);
                        v.ty
                    } else {
                        self.check_expr(receiver, None)
                    }
                } else {
                    self.check_expr(receiver, None)
                };

                if let Type::Array(elem, _) = &rec_ty {
                    if method == "len" && args.is_empty() {
                        return Type::I64;
                    }
                    if method == "as_slice" && args.is_empty() {
                        let sl = Type::Slice(elem.clone());
                        self.register_concrete_type(&sl);
                        return sl;
                    }
                }
                if let Type::Vec(elem) = &rec_ty {
                    let elem = (**elem).clone();
                    match method.as_str() {
                        "len" if args.is_empty() => return Type::I64,
                        "push" if args.len() == 1 => {
                            let aty = self.check_expr(&args[0], Some(&elem));
                            if aty != Type::Unknown && aty != elem {
                                self.errors.push(Diagnostic::error(
                                    format!("`Vec::push` expected `{}`, found `{}`", elem.display(), aty.display()),
                                    args[0].span,
                                ));
                            }
                            return Type::Unit;
                        }
                        "pop" if args.is_empty() => return elem,
                        "get" if args.len() == 1 => {
                            self.check_expr(&args[0], Some(&Type::I64));
                            return elem;
                        }
                        "as_slice" if args.is_empty() => {
                            let sl = Type::Slice(Box::new(elem));
                            self.register_concrete_type(&sl);
                            return sl;
                        }
                        "free" if args.is_empty() => {
                            if let ExprKind::Ident(rname) = &receiver.kind {
                                self.mark_moved(rname);
                            }
                            return Type::Unit;
                        }
                        _ => {}
                    }
                }
                if let Type::Slice(_) = &rec_ty {
                    if method == "len" && args.is_empty() {
                        return Type::I64;
                    }
                }
                if rec_ty == Type::FustString {
                    match method.as_str() {
                        "len" if args.is_empty() => return Type::I64,
                        "as_str" if args.is_empty() => return Type::Str,
                        "push_str" if args.len() == 1 => {
                            let aty = self.check_expr(&args[0], Some(&Type::Str));
                            if aty != Type::Unknown && aty != Type::Str {
                                self.errors.push(Diagnostic::error(
                                    format!("`String::push_str` expected `str`, found `{}`", aty.display()),
                                    args[0].span,
                                ));
                            }
                            return Type::Unit;
                        }
                        "eq" if args.len() == 1 => {
                            let aty = self.check_expr(&args[0], Some(&Type::Str));
                            if aty != Type::Unknown && aty != Type::Str {
                                self.errors.push(Diagnostic::error(
                                    format!("`String::eq` expected `str`, found `{}`", aty.display()),
                                    args[0].span,
                                ));
                            }
                            return Type::Bool;
                        }
                        "starts_with" if args.len() == 1 => {
                            self.check_expr(&args[0], Some(&Type::Str));
                            return Type::Bool;
                        }
                        "slice" if args.len() == 2 => {
                            self.check_expr(&args[0], Some(&Type::I64));
                            self.check_expr(&args[1], Some(&Type::I64));
                            return Type::FustString;
                        }
                        "free" if args.is_empty() => {
                            if let ExprKind::Ident(rname) = &receiver.kind {
                                self.mark_moved(rname);
                            }
                            return Type::Unit;
                        }
                        _ => {}
                    }
                }
                if rec_ty == Type::Thread && method == "join" && args.is_empty() {
                    if let ExprKind::Ident(rname) = &receiver.kind {
                        self.mark_moved(rname);
                    }
                    return Type::Unit;
                }
                if let Type::HashMap(k_ty, v_ty) = &rec_ty {
                    let k_ty = (**k_ty).clone();
                    let v_ty = (**v_ty).clone();
                    match method.as_str() {
                        "len" if args.is_empty() => return Type::I64,
                        "insert" if args.len() == 2 => {
                            let ka = self.check_expr(&args[0], Some(&k_ty));
                            let va = self.check_expr(&args[1], Some(&v_ty));
                            if ka != Type::Unknown && ka != k_ty {
                                self.errors.push(Diagnostic::error(
                                    format!("`HashMap::insert` key expected `{}`, found `{}`", k_ty.display(), ka.display()),
                                    args[0].span,
                                ));
                            }
                            if va != Type::Unknown && va != v_ty {
                                self.errors.push(Diagnostic::error(
                                    format!("`HashMap::insert` value expected `{}`, found `{}`", v_ty.display(), va.display()),
                                    args[1].span,
                                ));
                            }
                            return Type::Unit;
                        }
                        "contains" if args.len() == 1 => {
                            self.check_expr(&args[0], Some(&k_ty));
                            return Type::Bool;
                        }
                        "get_or" if args.len() == 2 => {
                            self.check_expr(&args[0], Some(&k_ty));
                            self.check_expr(&args[1], Some(&v_ty));
                            return v_ty;
                        }
                        "get" if args.len() == 1 => {
                            self.check_expr(&args[0], Some(&k_ty));
                            return v_ty;
                        }
                        "free" if args.is_empty() => {
                            if let ExprKind::Ident(rname) = &receiver.kind {
                                self.mark_moved(rname);
                            }
                            return Type::Unit;
                        }
                        _ => {}
                    }
                }
                if rec_ty == Type::TcpListener {
                    match method.as_str() {
                        "accept" if args.is_empty() => return Type::TcpStream,
                        "close" if args.is_empty() => {
                            if let ExprKind::Ident(rname) = &receiver.kind {
                                self.mark_moved(rname);
                            }
                            return Type::Unit;
                        }
                        _ => {}
                    }
                }
                if rec_ty == Type::TcpStream {
                    match method.as_str() {
                        "write_str" if args.len() == 1 => {
                            self.check_expr(&args[0], Some(&Type::Str));
                            return Type::I64;
                        }
                        "read_str" if args.is_empty() => return Type::FustString,
                        "close" if args.is_empty() => {
                            if let ExprKind::Ident(rname) = &receiver.kind {
                                self.mark_moved(rname);
                            }
                            return Type::Unit;
                        }
                        _ => {}
                    }
                }

                if let Type::Mutex(inner) = &rec_ty {
                    let inner = (**inner).clone();
                    match method.as_str() {
                        "get" if args.is_empty() => return inner,
                        "set" if args.len() == 1 => {
                            let aty = self.check_expr(&args[0], Some(&inner));
                            if aty != Type::Unknown && aty != inner {
                                self.errors.push(Diagnostic::error(
                                    format!("`Mutex::set` expected `{}`, found `{}`", inner.display(), aty.display()),
                                    args[0].span,
                                ));
                            }
                            return Type::Unit;
                        }
                        "add" if args.len() == 1 => {
                            let aty = self.check_expr(&args[0], Some(&inner));
                            if aty != Type::Unknown && aty != inner {
                                self.errors.push(Diagnostic::error(
                                    format!("`Mutex::add` expected `{}`, found `{}`", inner.display(), aty.display()),
                                    args[0].span,
                                ));
                            }
                            return Type::Unit;
                        }
                        "share" if args.is_empty() => {
                            let mty = Type::Mutex(Box::new(inner));
                            self.register_concrete_type(&mty);
                            return mty;
                        }
                        "free" if args.is_empty() => {
                            if let ExprKind::Ident(rname) = &receiver.kind {
                                self.mark_moved(rname);
                            }
                            return Type::Unit;
                        }
                        _ => {}
                    }
                }
                if let Type::Channel(inner) = &rec_ty {
                    let inner = (**inner).clone();
                    match method.as_str() {
                        "send" if args.len() == 1 => {
                            if !self.is_send_type(&inner) {
                                self.errors.push(Diagnostic::error(
                                    format!("`{}` cannot be sent between threads safely (`Send` not satisfied)", inner.display()),
                                    args[0].span,
                                ));
                            }
                            let aty = self.check_expr(&args[0], Some(&inner));
                            if aty != Type::Unknown && aty != inner {
                                self.errors.push(Diagnostic::error(
                                    format!("`Channel::send` expected `{}`, found `{}`", inner.display(), aty.display()),
                                    args[0].span,
                                ));
                            }
                            return Type::Unit;
                        }
                        "recv" if args.is_empty() => return inner,
                        "share" if args.is_empty() => {
                            let cty = Type::Channel(Box::new(inner));
                            self.register_concrete_type(&cty);
                            return cty;
                        }
                        "free" if args.is_empty() => {
                            if let ExprKind::Ident(rname) = &receiver.kind {
                                self.mark_moved(rname);
                            }
                            return Type::Unit;
                        }
                        _ => {}
                    }
                }

                let tname = match &rec_ty {
                    Type::Struct(n, _) | Type::Enum(n, _) => n.clone(),
                    Type::Unknown => return Type::Unknown,
                    other => {
                        self.errors.push(Diagnostic::error(
                            format!("no method `{method}` on `{}`", other.display()),
                            expr.span,
                        ));
                        return Type::Unknown;
                    }
                };
                let Some(msig) = self.methods.get(&(tname.clone(), method.clone())).cloned() else {
                    self.errors.push(Diagnostic::error(
                        format!("no method named `{method}` found for type `{tname}`"),
                        expr.span,
                    ));
                    return Type::Unknown;
                };
                let mut inout_roots: HashSet<String> = HashSet::new();
                let mut read_roots: HashSet<String> = HashSet::new();
                if let Some(rroot) = Self::root_var_of(receiver) {
                    if msig.self_inout {
                        inout_roots.insert(rroot);
                    } else {
                        read_roots.insert(rroot);
                    }
                }
                if msig.self_inout {
                    if let ExprKind::Ident(rname) = &receiver.kind {
                        if let Some(v) = self.lookup_var(rname) {
                            if !v.is_mut {
                                self.errors.push(Diagnostic::error(
                                    format!("cannot call `inout self` method `{method}` on immutable `{rname}`"),
                                    receiver.span,
                                ));
                            }
                        }
                    }
                }
                if args.len() != msig.params.len() {
                    self.errors.push(Diagnostic::error(
                        format!(
                            "method `{method}` expects {} argument(s), found {}",
                            msig.params.len(),
                            args.len()
                        ),
                        expr.span,
                    ));
                }
                for (arg, (is_inout, pty)) in args.iter().zip(msig.params.iter()) {
                    if let Some(aroot) = Self::root_var_of(arg) {
                        if *is_inout {
                            if inout_roots.contains(&aroot) {
                                self.errors.push(Diagnostic::error(
                                    format!("cannot borrow `{aroot}` as `inout` more than once at a time"),
                                    arg.span,
                                ));
                            } else if read_roots.contains(&aroot) {
                                self.errors.push(Diagnostic::error(
                                    format!("cannot borrow `{aroot}` as `inout` because it is also borrowed in this call"),
                                    arg.span,
                                ));
                            }
                            inout_roots.insert(aroot);
                        } else {
                            if inout_roots.contains(&aroot) {
                                self.errors.push(Diagnostic::error(
                                    format!("cannot use `{aroot}` while it is mutably borrowed as `inout` in this call"),
                                    arg.span,
                                ));
                            }
                            read_roots.insert(aroot);
                        }
                    }
                    let aty = if *is_inout {
                        self.check_lvalue(arg, false)
                    } else {
                        self.check_expr(arg, Some(pty))
                    };
                    if aty != Type::Unknown && *pty != Type::Unknown && aty != *pty {
                        self.errors.push(Diagnostic::error(
                            format!(
                                "argument type mismatch: expected `{}`, found `{}`",
                                pty.display(),
                                aty.display()
                            ),
                            arg.span,
                        ));
                    }
                }
                msig.ret
            }
            ExprKind::Call {
                callee,
                type_args,
                args,
            } => {
                if callee == "println" || callee == "print" || callee == "eprintln" || callee == "eprint" {
                    for a in args {
                        if let ExprKind::Ident(name) = &a.kind {
                            if let Some(v) = self.lookup_var(name).cloned() {
                                if v.moved {
                                    self.errors.push(
                                        Diagnostic::error(format!("use of moved value `{name}`"), a.span)
                                            .with_note("value was moved earlier"),
                                    );
                                }
                                self.record_type(a.span, &v.ty);
                                continue;
                            }
                        }
                        self.check_expr(a, None);
                    }
                    return Type::Unit;
                }
                if callee == "fs_write" {
                    if args.len() != 2 {
                        self.errors.push(Diagnostic::error(
                            format!("`fs_write` expects 2 arguments (path, content), found {}", args.len()),
                            expr.span,
                        ));
                    } else {
                        self.check_expr(&args[0], Some(&Type::Str));
                        self.check_expr(&args[1], Some(&Type::Str));
                    }
                    return Type::Bool;
                }
                if callee == "fs_read" {
                    if args.len() != 1 {
                        self.errors.push(Diagnostic::error(
                            format!("`fs_read` expects 1 argument (path), found {}", args.len()),
                            expr.span,
                        ));
                    } else {
                        self.check_expr(&args[0], Some(&Type::Str));
                    }
                    return Type::FustString;
                }
                if callee == "fs_list_dir" {
                    if args.len() != 1 {
                        self.errors.push(Diagnostic::error(
                            format!("`fs_list_dir` expects 1 argument (path), found {}", args.len()),
                            expr.span,
                        ));
                    } else {
                        self.check_expr(&args[0], Some(&Type::Str));
                    }
                    return Type::FustString;
                }
                if callee == "read_line" {
                    if !args.is_empty() {
                        self.errors.push(Diagnostic::error(
                            format!("`read_line` expects 0 arguments, found {}", args.len()),
                            expr.span,
                        ));
                    }
                    return Type::FustString;
                }
                if callee == "env_get" {
                    if args.len() != 1 {
                        self.errors.push(Diagnostic::error(
                            format!("`env_get` expects 1 argument (name), found {}", args.len()),
                            expr.span,
                        ));
                    } else {
                        self.check_expr(&args[0], Some(&Type::Str));
                    }
                    return Type::FustString;
                }
                if callee == "exec_status" {
                    if args.len() != 1 {
                        self.errors.push(Diagnostic::error(
                            format!("`exec_status` expects 1 argument (cmd), found {}", args.len()),
                            expr.span,
                        ));
                    } else {
                        self.check_expr(&args[0], Some(&Type::Str));
                    }
                    return Type::I32;
                }
                if callee == "arg_count" {
                    if !args.is_empty() {
                        self.errors.push(Diagnostic::error(
                            format!("`arg_count` expects 0 arguments, found {}", args.len()),
                            expr.span,
                        ));
                    }
                    return Type::I32;
                }
                if callee == "arg_get" {
                    if args.len() != 1 {
                        self.errors.push(Diagnostic::error(
                            format!("`arg_get` expects 1 argument (index), found {}", args.len()),
                            expr.span,
                        ));
                    } else {
                        self.check_expr(&args[0], Some(&Type::I32));
                    }
                    return Type::FustString;
                }
                if callee == "exec_line" {
                    if args.len() != 1 {
                        self.errors.push(Diagnostic::error(
                            format!("`exec_line` expects 1 argument (command line), found {}", args.len()),
                            expr.span,
                        ));
                    } else {
                        self.check_expr(&args[0], Some(&Type::Str));
                    }
                    return Type::I32;
                }
                if callee == "fb_init"
                    || callee == "fb_width"
                    || callee == "fb_height"
                    || callee == "fb_poll_key"
                    || callee == "fb_mouse_x"
                    || callee == "fb_mouse_y"
                    || callee == "fb_mouse_btn"
                {
                    if !args.is_empty() {
                        self.errors.push(Diagnostic::error(
                            format!("`{callee}` expects 0 arguments, found {}", args.len()),
                            expr.span,
                        ));
                    }
                    return Type::I32;
                }
                if callee == "fb_present" {
                    if !args.is_empty() {
                        self.errors.push(Diagnostic::error(
                            format!("`fb_present` expects 0 arguments, found {}", args.len()),
                            expr.span,
                        ));
                    }
                    return Type::Unit;
                }
                if callee == "fb_clear" || callee == "fb_sleep_ms" {
                    if args.len() != 1 {
                        self.errors.push(Diagnostic::error(
                            format!("`{callee}` expects 1 argument, found {}", args.len()),
                            expr.span,
                        ));
                    } else {
                        self.check_expr(&args[0], Some(&Type::I32));
                    }
                    return Type::Unit;
                }
                if callee == "sys_cpu_pct" || callee == "sys_mem_pct" {
                    return Type::I32;
                }
                if callee == "sys_uptime_str" || callee == "sys_getcwd" {
                    return Type::FustString;
                }
                if callee == "sys_spawn_pipe" {
                    if args.len() == 1 {
                        self.check_expr(&args[0], Some(&Type::Str));
                    }
                    return Type::FustString;
                }
                if callee == "sys_atoi" || callee == "sys_unlink" {
                    if args.len() == 1 {
                        self.check_expr(&args[0], Some(&Type::Str));
                    }
                    return Type::I32;
                }
                if callee == "sys_kill" {
                    if args.len() == 2 {
                        self.check_expr(&args[0], Some(&Type::I32));
                        self.check_expr(&args[1], Some(&Type::I32));
                    }
                    return Type::I32;
                }
                if callee == "sys_rename" {
                    if args.len() == 2 {
                        self.check_expr(&args[0], Some(&Type::Str));
                        self.check_expr(&args[1], Some(&Type::Str));
                    }
                    return Type::I32;
                }
                if callee == "fb_rect" {
                    if args.len() != 5 {
                        self.errors.push(Diagnostic::error(
                            format!("`fb_rect` expects 5 arguments (x, y, w, h, rgb), found {}", args.len()),
                            expr.span,
                        ));
                    } else {
                        for a in args {
                            self.check_expr(a, Some(&Type::I32));
                        }
                    }
                    return Type::Unit;
                }
                if callee == "fb_text" {
                    if args.len() != 4 {
                        self.errors.push(Diagnostic::error(
                            format!("`fb_text` expects 4 arguments (x, y, s, rgb), found {}", args.len()),
                            expr.span,
                        ));
                    } else {
                        self.check_expr(&args[0], Some(&Type::I32));
                        self.check_expr(&args[1], Some(&Type::I32));
                        self.check_expr(&args[2], Some(&Type::Str));
                        self.check_expr(&args[3], Some(&Type::I32));
                    }
                    return Type::Unit;
                }
                if callee == "thread_spawn" {
                    if args.is_empty() || args.len() > 2 {
                        self.errors.push(Diagnostic::error(
                            format!("`thread_spawn` expects 1 or 2 arguments, found {}", args.len()),
                            expr.span,
                        ));
                    } else {
                        let aty = self.check_expr(&args[0], None);
                        match &aty {
                            Type::FnRef(fname) => {
                                if args.len() == 1 {
                                    if let Some(fsig) = self.functions.get(fname) {
                                        if !fsig.params.is_empty() {
                                            self.errors.push(Diagnostic::error(
                                                format!("`{fname}` expects {} argument(s), pass an argument to `thread_spawn({fname}, arg)`", fsig.params.len()),
                                                args[0].span,
                                            ));
                                        }
                                    }
                                } else if args.len() == 2 {
                                    let expected_p = self
                                        .functions
                                        .get(fname)
                                        .and_then(|s| s.params.first())
                                        .map(|(_, t)| t.clone());
                                    let arg_ty = self.check_expr(&args[1], expected_p.as_ref());
                                    if let Some(ref ep) = expected_p {
                                        if arg_ty != Type::Unknown && *ep != Type::Unknown && arg_ty != *ep {
                                            self.errors.push(Diagnostic::error(
                                                format!("thread argument mismatch: expected `{}`, found `{}`", ep.display(), arg_ty.display()),
                                                args[1].span,
                                            ));
                                        }
                                    }
                                    if arg_ty != Type::Unknown && !self.is_send_type(&arg_ty) {
                                        self.errors.push(Diagnostic::error(
                                            format!("`{}` cannot be sent between threads safely (`Send` not satisfied)", arg_ty.display()),
                                            args[1].span,
                                        ));
                                    } else if arg_ty != Type::Unknown {
                                        self.spawned_arg_fns.insert(fname.clone(), arg_ty);
                                    }
                                }
                            }
                            Type::Unknown => {}
                            _ => {
                                self.errors.push(Diagnostic::error(
                                    format!("`thread_spawn` expects a function name, found `{}`", aty.display()),
                                    args[0].span,
                                ));
                            }
                        }
                    }
                    return Type::Thread;
                }
                let sig = match self.functions.get(callee).cloned() {
                    Some(s) => s,
                    None => {
                        self.errors.push(Diagnostic::error(
                            format!("cannot find function `{callee}` in this scope"),
                            expr.span,
                        ));
                        return Type::Unknown;
                    }
                };
                if args.len() != sig.params.len() {
                    self.errors.push(Diagnostic::error(
                        format!(
                            "function `{callee}` expects {} argument(s), found {}",
                            sig.params.len(),
                            args.len()
                        ),
                        expr.span,
                    ));
                }

                let mut subst: HashMap<String, Type> = HashMap::new();
                if !type_args.is_empty() {
                    if type_args.len() != sig.type_params.len() {
                        self.errors.push(Diagnostic::error(
                            format!(
                                "function `{callee}` expects {} generic argument(s), found {}",
                                sig.type_params.len(),
                                type_args.len()
                            ),
                            expr.span,
                        ));
                    }
                    for (tp, ta) in sig.type_params.iter().zip(type_args.iter()) {
                        subst.insert(tp.clone(), self.resolve_type(ta));
                    }
                }

                let mut inout_roots: HashSet<String> = HashSet::new();
                let mut read_roots: HashSet<String> = HashSet::new();
                for (arg, (is_inout, pty)) in args.iter().zip(sig.params.iter()) {
                    if let Some(aroot) = Self::root_var_of(arg) {
                        if *is_inout {
                            if inout_roots.contains(&aroot) {
                                self.errors.push(Diagnostic::error(
                                    format!("cannot borrow `{aroot}` as `inout` more than once at a time"),
                                    arg.span,
                                ));
                            } else if read_roots.contains(&aroot) {
                                self.errors.push(Diagnostic::error(
                                    format!("cannot borrow `{aroot}` as `inout` because it is also borrowed in this call"),
                                    arg.span,
                                ));
                            }
                            inout_roots.insert(aroot);
                        } else {
                            if inout_roots.contains(&aroot) {
                                self.errors.push(Diagnostic::error(
                                    format!("cannot use `{aroot}` while it is mutably borrowed as `inout` in this call"),
                                    arg.span,
                                ));
                            }
                            read_roots.insert(aroot);
                        }
                    }
                    let expected_arg = self.subst_type(pty, &subst);
                    let aty = if *is_inout {
                        self.check_lvalue(arg, false)
                    } else {
                        self.check_expr(arg, Some(&expected_arg))
                    };
                    self.unify(pty, &aty, &mut subst);
                    let expected_after = self.subst_type(pty, &subst);
                    if aty != Type::Unknown
                        && expected_after != Type::Unknown
                        && !matches!(expected_after, Type::Param(_))
                        && aty != expected_after
                    {
                        self.errors.push(Diagnostic::error(
                            format!(
                                "argument type mismatch: expected `{}`, found `{}`",
                                expected_after.display(),
                                aty.display()
                            ),
                            arg.span,
                        ));
                    }
                }

                if !sig.type_params.is_empty() {
                    let concrete_args: Vec<Type> = sig
                        .type_params
                        .iter()
                        .map(|tp| subst.get(tp).cloned().unwrap_or(Type::Unknown))
                        .collect();
                    if concrete_args
                        .iter()
                        .all(|t| !matches!(t, Type::Param(_) | Type::Unknown))
                    {
                        let mangled_args: Vec<String> =
                            concrete_args.iter().map(|t| t.mangle()).collect();
                        let key = format!("{callee}__G_{}", mangled_args.join("_"));
                        self.mono_fn_types.insert(key, concrete_args);
                    }
                }

                let ret_ty = self.subst_type(&sig.ret, &subst);
                self.register_concrete_type(&ret_ty);
                ret_ty
            }
            ExprKind::PathUnit { enum_name, variant } => {
                self.check_enum_ctor(enum_name, variant, &[], expected, expr.span)
            }
            ExprKind::PathCall {
                enum_name,
                variant,
                args,
            } => {
                if enum_name == "Mutex" && variant == "new" && args.len() == 1 {
                    let exp_inner = if let Some(Type::Mutex(t)) = expected {
                        Some((**t).clone())
                    } else {
                        None
                    };
                    let vty = self.check_expr(&args[0], exp_inner.as_ref());
                    let ty = Type::Mutex(Box::new(vty));
                    self.register_concrete_type(&ty);
                    return ty;
                }
                if enum_name == "Channel" && variant == "new" && args.is_empty() {
                    if let Some(Type::Channel(t)) = expected {
                        let ty = Type::Channel(t.clone());
                        self.register_concrete_type(&ty);
                        return ty;
                    }
                    let ty = Type::Channel(Box::new(Type::I64));
                    self.register_concrete_type(&ty);
                    return ty;
                }
                if enum_name == "HashMap" && variant == "new" && args.is_empty() {
                    if let Some(Type::HashMap(k, v)) = expected {
                        let ty = Type::HashMap(k.clone(), v.clone());
                        self.register_concrete_type(&ty);
                        return ty;
                    }
                    let ty = Type::HashMap(Box::new(Type::Str), Box::new(Type::I64));
                    self.register_concrete_type(&ty);
                    return ty;
                }
                if enum_name == "TcpListener" && variant == "bind" && args.len() == 2 {
                    self.check_expr(&args[0], Some(&Type::Str));
                    self.check_expr(&args[1], Some(&Type::I64));
                    return Type::TcpListener;
                }
                if enum_name == "TcpStream" && variant == "connect" && args.len() == 2 {
                    self.check_expr(&args[0], Some(&Type::Str));
                    self.check_expr(&args[1], Some(&Type::I64));
                    return Type::TcpStream;
                }
                if enum_name == "Vec" && variant == "new" && args.is_empty() {
                    if let Some(Type::Vec(elem)) = expected {
                        let ty = Type::Vec(elem.clone());
                        self.register_concrete_type(&ty);
                        return ty;
                    }
                    let ty = Type::Vec(Box::new(Type::I64));
                    self.register_concrete_type(&ty);
                    return ty;
                }
                if enum_name == "String" && variant == "new" && args.is_empty() {
                    return Type::FustString;
                }
                if enum_name == "String" && variant == "from" && args.len() == 1 {
                    let aty = self.check_expr(&args[0], Some(&Type::Str));
                    if aty != Type::Unknown && aty != Type::Str {
                        self.errors.push(Diagnostic::error(
                            format!("`String::from` expected `str`, found `{}`", aty.display()),
                            args[0].span,
                        ));
                    }
                    return Type::FustString;
                }
                self.check_enum_ctor(enum_name, variant, args, expected, expr.span)
            }
            ExprKind::Field { base, field } => {
                if let ExprKind::Ident(name) = &base.kind {
                    if let Some(v) = self.lookup_var(name).cloned() {
                        if v.moved {
                            self.errors.push(
                                Diagnostic::error(
                                    format!("use of moved value `{name}`"),
                                    base.span,
                                )
                                .with_note("value was moved earlier; mark struct/enum `copy` or pass via `inout`"),
                            );
                        }
                        self.record_type(base.span, &v.ty);
                        let fty = self.lookup_field_type(&v.ty, field, expr.span);
                        if !self.is_copy_type(&fty) && !v.moved {
                            self.mark_moved(name);
                        }
                        return fty;
                    }
                }
                let bty = self.check_expr(base, None);
                self.lookup_field_type(&bty, field, expr.span)
            }
            ExprKind::StructLit { name, fields } => {
                let Some(sinfo) = self.structs.get(name).cloned() else {
                    self.errors.push(Diagnostic::error(
                        format!("unknown struct `{name}`"),
                        expr.span,
                    ));
                    return Type::Unknown;
                };
                let mut subst = HashMap::new();
                if let Some(Type::Struct(en, eargs)) = expected {
                    if en == name && eargs.len() == sinfo.type_params.len() {
                        for (tp, ea) in sinfo.type_params.iter().zip(eargs.iter()) {
                            subst.insert(tp.clone(), ea.clone());
                        }
                    }
                }
                for (fname, fexpr) in fields {
                    let fty = self.check_expr(fexpr, None);
                    if let Some((_, expected_ft)) = sinfo.fields.iter().find(|(n, _)| n == fname) {
                        self.unify(expected_ft, &fty, &mut subst);
                        let resolved_ft = self.subst_type(expected_ft, &subst);
                        if fty != Type::Unknown
                            && resolved_ft != Type::Unknown
                            && !matches!(resolved_ft, Type::Param(_))
                            && fty != resolved_ft
                        {
                            self.errors.push(Diagnostic::error(
                                format!(
                                    "field `{fname}` expected `{}`, found `{}`",
                                    resolved_ft.display(),
                                    fty.display()
                                ),
                                fexpr.span,
                            ));
                        }
                    } else {
                        self.errors.push(Diagnostic::error(
                            format!("unknown field `{fname}` on struct `{name}`"),
                            fexpr.span,
                        ));
                    }
                }
                let args: Vec<Type> = sinfo
                    .type_params
                    .iter()
                    .map(|tp| subst.get(tp).cloned().unwrap_or(Type::Unknown))
                    .collect();
                let ty = Type::Struct(name.clone(), args);
                self.register_concrete_type(&ty);
                ty
            }
            ExprKind::If {
                cond,
                then_branch,
                else_branch,
            } => {
                let cty = self.check_expr(cond, Some(&Type::Bool));
                if cty != Type::Unknown && cty != Type::Bool {
                    self.errors.push(Diagnostic::error(
                        format!("`if` condition must be `bool`, found `{}`", cty.display()),
                        cond.span,
                    ));
                }
                let pre_moved: Vec<Vec<(String, bool)>> = self
                    .scopes
                    .iter()
                    .map(|s| s.iter().map(|(k, v)| (k.clone(), v.moved)).collect())
                    .collect();
                let tty = self.check_block(then_branch, expected);
                if let Some(eb) = else_branch {
                    let then_moved: Vec<Vec<(String, bool)>> = self
                        .scopes
                        .iter()
                        .map(|s| s.iter().map(|(k, v)| (k.clone(), v.moved)).collect())
                        .collect();
                    for (si, snap) in pre_moved.iter().enumerate() {
                        if let Some(scope) = self.scopes.get_mut(si) {
                            for (k, was_moved) in snap {
                                if let Some(v) = scope.get_mut(k) {
                                    v.moved = *was_moved;
                                }
                            }
                        }
                    }
                    let ety = self.check_block(eb, expected);
                    for (si, snap) in then_moved.iter().enumerate() {
                        if let Some(scope) = self.scopes.get_mut(si) {
                            for (k, moved_in_then) in snap {
                                if let Some(v) = scope.get_mut(k) {
                                    v.moved = *moved_in_then && v.moved;
                                }
                            }
                        }
                    }
                    if tty != Type::Unknown && ety != Type::Unknown && tty != ety {
                        self.errors.push(Diagnostic::error(
                            format!(
                                "`if` and `else` have incompatible types: `{}` vs `{}`",
                                tty.display(),
                                ety.display()
                            ),
                            expr.span,
                        ));
                    }
                    tty
                } else {
                    Type::Unit
                }
            }
            ExprKind::Match { scrutinee, arms } => {
                let sty = self.check_expr(scrutinee, None);
                self.check_match(scrutinee.span, &sty, arms, expected, expr.span)
            }
            ExprKind::Block(b) => self.check_block(b, expected),
        }
    }

    fn check_enum_ctor(
        &mut self,
        enum_name: &str,
        variant: &str,
        args: &[Expr],
        expected: Option<&Type>,
        span: Span,
    ) -> Type {
        let Some(einfo) = self.enums.get(enum_name).cloned() else {
            self.errors.push(Diagnostic::error(
                format!("unknown enum `{enum_name}`"),
                span,
            ));
            return Type::Unknown;
        };
        let Some((_, vfields)) = einfo.variants.iter().find(|(n, _)| n == variant).cloned() else {
            self.errors.push(Diagnostic::error(
                format!("unknown variant `{enum_name}::{variant}`"),
                span,
            ));
            return Type::Unknown;
        };
        if args.len() != vfields.len() {
            self.errors.push(Diagnostic::error(
                format!(
                    "variant `{enum_name}::{variant}` expects {} field(s), found {}",
                    vfields.len(),
                    args.len()
                ),
                span,
            ));
        }

        let mut subst = HashMap::new();
        if let Some(Type::Enum(en, eargs)) = expected {
            if en == enum_name && eargs.len() == einfo.type_params.len() {
                for (tp, ea) in einfo.type_params.iter().zip(eargs.iter()) {
                    subst.insert(tp.clone(), ea.clone());
                }
            }
        }

        for (arg, fty) in args.iter().zip(vfields.iter()) {
            let exp_f = self.subst_type(fty, &subst);
            let aty = self.check_expr(arg, Some(&exp_f));
            self.unify(fty, &aty, &mut subst);
            let resolved_f = self.subst_type(fty, &subst);
            if aty != Type::Unknown
                && resolved_f != Type::Unknown
                && !matches!(resolved_f, Type::Param(_))
                && aty != resolved_f
            {
                self.errors.push(Diagnostic::error(
                    format!(
                        "variant field type mismatch: expected `{}`, found `{}`",
                        resolved_f.display(),
                        aty.display()
                    ),
                    arg.span,
                ));
            }
        }

        let final_args: Vec<Type> = einfo
            .type_params
            .iter()
            .map(|tp| subst.get(tp).cloned().unwrap_or(Type::Unknown))
            .collect();
        let ty = Type::Enum(enum_name.to_string(), final_args);
        self.register_concrete_type(&ty);
        ty
    }

    fn snapshot_moved(&self) -> Vec<HashMap<String, bool>> {
        self.scopes
            .iter()
            .map(|s| s.iter().map(|(k, v)| (k.clone(), v.moved)).collect())
            .collect()
    }

    fn restore_moved(&mut self, snap: &[HashMap<String, bool>]) {
        for (scope, saved) in self.scopes.iter_mut().zip(snap.iter()) {
            for (k, v) in scope.iter_mut() {
                if let Some(&m) = saved.get(k) {
                    v.moved = m;
                }
            }
        }
    }

    fn merge_moved(&mut self, arm_snaps: &[Vec<HashMap<String, bool>>]) {
        for snap in arm_snaps {
            for (scope, saved) in self.scopes.iter_mut().zip(snap.iter()) {
                for (k, v) in scope.iter_mut() {
                    if saved.get(k).copied().unwrap_or(false) {
                        v.moved = true;
                    }
                }
            }
        }
    }

    fn check_match(
        &mut self,
        _scrutinee_span: Span,
        sty: &Type,
        arms: &[MatchArm],
        expected: Option<&Type>,
        match_span: Span,
    ) -> Type {
        let mut covered_variants: HashSet<String> = HashSet::new();
        let mut covered_true = false;
        let mut covered_false = false;
        let mut has_wildcard = false;
        let mut arm_ty: Option<Type> = None;
        let initial_moved = self.snapshot_moved();
        let mut arm_moved_snaps = Vec::new();

        for arm in arms {
            self.restore_moved(&initial_moved);
            self.push_scope();
            match &arm.pattern {
                Pattern::Wildcard(_) => {
                    has_wildcard = true;
                }
                Pattern::Ident(name, _) => {
                    if let Type::Enum(ename, _) = sty {
                        if let Some(einfo) = self.enums.get(ename) {
                            if einfo.variants.iter().any(|(vn, vf)| vn == name && vf.is_empty()) {
                                covered_variants.insert(name.clone());
                            } else {
                                has_wildcard = true;
                                self.insert_var(name.clone(), sty.clone(), false);
                            }
                        }
                    } else {
                        has_wildcard = true;
                        self.insert_var(name.clone(), sty.clone(), false);
                    }
                }
                Pattern::Int(_, pspan) => {
                    if *sty != Type::Unknown && !sty.is_int() {
                        self.errors.push(Diagnostic::error(
                            format!("mismatched pattern: expected `{}`, found integer", sty.display()),
                            *pspan,
                        ));
                    }
                }
                Pattern::Bool(b, pspan) => {
                    if *sty != Type::Unknown && *sty != Type::Bool {
                        self.errors.push(Diagnostic::error(
                            format!("mismatched pattern: expected `{}`, found `bool`", sty.display()),
                            *pspan,
                        ));
                    }
                    if *b {
                        covered_true = true;
                    } else {
                        covered_false = true;
                    }
                }
                Pattern::Variant {
                    enum_name,
                    variant,
                    bindings,
                    span: pspan,
                } => {
                    if let Type::Enum(ename, eargs) = sty {
                        if let Some(pat_en) = enum_name {
                            if pat_en != ename {
                                self.errors.push(Diagnostic::error(
                                    format!("expected enum `{ename}`, found `{pat_en}`"),
                                    *pspan,
                                ));
                            }
                        }
                        if let Some(einfo) = self.enums.get(ename).cloned() {
                            if let Some((_, vfields)) =
                                einfo.variants.iter().find(|(vn, _)| vn == variant)
                            {
                                covered_variants.insert(variant.clone());
                                if bindings.len() != vfields.len() {
                                    self.errors.push(Diagnostic::error(
                                        format!(
                                            "variant `{ename}::{variant}` has {} field(s), pattern binds {}",
                                            vfields.len(),
                                            bindings.len()
                                        ),
                                        *pspan,
                                    ));
                                }
                                let mut map = HashMap::new();
                                for (tp, ea) in einfo.type_params.iter().zip(eargs.iter()) {
                                    map.insert(tp.clone(), ea.clone());
                                }
                                for (bname, fty) in bindings.iter().zip(vfields.iter()) {
                                    let resolved = self.subst_type(fty, &map);
                                    self.insert_var(bname.clone(), resolved, false);
                                }
                            } else {
                                self.errors.push(Diagnostic::error(
                                    format!("unknown variant `{ename}::{variant}`"),
                                    *pspan,
                                ));
                            }
                        }
                    } else if *sty != Type::Unknown {
                        self.errors.push(Diagnostic::error(
                            format!("cannot match variant `{variant}` against `{}`", sty.display()),
                            *pspan,
                        ));
                    }
                }
            }

            let body_ty = self.check_expr(&arm.body, expected);
            if let Some(prev) = &arm_ty {
                if *prev != Type::Unknown && body_ty != Type::Unknown && *prev != body_ty {
                    self.errors.push(Diagnostic::error(
                        format!(
                            "`match` arms have incompatible types: `{}` vs `{}`",
                            prev.display(),
                            body_ty.display()
                        ),
                        arm.span,
                    ));
                }
            } else {
                arm_ty = Some(body_ty);
            }
            self.pop_scope();
            arm_moved_snaps.push(self.snapshot_moved());
        }
        self.merge_moved(&arm_moved_snaps);

        if !has_wildcard {
            match sty {
                Type::Enum(ename, _) => {
                    if let Some(einfo) = self.enums.get(ename) {
                        let missing: Vec<&str> = einfo
                            .variants
                            .iter()
                            .map(|(vn, _)| vn.as_str())
                            .filter(|vn| !covered_variants.contains(*vn))
                            .collect();
                        if !missing.is_empty() {
                            self.errors.push(Diagnostic::error(
                                format!(
                                    "non-exhaustive patterns: missing variant(s) `{}`",
                                    missing.join("`, `")
                                ),
                                match_span,
                            ));
                        }
                    }
                }
                Type::Bool => {
                    if !(covered_true && covered_false) {
                        self.errors.push(Diagnostic::error(
                            "non-exhaustive `match` on `bool`: cover both `true` and `false` or add `_`",
                            match_span,
                        ));
                    }
                }
                Type::Unknown => {}
                _ => {
                    self.errors.push(Diagnostic::error(
                        format!("non-exhaustive `match` on `{}`: add a `_` wildcard arm", sty.display()),
                        match_span,
                    ));
                }
            }
        }

        arm_ty.unwrap_or(Type::Unit)
    }
}
