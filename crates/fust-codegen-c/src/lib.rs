use std::collections::HashMap;
use std::fmt::Write;
use fust_ast::*;
use fust_diagnostics::Span;
use fust_typeck::{CheckedProgram, Type};

pub fn emit_c(program: &Program, checked: &CheckedProgram) -> String {
    let mut cg = Codegen {
        out: String::new(),
        checked,
        locals: Vec::new(),
        inout_vars: Vec::new(),
        drop_scopes: Vec::new(),
        loop_drop_depth: Vec::new(),
        type_subst: HashMap::new(),
        current_self_ty: None,
        tmp_counter: 0,
    };
    cg.emit_program(program);
    cg.out
}

struct Codegen<'a> {
    out: String,
    checked: &'a CheckedProgram,
    locals: Vec<HashMap<String, Type>>,
    inout_vars: Vec<HashMap<String, bool>>,
    drop_scopes: Vec<Vec<(String, Type)>>,
    loop_drop_depth: Vec<usize>,
    type_subst: HashMap<String, Type>,
    current_self_ty: Option<Type>,
    tmp_counter: usize,
}

impl<'a> Codegen<'a> {
    fn next_tmp(&mut self) -> String {
        self.tmp_counter += 1;
        format!("_fust_tmp_{}", self.tmp_counter)
    }

    fn push_scope(&mut self) {
        self.locals.push(HashMap::new());
        self.inout_vars.push(HashMap::new());
        self.drop_scopes.push(Vec::new());
    }

    fn pop_scope(&mut self) {
        self.locals.pop();
        self.inout_vars.pop();
        self.drop_scopes.pop();
    }

    fn is_droppable(ty: &Type) -> bool {
        matches!(
            ty,
            Type::FustString
                | Type::Vec(_)
                | Type::HashMap(_, _)
                | Type::TcpListener
                | Type::TcpStream
                | Type::Mutex(_)
                | Type::Channel(_)
        )
    }

    fn register_drop(&mut self, name: &str, ty: &Type) {
        if Self::is_droppable(ty) {
            if let Some(ds) = self.drop_scopes.last_mut() {
                ds.push((name.to_string(), ty.clone()));
            }
        }
    }

    fn emit_drop_var(&mut self, name: &str, ty: &Type, level: usize) {
        self.indent(level);
        match ty {
            Type::FustString => {
                let _ = writeln!(self.out, "fust_string_free(&({name}));");
            }
            Type::Vec(_) | Type::HashMap(_, _) | Type::Mutex(_) | Type::Channel(_) => {
                let mangled = ty.mangle();
                let _ = writeln!(self.out, "fust_{mangled}_free(&({name}));");
            }
            Type::TcpListener => {
                let _ = writeln!(self.out, "fust_tcp_listener_close(&({name}));");
            }
            Type::TcpStream => {
                let _ = writeln!(self.out, "fust_tcp_stream_close(&({name}));");
            }
            _ => {}
        }
    }

    fn emit_drops_top(&mut self, level: usize) {
        if let Some(vars) = self.drop_scopes.last().cloned() {
            for (name, ty) in vars.into_iter().rev() {
                self.emit_drop_var(&name, &ty, level);
            }
        }
    }

    fn emit_drops_since(&mut self, from_depth: usize, level: usize) {
        let scopes: Vec<Vec<(String, Type)>> = self
            .drop_scopes
            .iter()
            .skip(from_depth)
            .cloned()
            .collect();
        for scope in scopes.into_iter().rev() {
            for (name, ty) in scope.into_iter().rev() {
                self.emit_drop_var(&name, &ty, level);
            }
        }
    }

    fn set_local(&mut self, name: &str, ty: Type, is_inout: bool) {
        if let Some(m) = self.locals.last_mut() {
            m.insert(name.to_string(), ty);
        }
        if let Some(m) = self.inout_vars.last_mut() {
            m.insert(name.to_string(), is_inout);
        }
    }

    fn lookup_local(&self, name: &str) -> Option<&Type> {
        for m in self.locals.iter().rev() {
            if let Some(t) = m.get(name) {
                return Some(t);
            }
        }
        None
    }

    fn is_inout_var(&self, name: &str) -> bool {
        for m in self.inout_vars.iter().rev() {
            if let Some(&b) = m.get(name) {
                return b;
            }
        }
        false
    }

    fn subst(&self, ty: &Type) -> Type {
        match ty {
            Type::Param(p) => self.type_subst.get(p).cloned().unwrap_or_else(|| ty.clone()),
            Type::Array(elem, len) => Type::Array(Box::new(self.subst(elem)), *len),
            Type::Struct(n, args) => {
                Type::Struct(n.clone(), args.iter().map(|a| self.subst(a)).collect())
            }
            Type::Enum(n, args) => {
                Type::Enum(n.clone(), args.iter().map(|a| self.subst(a)).collect())
            }
            _ => ty.clone(),
        }
    }

    fn expr_type(&self, span: Span, fallback_expr: &Expr) -> Type {
        if let Some(t) = self.checked.expr_types.get(&(span.start, span.end)) {
            let sub = self.subst(t);
            if !matches!(sub, Type::Unknown | Type::Param(_)) {
                return sub;
            }
        }
        self.infer_expr_type(fallback_expr)
    }

    fn c_type(&self, ty: &Type) -> String {
        let ty = self.subst(ty);
        match &ty {
            Type::I64 => "int64_t".into(),
            Type::I32 => "int32_t".into(),
            Type::U64 => "uint64_t".into(),
            Type::U32 => "uint32_t".into(),
            Type::F64 => "double".into(),
            Type::F32 => "float".into(),
            Type::Bool => "bool".into(),
            Type::Str => "const char*".into(),
            Type::Unit => "void".into(),
            Type::FustString => "FustString".into(),
            Type::Thread => "FustThread".into(),
            Type::TcpListener => "FustTcpListener".into(),
            Type::TcpStream => "FustTcpStream".into(),
            Type::Array(_, _)
            | Type::Vec(_)
            | Type::Slice(_)
            | Type::HashMap(_, _)
            | Type::Mutex(_)
            | Type::Channel(_)
            | Type::Struct(_, _)
            | Type::Enum(_, _) => {
                format!("fust_{}", ty.mangle())
            }
            Type::FnRef(_) => "void*".into(),
            Type::Param(p) => format!("/* param {p} */ int64_t"),
            Type::Unknown => "int64_t".into(),
        }
    }

    fn resolve_ast_type(&self, te: &TypeExpr) -> Type {
        match te {
            TypeExpr::Unit(_) => Type::Unit,
            TypeExpr::Array { elem, len, .. } => {
                Type::Array(Box::new(self.resolve_ast_type(elem)), *len)
            }
            TypeExpr::Named { name, args, .. } => {
                if name == "Self" {
                    if let Some(st) = &self.current_self_ty {
                        return st.clone();
                    }
                }
                if args.is_empty() {
                    if let Some(sub) = self.type_subst.get(name) {
                        return sub.clone();
                    }
                }
                let rargs: Vec<Type> = args.iter().map(|a| self.resolve_ast_type(a)).collect();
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
                    "Mutex" if rargs.len() == 1 => {
                        Type::Mutex(Box::new(rargs.into_iter().next().unwrap()))
                    }
                    "Channel" if rargs.len() == 1 => {
                        Type::Channel(Box::new(rargs.into_iter().next().unwrap()))
                    }
                    "HashMap" if rargs.len() == 2 => {
                        let mut it = rargs.into_iter();
                        Type::HashMap(Box::new(it.next().unwrap()), Box::new(it.next().unwrap()))
                    }
                    "Vec" if rargs.len() == 1 => {
                        Type::Vec(Box::new(rargs.into_iter().next().unwrap()))
                    }
                    "Slice" if rargs.len() == 1 => {
                        Type::Slice(Box::new(rargs.into_iter().next().unwrap()))
                    }
                    _ if self.checked.structs.contains_key(name) => {
                        Type::Struct(name.clone(), rargs)
                    }
                    _ if self.checked.enums.contains_key(name) => Type::Enum(name.clone(), rargs),
                    _ => Type::Unknown,
                }
            }
        }
    }

    fn emit_program(&mut self, program: &Program) {
        self.out.push_str(
            "// Generated by Fust Compiler (fust-codegen-c)\n\
             #include <stdio.h>\n\
             #include <stdint.h>\n\
             #include <stdbool.h>\n\
             #include <stdlib.h>\n\
             #include <string.h>\n\
             #include <stdatomic.h>\n\
             #include <pthread.h>\n\
             #include <sys/socket.h>\n\
             #include <netinet/in.h>\n\
             #include <arpa/inet.h>\n\
             #include <unistd.h>\n\
             #include <inttypes.h>\n\
             #include <dirent.h>\n\
             #include <fcntl.h>\n\
             #include <sys/ioctl.h>\n\
             #include <sys/mman.h>\n\
             #include <linux/fb.h>\n\
             #include <termios.h>\n\
             #include <errno.h>\n\n\
             #if defined(__clang__) && defined(__has_attribute)\n\
             #  if __has_attribute(musttail)\n\
             #    define FUST_MUSTTAIL __attribute__((musttail))\n\
             #  else\n\
             #    define FUST_MUSTTAIL\n\
             #  endif\n\
             #else\n\
             #  define FUST_MUSTTAIL\n\
             #endif\n\n\
             typedef struct {\n\
                 uint8_t* base;\n\
                 size_t cap;\n\
                 size_t used;\n\
             } FustArena;\n\n\
             static inline FustArena fust_arena_new(size_t cap) {\n\
                 return (FustArena){ (uint8_t*)malloc(cap), cap, 0 };\n\
             }\n\
             static inline void* fust_arena_alloc(FustArena* restrict a, size_t size) {\n\
                 size_t aligned = (size + 7) & ~(size_t)7;\n\
                 if (a->used + aligned > a->cap) abort();\n\
                 void* ptr = a->base + a->used;\n\
                 a->used += aligned;\n\
                 return ptr;\n\
             }\n\
             static inline void fust_arena_free(FustArena* a) {\n\
                 free(a->base);\n\
                 a->base = NULL;\n\
             }\n\n\
             static inline int64_t fust_bounds_check(int64_t idx, int64_t len) {\n\
                 if ((uint64_t)idx >= (uint64_t)len) {\n\
                     fprintf(stderr, \"panic: index out of bounds: len=%\" PRId64 \", idx=%\" PRId64 \"\\n\", len, idx);\n\
                     abort();\n\
                 }\n\
                 return idx;\n\
             }\n\n\
             typedef struct {\n\
                 char* data;\n\
                 int64_t len;\n\
                 int64_t cap;\n\
             } FustString;\n\n\
             static inline FustString fust_string_new(void) {\n\
                 char* p = (char*)malloc(16);\n\
                 p[0] = '\\0';\n\
                 return (FustString){ p, 0, 16 };\n\
             }\n\
             static inline FustString fust_string_from(const char* s) {\n\
                 int64_t n = (int64_t)strlen(s);\n\
                 int64_t cap = n + 16;\n\
                 char* p = (char*)malloc((size_t)cap);\n\
                 memcpy(p, s, (size_t)n + 1);\n\
                 return (FustString){ p, n, cap };\n\
             }\n\
             static inline void fust_string_push_str(FustString* s, const char* add) {\n\
                 int64_t alen = (int64_t)strlen(add);\n\
                 if (s->len + alen + 1 > s->cap) {\n\
                     while (s->len + alen + 1 > s->cap) s->cap *= 2;\n\
                     s->data = (char*)realloc(s->data, (size_t)s->cap);\n\
                 }\n\
                 memcpy(s->data + s->len, add, (size_t)alen + 1);\n\
                 s->len += alen;\n\
             }\n\
             static inline bool fust_string_eq(FustString s, const char* other) {\n\
                 return strcmp(s.data, other) == 0;\n\
             }\n\
             static inline void fust_string_free(FustString* s) {\n\
                 if (s->data) { free(s->data); s->data = NULL; }\n\
                 s->len = 0;\n\
             }\n\
             static inline FustString fust_string_move(FustString* s) {\n\
                 FustString _t = *s;\n\
                 s->data = NULL;\n\
                 s->len = 0;\n\
                 return _t;\n\
             }\n\n\
             static inline bool fust_string_starts_with(FustString s, const char* prefix) {\n\
                 size_t plen = strlen(prefix);\n\
                 return (size_t)s.len >= plen && strncmp(s.data, prefix, plen) == 0;\n\
             }\n\
             static inline FustString fust_string_slice(FustString s, int64_t start, int64_t end) {\n\
                 if (start < 0) start = 0;\n\
                 if (end > s.len) end = s.len;\n\
                 if (start >= end) return fust_string_new();\n\
                 int64_t n = end - start;\n\
                 char* buf = (char*)malloc((size_t)n + 1);\n\
                 memcpy(buf, s.data + start, (size_t)n);\n\
                 buf[n] = '\\0';\n\
                 return (FustString){ buf, n, n + 1 };\n\
             }\n\
             static inline bool fust_fs_write(const char* path, const char* content) {\n\
                 FILE* f = fopen(path, \"wb\");\n\
                 if (!f) return false;\n\
                 size_t n = strlen(content);\n\
                 size_t w = fwrite(content, 1, n, f);\n\
                 fclose(f);\n\
                 return w == n;\n\
             }\n\
             static inline FustString fust_fs_read(const char* path) {\n\
                 FILE* f = fopen(path, \"rb\");\n\
                 if (!f) return fust_string_new();\n\
                 size_t cap = 4096, len = 0;\n\
                 char* buf = (char*)malloc(cap);\n\
                 for (;;) {\n\
                     if (len + 2048 > cap) { cap *= 2; buf = (char*)realloc(buf, cap); }\n\
                     size_t r = fread(buf + len, 1, 2048, f);\n\
                     len += r;\n\
                     if (r < 2048) break;\n\
                 }\n\
                 buf[len] = '\\0';\n\
                 fclose(f);\n\
                 return (FustString){ buf, (int64_t)len, (int64_t)cap };\n\
             }\n\
             static inline FustString fust_fs_list_dir(const char* path) {\n\
                 DIR* d = opendir(path && *path ? path : \".\");\n\
                 if (!d) return fust_string_new();\n\
                 FustString out = fust_string_new();\n\
                 struct dirent* ent;\n\
                 while ((ent = readdir(d)) != NULL) {\n\
                     if (strcmp(ent->d_name, \".\") == 0 || strcmp(ent->d_name, \"..\") == 0) continue;\n\
                     fust_string_push_str(&out, ent->d_name);\n\
                     fust_string_push_str(&out, \"\\n\");\n\
                 }\n\
                 closedir(d);\n\
                 return out;\n\
             }\n\
             static int _fust_argc = 0;\n\
             static char** _fust_argv = NULL;\n\
             static inline int32_t fust_arg_count(void) { return (int32_t)_fust_argc; }\n\
             static inline FustString fust_arg_get(int32_t idx) {\n\
                 if (idx < 0 || idx >= _fust_argc || !_fust_argv[idx]) return fust_string_new();\n\
                 return fust_string_from(_fust_argv[idx]);\n\
             }\n\
             static inline FustString fust_read_line(void) {\n\
                 char tmp[4096];\n\
                 fflush(stdout);\n\
                 if (!fgets(tmp, sizeof(tmp), stdin)) return fust_string_new();\n\
                 size_t n = strlen(tmp);\n\
                 while (n > 0 && (tmp[n - 1] == '\\n' || tmp[n - 1] == '\\r')) { tmp[--n] = '\\0'; }\n\
                 return fust_string_from(tmp);\n\
             }\n\
             static inline FustString fust_env_get(const char* name) {\n\
                 const char* v = (name && *name) ? getenv(name) : NULL;\n\
                 return v ? fust_string_from(v) : fust_string_new();\n\
             }\n\
             static inline int32_t fust_exec_status(const char* cmd) {\n\
                 if (!cmd || !*cmd) return 0;\n\
                 int rc = system(cmd);\n\
                 return (rc == -1) ? -1 : ((rc >> 8) & 0xff);\n\
             }\n\
             extern int waitpid(int pid, int* status, int options);\n\
             static inline int32_t fust_exec_line(const char* line) {\n\
                 if (!line || !*line) return 0;\n\
                 char buf[4096];\n\
                 strncpy(buf, line, sizeof(buf) - 1);\n\
                 buf[sizeof(buf) - 1] = '\\0';\n\
                 char* argv[64];\n\
                 int argc = 0;\n\
                 char* p = buf;\n\
                 while (*p && argc < 63) {\n\
                     while (*p == ' ' || *p == '\\t') p++;\n\
                     if (!*p) break;\n\
                     argv[argc++] = p;\n\
                     while (*p && *p != ' ' && *p != '\\t') p++;\n\
                     if (*p) { *p = '\\0'; p++; }\n\
                 }\n\
                 argv[argc] = NULL;\n\
                 if (argc == 0) return 0;\n\
                 int pid = fork();\n\
                 if (pid == 0) {\n\
                     execvp(argv[0], argv);\n\
                     _exit(127);\n\
                 }\n\
                 if (pid < 0) return -1;\n\
                 int st = 0;\n\
                 waitpid(pid, &st, 0);\n\
                 return (int32_t)((st >> 8) & 0xff);\n\
             }\n\n\
             static int _fust_fb_fd = -1;\n\
             static uint8_t* _fust_fb_ptr = NULL;\n\
             static size_t _fust_fb_map_len = 0;\n\
             static uint32_t* _fust_fb_back = NULL;\n\
             static int32_t _fust_fb_w = 0;\n\
             static int32_t _fust_fb_h = 0;\n\
             static int32_t _fust_fb_bpp = 32;\n\
             static uint32_t _fust_fb_stride = 0;\n\
             static int _fust_mouse_fd = -1;\n\
             static int32_t _fust_mouse_x = 0;\n\
             static int32_t _fust_mouse_y = 0;\n\
             static int32_t _fust_mouse_btn = 0;\n\
             static int _fust_stdin_raw = 0;\n\
             static struct termios _fust_orig_termios;\n\
             static void _fust_restore_stdin(void) {\n\
                 if (_fust_stdin_raw == 1) {\n\
                     tcsetattr(STDIN_FILENO, TCSANOW, &_fust_orig_termios);\n\
                 }\n\
             }\n\
             static inline void _fust_init_stdin(void) {\n\
                 if (_fust_stdin_raw) return;\n\
                 if (isatty(STDIN_FILENO) && tcgetattr(STDIN_FILENO, &_fust_orig_termios) == 0) {\n\
                     struct termios raw = _fust_orig_termios;\n\
                     raw.c_lflag &= (tcflag_t)~(ICANON | ECHO);\n\
                     raw.c_cc[VMIN] = 0;\n\
                     raw.c_cc[VTIME] = 0;\n\
                     tcsetattr(STDIN_FILENO, TCSANOW, &raw);\n\
                     atexit(_fust_restore_stdin);\n\
                     _fust_stdin_raw = 1;\n\
                 } else {\n\
                     _fust_stdin_raw = 2;\n\
                 }\n\
                 int flags = fcntl(STDIN_FILENO, F_GETFL, 0);\n\
                 if (flags >= 0) fcntl(STDIN_FILENO, F_SETFL, flags | O_NONBLOCK);\n\
             }\n\
             static inline int32_t fust_fb_init(void) {\n\
                 int fd = open(\"/dev/fb0\", O_RDWR);\n\
                 if (fd < 0) return -1;\n\
                 struct fb_var_screeninfo vinfo;\n\
                 if (ioctl(fd, FBIOGET_VSCREENINFO, &vinfo) < 0) { close(fd); return -1; }\n\
                 int32_t w = (int32_t)vinfo.xres;\n\
                 int32_t h = (int32_t)vinfo.yres;\n\
                 int32_t bpp = (int32_t)vinfo.bits_per_pixel;\n\
                 if (w <= 0 || h <= 0 || bpp <= 0) { close(fd); return -1; }\n\
                 struct fb_fix_screeninfo finfo;\n\
                 uint32_t stride = (uint32_t)(w * ((bpp + 7) / 8));\n\
                 if (ioctl(fd, FBIOGET_FSCREENINFO, &finfo) == 0 && finfo.line_length > 0) {\n\
                     stride = finfo.line_length;\n\
                 }\n\
                 size_t map_len = (size_t)stride * (size_t)h;\n\
                 void* mapped = mmap(NULL, map_len, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);\n\
                 if (mapped == MAP_FAILED) { close(fd); return -1; }\n\
                 uint32_t* back = (uint32_t*)calloc((size_t)w * (size_t)h, sizeof(uint32_t));\n\
                 if (!back) { munmap(mapped, map_len); close(fd); return -1; }\n\
                 _fust_fb_fd = fd;\n\
                 _fust_fb_ptr = (uint8_t*)mapped;\n\
                 _fust_fb_map_len = map_len;\n\
                 _fust_fb_back = back;\n\
                 _fust_fb_w = w;\n\
                 _fust_fb_h = h;\n\
                 _fust_fb_bpp = bpp;\n\
                 _fust_fb_stride = stride;\n\
                 _fust_mouse_x = w / 2;\n\
                 _fust_mouse_y = h / 2;\n\
                 _fust_mouse_btn = 0;\n\
                 _fust_mouse_fd = open(\"/dev/input/mice\", O_RDONLY | O_NONBLOCK);\n\
                 _fust_init_stdin();\n\
                 return 0;\n\
             }\n\
             static inline int32_t fust_fb_width(void) { return _fust_fb_w; }\n\
             static inline int32_t fust_fb_height(void) { return _fust_fb_h; }\n\
             static inline void fust_fb_clear(int32_t rgb) {\n\
                 if (!_fust_fb_back) return;\n\
                 uint32_t c = (uint32_t)rgb;\n\
                 size_t n = (size_t)_fust_fb_w * (size_t)_fust_fb_h;\n\
                 for (size_t i = 0; i < n; ++i) _fust_fb_back[i] = c;\n\
             }\n\
             static inline void fust_fb_rect(int32_t x, int32_t y, int32_t w, int32_t h, int32_t rgb) {\n\
                 if (!_fust_fb_back || w <= 0 || h <= 0) return;\n\
                 int32_t x0 = x < 0 ? 0 : x;\n\
                 int32_t y0 = y < 0 ? 0 : y;\n\
                 int32_t x1 = x + w; if (x1 > _fust_fb_w) x1 = _fust_fb_w;\n\
                 int32_t y1 = y + h; if (y1 > _fust_fb_h) y1 = _fust_fb_h;\n\
                 if (x0 >= x1 || y0 >= y1) return;\n\
                 uint32_t c = (uint32_t)rgb;\n\
                 for (int32_t py = y0; py < y1; ++py) {\n\
                     uint32_t* row = _fust_fb_back + (size_t)py * (size_t)_fust_fb_w;\n\
                     for (int32_t px = x0; px < x1; ++px) row[px] = c;\n\
                 }\n\
             }\n\
             static const uint8_t _fust_font8x8[95][8] = {\n\
                 {0x00,0x00,0x00,0x00,0x00,0x00,0x00,0x00},\n\
                 {0x18,0x18,0x18,0x18,0x18,0x00,0x18,0x00},\n\
                 {0x66,0x66,0x24,0x00,0x00,0x00,0x00,0x00},\n\
                 {0x6C,0x6C,0xFE,0x6C,0xFE,0x6C,0x6C,0x00},\n\
                 {0x18,0x3E,0x60,0x3C,0x06,0x7C,0x18,0x00},\n\
                 {0x00,0xC6,0xCC,0x18,0x30,0x66,0xC6,0x00},\n\
                 {0x38,0x6C,0x38,0x76,0xDC,0xCC,0x76,0x00},\n\
                 {0x18,0x18,0x30,0x00,0x00,0x00,0x00,0x00},\n\
                 {0x0C,0x18,0x30,0x30,0x30,0x18,0x0C,0x00},\n\
                 {0x30,0x18,0x0C,0x0C,0x0C,0x18,0x30,0x00},\n\
                 {0x00,0x66,0x3C,0xFF,0x3C,0x66,0x00,0x00},\n\
                 {0x00,0x18,0x18,0x7E,0x18,0x18,0x00,0x00},\n\
                 {0x00,0x00,0x00,0x00,0x00,0x18,0x18,0x30},\n\
                 {0x00,0x00,0x00,0x7E,0x00,0x00,0x00,0x00},\n\
                 {0x00,0x00,0x00,0x00,0x00,0x18,0x18,0x00},\n\
                 {0x06,0x0C,0x18,0x30,0x60,0xC0,0x80,0x00},\n\
                 {0x7C,0xC6,0xCE,0xD6,0xE6,0xC6,0x7C,0x00},\n\
                 {0x18,0x38,0x18,0x18,0x18,0x18,0x7E,0x00},\n\
                 {0x7C,0xC6,0x06,0x1C,0x30,0x60,0xFE,0x00},\n\
                 {0x7C,0xC6,0x06,0x3C,0x06,0xC6,0x7C,0x00},\n\
                 {0x1C,0x3C,0x6C,0xCC,0xFE,0x0C,0x0C,0x00},\n\
                 {0xFE,0xC0,0xFC,0x06,0x06,0xC6,0x7C,0x00},\n\
                 {0x3C,0x60,0xC0,0xFC,0xC6,0xC6,0x7C,0x00},\n\
                 {0xFE,0xC6,0x0C,0x18,0x30,0x30,0x30,0x00},\n\
                 {0x7C,0xC6,0xC6,0x7C,0xC6,0xC6,0x7C,0x00},\n\
                 {0x7C,0xC6,0xC6,0x7E,0x06,0x0C,0x78,0x00},\n\
                 {0x00,0x18,0x18,0x00,0x00,0x18,0x18,0x00},\n\
                 {0x00,0x18,0x18,0x00,0x00,0x18,0x18,0x30},\n\
                 {0x0C,0x18,0x30,0x60,0x30,0x18,0x0C,0x00},\n\
                 {0x00,0x00,0x7E,0x00,0x7E,0x00,0x00,0x00},\n\
                 {0x60,0x30,0x18,0x0C,0x18,0x30,0x60,0x00},\n\
                 {0x7C,0xC6,0x0C,0x18,0x18,0x00,0x18,0x00},\n\
                 {0x7C,0xC6,0xDE,0xDE,0xDC,0xC0,0x7C,0x00},\n\
                 {0x38,0x6C,0xC6,0xC6,0xFE,0xC6,0xC6,0x00},\n\
                 {0xFC,0xC6,0xC6,0xFC,0xC6,0xC6,0xFC,0x00},\n\
                 {0x7C,0xC6,0xC0,0xC0,0xC0,0xC6,0x7C,0x00},\n\
                 {0xF8,0xCC,0xC6,0xC6,0xC6,0xCC,0xF8,0x00},\n\
                 {0xFE,0xC0,0xC0,0xF8,0xC0,0xC0,0xFE,0x00},\n\
                 {0xFE,0xC0,0xC0,0xF8,0xC0,0xC0,0xC0,0x00},\n\
                 {0x7C,0xC6,0xC0,0xCE,0xC6,0xC6,0x7E,0x00},\n\
                 {0xC6,0xC6,0xC6,0xFE,0xC6,0xC6,0xC6,0x00},\n\
                 {0x7E,0x18,0x18,0x18,0x18,0x18,0x7E,0x00},\n\
                 {0x06,0x06,0x06,0x06,0xC6,0xC6,0x7C,0x00},\n\
                 {0xC6,0xCC,0xD8,0xF0,0xD8,0xCC,0xC6,0x00},\n\
                 {0xC0,0xC0,0xC0,0xC0,0xC0,0xC0,0xFE,0x00},\n\
                 {0xC6,0xEE,0xFE,0xD6,0xC6,0xC6,0xC6,0x00},\n\
                 {0xC6,0xE6,0xF6,0xDE,0xCE,0xC6,0xC6,0x00},\n\
                 {0x7C,0xC6,0xC6,0xC6,0xC6,0xC6,0x7C,0x00},\n\
                 {0xFC,0xC6,0xC6,0xFC,0xC0,0xC0,0xC0,0x00},\n\
                 {0x7C,0xC6,0xC6,0xC6,0xD6,0xDC,0x76,0x00},\n\
                 {0xFC,0xC6,0xC6,0xFC,0xD8,0xCC,0xC6,0x00},\n\
                 {0x7C,0xC6,0xC0,0x7C,0x06,0xC6,0x7C,0x00},\n\
                 {0xFE,0x18,0x18,0x18,0x18,0x18,0x18,0x00},\n\
                 {0xC6,0xC6,0xC6,0xC6,0xC6,0xC6,0x7C,0x00},\n\
                 {0xC6,0xC6,0xC6,0xC6,0x6C,0x38,0x10,0x00},\n\
                 {0xC6,0xC6,0xC6,0xD6,0xFE,0xEE,0xC6,0x00},\n\
                 {0xC6,0x6C,0x38,0x38,0x6C,0xC6,0xC6,0x00},\n\
                 {0xC6,0xC6,0x6C,0x38,0x18,0x18,0x18,0x00},\n\
                 {0xFE,0x06,0x0C,0x18,0x30,0x60,0xFE,0x00},\n\
                 {0x3C,0x30,0x30,0x30,0x30,0x30,0x3C,0x00},\n\
                 {0xC0,0x60,0x30,0x18,0x0C,0x06,0x02,0x00},\n\
                 {0x3C,0x0C,0x0C,0x0C,0x0C,0x0C,0x3C,0x00},\n\
                 {0x10,0x38,0x6C,0xC6,0x00,0x00,0x00,0x00},\n\
                 {0x00,0x00,0x00,0x00,0x00,0x00,0x00,0xFE},\n\
                 {0x30,0x18,0x0C,0x00,0x00,0x00,0x00,0x00},\n\
                 {0x00,0x00,0x78,0x0C,0x7C,0xCC,0x76,0x00},\n\
                 {0xC0,0xC0,0xFC,0xC6,0xC6,0xC6,0xFC,0x00},\n\
                 {0x00,0x00,0x7C,0xC6,0xC0,0xC6,0x7C,0x00},\n\
                 {0x0C,0x0C,0x7C,0xCC,0xCC,0xCC,0x7E,0x00},\n\
                 {0x00,0x00,0x7C,0xC6,0xFE,0xC0,0x7C,0x00},\n\
                 {0x38,0x6C,0x60,0xF0,0x60,0x60,0x60,0x00},\n\
                 {0x00,0x00,0x76,0xCC,0xCC,0x7C,0x0C,0x78},\n\
                 {0xC0,0xC0,0xDC,0xE6,0xC6,0xC6,0xC6,0x00},\n\
                 {0x18,0x00,0x38,0x18,0x18,0x18,0x3C,0x00},\n\
                 {0x06,0x00,0x0E,0x06,0x06,0xC6,0xC6,0x7C},\n\
                 {0xC0,0xC0,0xCC,0xD8,0xF0,0xD8,0xCC,0x00},\n\
                 {0x38,0x18,0x18,0x18,0x18,0x18,0x3C,0x00},\n\
                 {0x00,0x00,0xEC,0xFE,0xD6,0xC6,0xC6,0x00},\n\
                 {0x00,0x00,0xDC,0xE6,0xC6,0xC6,0xC6,0x00},\n\
                 {0x00,0x00,0x7C,0xC6,0xC6,0xC6,0x7C,0x00},\n\
                 {0x00,0x00,0xFC,0xC6,0xC6,0xFC,0xC0,0xC0},\n\
                 {0x00,0x00,0x76,0xCC,0xCC,0x7C,0x0C,0x0C},\n\
                 {0x00,0x00,0xDC,0xE6,0xC0,0xC0,0xC0,0x00},\n\
                 {0x00,0x00,0x7E,0xC0,0x7C,0x06,0xFC,0x00},\n\
                 {0x30,0x30,0x7C,0x30,0x30,0x34,0x18,0x00},\n\
                 {0x00,0x00,0xC6,0xC6,0xC6,0xC6,0x7E,0x00},\n\
                 {0x00,0x00,0xC6,0xC6,0x6C,0x38,0x10,0x00},\n\
                 {0x00,0x00,0xC6,0xC6,0xD6,0xFE,0x6C,0x00},\n\
                 {0x00,0x00,0xC6,0x6C,0x38,0x6C,0xC6,0x00},\n\
                 {0x00,0x00,0xC6,0xC6,0xC6,0x7E,0x06,0x7C},\n\
                 {0x00,0x00,0xFE,0x0C,0x38,0x60,0xFE,0x00},\n\
                 {0x1C,0x30,0x30,0x60,0x30,0x30,0x1C,0x00},\n\
                 {0x18,0x18,0x18,0x00,0x18,0x18,0x18,0x00},\n\
                 {0x70,0x18,0x18,0x0C,0x18,0x18,0x70,0x00},\n\
                 {0x76,0xDC,0x00,0x00,0x00,0x00,0x00,0x00}\n\
             };\n\
             static inline void fust_fb_text(int32_t x, int32_t y, const char* s, int32_t rgb) {\n\
                 if (!_fust_fb_back || !s) return;\n\
                 uint32_t c = (uint32_t)rgb;\n\
                 int32_t cx = x;\n\
                 int32_t cy = y;\n\
                 for (const unsigned char* p = (const unsigned char*)s; *p; ++p) {\n\
                     unsigned char ch = *p;\n\
                     if (ch == '\\n') { cx = x; cy += 8; continue; }\n\
                     if (ch < 32 || ch > 126) ch = '?';\n\
                     const uint8_t* glyph = _fust_font8x8[ch - 32];\n\
                     for (int32_t row = 0; row < 8; ++row) {\n\
                         int32_t py = cy + row;\n\
                         if (py < 0 || py >= _fust_fb_h) continue;\n\
                         uint8_t bits = glyph[row];\n\
                         uint32_t* dst = _fust_fb_back + (size_t)py * (size_t)_fust_fb_w;\n\
                         for (int32_t col = 0; col < 8; ++col) {\n\
                             if (bits & (uint8_t)(0x80u >> col)) {\n\
                                 int32_t px = cx + col;\n\
                                 if (px >= 0 && px < _fust_fb_w) dst[px] = c;\n\
                             }\n\
                         }\n\
                     }\n\
                     cx += 8;\n\
                 }\n\
             }\n\
             static uint32_t* _fust_fb_prev = NULL;\n\
             static inline void fust_fb_present(void) {\n\
                 if (!_fust_fb_ptr || !_fust_fb_back) return;\n\
                 if (!_fust_fb_prev) _fust_fb_prev = (uint32_t*)calloc((size_t)_fust_fb_w * (size_t)_fust_fb_h, 4);\n\
                 size_t row_bytes = (size_t)_fust_fb_w * 4;\n\
                 if (_fust_fb_bpp == 32) {\n\
                     for (int32_t y = 0; y < _fust_fb_h; ++y) {\n\
                         const uint32_t* src = _fust_fb_back + (size_t)y * (size_t)_fust_fb_w;\n\
                         uint32_t* prv = _fust_fb_prev + (size_t)y * (size_t)_fust_fb_w;\n\
                         if (memcmp(src, prv, row_bytes) != 0) {\n\
                             memcpy(_fust_fb_ptr + (size_t)y * _fust_fb_stride, src, row_bytes);\n\
                             memcpy(prv, src, row_bytes);\n\
                         }\n\
                     }\n\
                 } else if (_fust_fb_bpp == 16) {\n\
                     for (int32_t y = 0; y < _fust_fb_h; ++y) {\n\
                         uint16_t* dst = (uint16_t*)(_fust_fb_ptr + (size_t)y * _fust_fb_stride);\n\
                         const uint32_t* src = _fust_fb_back + (size_t)y * (size_t)_fust_fb_w;\n\
                         for (int32_t x = 0; x < _fust_fb_w; ++x) {\n\
                             uint32_t p = src[x];\n\
                             dst[x] = (uint16_t)((((p >> 16) & 0xF8u) << 8) | (((p >> 8) & 0xFCu) << 3) | ((p & 0xF8u) >> 3));\n\
                         }\n\
                     }\n\
                 } else if (_fust_fb_bpp == 24) {\n\
                     for (int32_t y = 0; y < _fust_fb_h; ++y) {\n\
                         uint8_t* dst = _fust_fb_ptr + (size_t)y * _fust_fb_stride;\n\
                         const uint32_t* src = _fust_fb_back + (size_t)y * (size_t)_fust_fb_w;\n\
                         for (int32_t x = 0; x < _fust_fb_w; ++x) {\n\
                             uint32_t p = src[x];\n\
                             dst[x * 3 + 0] = (uint8_t)(p & 0xFFu);\n\
                             dst[x * 3 + 1] = (uint8_t)((p >> 8) & 0xFFu);\n\
                             dst[x * 3 + 2] = (uint8_t)((p >> 16) & 0xFFu);\n\
                         }\n\
                     }\n\
                 }\n\
             }\n\
             static inline int32_t fust_fb_poll_key(void) {\n\
                 _fust_init_stdin();\n\
                 unsigned char ch = 0;\n\
                 ssize_t r = read(STDIN_FILENO, &ch, 1);\n\
                 if (r == 1) return (int32_t)ch;\n\
                 return -1;\n\
             }\n\
             static inline void _fust_poll_mouse(void) {\n\
                 if (_fust_mouse_fd < 0) return;\n\
                 uint8_t buf[3];\n\
                 while (read(_fust_mouse_fd, buf, 3) == 3) {\n\
                     int32_t dx = (int32_t)(int8_t)buf[1];\n\
                     int32_t dy = (int32_t)(int8_t)buf[2];\n\
                     _fust_mouse_x += dx;\n\
                     _fust_mouse_y -= dy;\n\
                     if (_fust_fb_w > 0) {\n\
                         if (_fust_mouse_x < 0) _fust_mouse_x = 0;\n\
                         if (_fust_mouse_x >= _fust_fb_w) _fust_mouse_x = _fust_fb_w - 1;\n\
                     }\n\
                     if (_fust_fb_h > 0) {\n\
                         if (_fust_mouse_y < 0) _fust_mouse_y = 0;\n\
                         if (_fust_mouse_y >= _fust_fb_h) _fust_mouse_y = _fust_fb_h - 1;\n\
                     }\n\
                     _fust_mouse_btn = (int32_t)(buf[0] & 0x07u);\n\
                 }\n\
             }\n\
             static inline int32_t fust_fb_mouse_x(void) { _fust_poll_mouse(); return _fust_mouse_x; }\n\
             static inline int32_t fust_fb_mouse_y(void) { _fust_poll_mouse(); return _fust_mouse_y; }\n\
             static inline int32_t fust_fb_mouse_btn(void) { _fust_poll_mouse(); return _fust_mouse_btn; }\n\
             extern int usleep(unsigned int usec);\n\
             static inline void fust_fb_sleep_ms(int32_t ms) {\n\
                 if (ms > 0) usleep((unsigned int)ms * 1000u);\n\
             }\n\
             extern int kill(int pid, int sig);\n\
             static inline int32_t fust_sys_kill(int32_t pid, int32_t sig) { return (int32_t)kill((int)pid, (int)sig); }\n\
             static inline int32_t fust_sys_atoi(const char* s) { return s ? (int32_t)atoi(s) : 0; }\n\
             static inline int32_t fust_sys_rename(const char* a, const char* b) { return (int32_t)rename(a, b); }\n\
             static inline int32_t fust_sys_unlink(const char* p) { return (int32_t)unlink(p); }\n\
             static inline FustString fust_sys_getcwd(void) {\n\
                 char buf[1024];\n\
                 if (!getcwd(buf, sizeof(buf))) return fust_string_from(\"/\");\n\
                 return fust_string_from(buf);\n\
             }\n\
             static inline FustString fust_sys_uptime_str(void) {\n\
                 FILE* f = fopen(\"/proc/uptime\", \"r\");\n\
                 if (!f) return fust_string_from(\"0m 0s\");\n\
                 double up = 0.0;\n\
                 if (fscanf(f, \"%lf\", &up) != 1) up = 0.0;\n\
                 fclose(f);\n\
                 long sec = (long)up;\n\
                 long hrs = sec / 3600;\n\
                 long mins = (sec % 3600) / 60;\n\
                 long rem = sec % 60;\n\
                 char buf[64];\n\
                 if (hrs > 0) snprintf(buf, sizeof(buf), \"%ldh %ldm %lds\", hrs, mins, rem);\n\
                 else snprintf(buf, sizeof(buf), \"%ldm %lds\", mins, rem);\n\
                 return fust_string_from(buf);\n\
             }\n\
             static inline int32_t fust_sys_mem_pct(void) {\n\
                 FILE* f = fopen(\"/proc/meminfo\", \"r\");\n\
                 if (!f) return 0;\n\
                 char line[256];\n\
                 long total = 0, avail = 0, free_kb = 0;\n\
                 while (fgets(line, sizeof(line), f)) {\n\
                     long val = 0;\n\
                     if (sscanf(line, \"MemTotal: %ld\", &val) == 1) total = val;\n\
                     else if (sscanf(line, \"MemAvailable: %ld\", &val) == 1) avail = val;\n\
                     else if (sscanf(line, \"MemFree: %ld\", &val) == 1) free_kb = val;\n\
                 }\n\
                 fclose(f);\n\
                 if (total <= 0) return 0;\n\
                 long used = total - (avail > 0 ? avail : free_kb);\n\
                 if (used < 0) used = 0;\n\
                 return (int32_t)((used * 100) / total);\n\
             }\n\
             static inline int32_t fust_sys_cpu_pct(void) {\n\
                 static unsigned long long prev_total = 0, prev_idle = 0;\n\
                 FILE* f = fopen(\"/proc/stat\", \"r\");\n\
                 if (!f) return 0;\n\
                 unsigned long long u=0,n=0,s=0,idle=0,iow=0,irq=0,sirq=0,st=0;\n\
                 if (fscanf(f, \"cpu %llu %llu %llu %llu %llu %llu %llu %llu\", &u,&n,&s,&idle,&iow,&irq,&sirq,&st) < 4) {\n\
                     fclose(f); return 0;\n\
                 }\n\
                 fclose(f);\n\
                 unsigned long long tot = u + n + s + idle + iow + irq + sirq + st;\n\
                 unsigned long long idl = idle + iow;\n\
                 unsigned long long dt = tot - prev_total;\n\
                 unsigned long long di = idl - prev_idle;\n\
                 prev_total = tot; prev_idle = idl;\n\
                 if (dt == 0) return 1;\n\
                 int pct = (int)(((dt - di) * 100ULL) / dt);\n\
                 if (pct < 0) pct = 0; if (pct > 100) pct = 100;\n\
                 return (int32_t)pct;\n\
             }\n\
             static inline FustString fust_sys_spawn_pipe(const char* line) {\n\
                 if (!line || !*line) return fust_string_new();\n\
                 char buf[4096];\n\
                 strncpy(buf, line, sizeof(buf) - 1); buf[sizeof(buf) - 1] = '\\0';\n\
                 char* argv[64]; int argc = 0; char* p = buf;\n\
                 while (*p && argc < 63) {\n\
                     while (*p == ' ' || *p == '\\t') p++;\n\
                     if (!*p) break;\n\
                     argv[argc++] = p;\n\
                     while (*p && *p != ' ' && *p != '\\t') p++;\n\
                     if (*p) { *p = '\\0'; p++; }\n\
                 }\n\
                 argv[argc] = NULL;\n\
                 if (argc == 0) return fust_string_new();\n\
                 int pfd[2];\n\
                 if (pipe(pfd) != 0) return fust_string_from(\"pipe failed\");\n\
                 int pid = fork();\n\
                 if (pid == 0) {\n\
                     dup2(pfd[1], 1); dup2(pfd[1], 2);\n\
                     close(pfd[0]); close(pfd[1]);\n\
                     execvp(argv[0], argv);\n\
                     _exit(127);\n\
                 }\n\
                 close(pfd[1]);\n\
                 FustString out = fust_string_new();\n\
                 char tmp[1024];\n\
                 ssize_t r;\n\
                 while ((r = read(pfd[0], tmp, sizeof(tmp) - 1)) > 0) {\n\
                     tmp[r] = '\\0';\n\
                     fust_string_push_str(&out, tmp);\n\
                 }\n\
                 close(pfd[0]);\n\
                 int st = 0;\n\
                 if (pid > 0) waitpid(pid, &st, 0);\n\
                 return out;\n\
             }\n\n\
             typedef struct { pthread_t handle; } FustThread;\n\
             static inline FustThread fust_thread_spawn_raw(void* (*fn)(void*)) {\n\
                 FustThread t;\n\
                 pthread_create(&t.handle, NULL, fn, NULL);\n\
                 return t;\n\
             }\n\
             static inline FustThread fust_thread_spawn_with_arg(void* (*fn)(void*), void* arg) {\n\
                 FustThread t;\n\
                 pthread_create(&t.handle, NULL, fn, arg);\n\
                 return t;\n\
             }\n\
             static inline void fust_thread_join(FustThread t) {\n\
                 pthread_join(t.handle, NULL);\n\
             }\n\n\
             typedef struct { int fd; } FustTcpListener;\n\
             typedef struct { int fd; } FustTcpStream;\n\
             static inline FustTcpListener fust_tcp_listener_bind(const char* host, int64_t port) {\n\
                 int fd = socket(AF_INET, SOCK_STREAM, 0);\n\
                 if (fd < 0) abort();\n\
                 int opt = 1;\n\
                 setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &opt, sizeof(opt));\n\
                 struct sockaddr_in addr;\n\
                 memset(&addr, 0, sizeof(addr));\n\
                 addr.sin_family = AF_INET;\n\
                 addr.sin_port = htons((uint16_t)port);\n\
                 addr.sin_addr.s_addr = inet_addr(host);\n\
                 if (bind(fd, (struct sockaddr*)&addr, sizeof(addr)) < 0) abort();\n\
                 if (listen(fd, 16) < 0) abort();\n\
                 return (FustTcpListener){ fd };\n\
             }\n\
             static inline FustTcpStream fust_tcp_listener_accept(FustTcpListener* l) {\n\
                 int cfd = accept(l->fd, NULL, NULL);\n\
                 if (cfd < 0) abort();\n\
                 return (FustTcpStream){ cfd };\n\
             }\n\
             static inline void fust_tcp_listener_close(FustTcpListener* l) {\n\
                 if (l->fd >= 0) { close(l->fd); l->fd = -1; }\n\
             }\n\
             static inline FustTcpListener fust_tcp_listener_move(FustTcpListener* l) {\n\
                 FustTcpListener _t = *l; l->fd = -1; return _t;\n\
             }\n\
             static inline FustTcpStream fust_tcp_stream_connect(const char* host, int64_t port) {\n\
                 int fd = socket(AF_INET, SOCK_STREAM, 0);\n\
                 if (fd < 0) abort();\n\
                 struct sockaddr_in addr;\n\
                 memset(&addr, 0, sizeof(addr));\n\
                 addr.sin_family = AF_INET;\n\
                 addr.sin_port = htons((uint16_t)port);\n\
                 addr.sin_addr.s_addr = inet_addr(host);\n\
                 if (connect(fd, (struct sockaddr*)&addr, sizeof(addr)) < 0) abort();\n\
                 return (FustTcpStream){ fd };\n\
             }\n\
             static inline int64_t fust_tcp_stream_write_str(FustTcpStream* s, const char* msg) {\n\
                 size_t n = strlen(msg);\n\
                 ssize_t w = send(s->fd, msg, n, 0);\n\
                 return (int64_t)w;\n\
             }\n\
             static inline FustString fust_tcp_stream_read_str(FustTcpStream* s) {\n\
                 char buf[4096];\n\
                 ssize_t r = recv(s->fd, buf, sizeof(buf) - 1, 0);\n\
                 if (r <= 0) return fust_string_new();\n\
                 buf[r] = '\\0';\n\
                 return fust_string_from(buf);\n\
             }\n\
             static inline void fust_tcp_stream_close(FustTcpStream* s) {\n\
                 if (s->fd >= 0) { close(s->fd); s->fd = -1; }\n\
             }\n\
             static inline FustTcpStream fust_tcp_stream_move(FustTcpStream* s) {\n\
                 FustTcpStream _t = *s; s->fd = -1; return _t;\n\
             }\n\n\
             static inline uint64_t fust_hash_str(const char* s) {\n\
                 uint64_t h = 14695981039346656037ULL;\n\
                 while (*s) { h ^= (uint8_t)(*s++); h *= 1099511628211ULL; }\n\
                 return h;\n\
             }\n\
             static inline uint64_t fust_hash_i64(int64_t x) {\n\
                 uint64_t z = (uint64_t)x + 0x9e3779b97f4a7c15ULL;\n\
                 z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9ULL;\n\
                 z = (z ^ (z >> 27)) * 0x94d049bb133111ebULL;\n\
                 return z ^ (z >> 31);\n\
             }\n\n",
        );

        // Emit HashMap types
        let mut map_keys: Vec<String> = self.checked.hashmap_types.keys().cloned().collect();
        map_keys.sort();
        for mangled in &map_keys {
            let (k_ty, v_ty) = &self.checked.hashmap_types[mangled];
            let kc = self.c_type(k_ty);
            let vc = self.c_type(v_ty);
            let is_str_key = *k_ty == Type::Str;
            let hash_expr = if is_str_key { "fust_hash_str(k)" } else { "fust_hash_i64((int64_t)k)" };
            let eq_expr = if is_str_key { "strcmp(m->entries[idx].key, k) == 0" } else { "m->entries[idx].key == k" };
            let _ = writeln!(
                self.out,
                "typedef struct {{ {kc} key; {vc} val; uint8_t state; }} fust_{mangled}_entry;\n\
                 typedef struct {{ fust_{mangled}_entry* entries; int64_t len; int64_t cap; }} fust_{mangled};\n\
                 static inline fust_{mangled} fust_{mangled}_new(void) {{\n\
                     int64_t cap = 16;\n\
                     return (fust_{mangled}){{ (fust_{mangled}_entry*)calloc((size_t)cap, sizeof(fust_{mangled}_entry)), 0, cap }};\n\
                 }}\n\
                 static inline void fust_{mangled}_free(fust_{mangled}* m) {{\n\
                     if (m->entries) {{ free(m->entries); m->entries = NULL; }}\n\
                     m->len = 0;\n\
                 }}\n\
                 static inline fust_{mangled} fust_{mangled}_move(fust_{mangled}* m) {{\n\
                     fust_{mangled} _t = *m; m->entries = NULL; m->len = 0; return _t;\n\
                 }}\n\
                 static inline void fust_{mangled}_insert(fust_{mangled}* m, {kc} k, {vc} v) {{\n\
                     if ((m->len + 1) * 10 >= m->cap * 7) {{\n\
                         int64_t old_cap = m->cap;\n\
                         fust_{mangled}_entry* old = m->entries;\n\
                         m->cap = old_cap * 2;\n\
                         m->entries = (fust_{mangled}_entry*)calloc((size_t)m->cap, sizeof(fust_{mangled}_entry));\n\
                         m->len = 0;\n\
                         for (int64_t i = 0; i < old_cap; ++i) {{\n\
                             if (old[i].state == 1) fust_{mangled}_insert(m, old[i].key, old[i].val);\n\
                         }}\n\
                         free(old);\n\
                     }}\n\
                     uint64_t idx = {hash_expr} & (uint64_t)(m->cap - 1);\n\
                     for (;;) {{\n\
                         if (m->entries[idx].state == 0) {{\n\
                             m->entries[idx].key = k; m->entries[idx].val = v; m->entries[idx].state = 1; m->len++; return;\n\
                         }}\n\
                         if (m->entries[idx].state == 1 && {eq_expr}) {{\n\
                             m->entries[idx].val = v; return;\n\
                         }}\n\
                         idx = (idx + 1) & (uint64_t)(m->cap - 1);\n\
                     }}\n\
                 }}\n\
                 static inline bool fust_{mangled}_contains(fust_{mangled}* m, {kc} k) {{\n\
                     uint64_t idx = {hash_expr} & (uint64_t)(m->cap - 1);\n\
                     for (;;) {{\n\
                         if (m->entries[idx].state == 0) return false;\n\
                         if (m->entries[idx].state == 1 && {eq_expr}) return true;\n\
                         idx = (idx + 1) & (uint64_t)(m->cap - 1);\n\
                     }}\n\
                 }}\n\
                 static inline {vc} fust_{mangled}_get_or(fust_{mangled}* m, {kc} k, {vc} def) {{\n\
                     uint64_t idx = {hash_expr} & (uint64_t)(m->cap - 1);\n\
                     for (;;) {{\n\
                         if (m->entries[idx].state == 0) return def;\n\
                         if (m->entries[idx].state == 1 && {eq_expr}) return m->entries[idx].val;\n\
                         idx = (idx + 1) & (uint64_t)(m->cap - 1);\n\
                     }}\n\
                 }}\n"
            );
        }

        // Emit Slice types
        let mut slice_keys: Vec<String> = self.checked.slice_types.keys().cloned().collect();
        slice_keys.sort();
        for mangled in &slice_keys {
            let elem_ty = &self.checked.slice_types[mangled];
            let ec = self.c_type(elem_ty);
            let _ = writeln!(
                self.out,
                "typedef struct {{ const {ec}* ptr; int64_t len; }} fust_{mangled};\n"
            );
        }

        // Emit Vec types and inline methods
        let mut vec_keys: Vec<String> = self.checked.vec_types.keys().cloned().collect();
        vec_keys.sort();
        for mangled in &vec_keys {
            let elem_ty = &self.checked.vec_types[mangled];
            let ec = self.c_type(elem_ty);
            let _ = writeln!(
                self.out,
                "typedef struct {{ {ec}* data; int64_t len; int64_t cap; }} fust_{mangled};\n\
                 static inline fust_{mangled} fust_{mangled}_new(void) {{\n\
                     return (fust_{mangled}){{ ({ec}*)malloc(sizeof({ec}) * 8), 0, 8 }};\n\
                 }}\n\
                 static inline void fust_{mangled}_push(fust_{mangled}* v, {ec} val) {{\n\
                     if (v->len >= v->cap) {{\n\
                         v->cap = v->cap > 0 ? v->cap * 2 : 8;\n\
                         v->data = ({ec}*)realloc(v->data, sizeof({ec}) * (size_t)v->cap);\n\
                     }}\n\
                     v->data[v->len++] = val;\n\
                 }}\n\
                 static inline {ec} fust_{mangled}_pop(fust_{mangled}* v) {{\n\
                     if (v->len <= 0) abort();\n\
                     return v->data[--v->len];\n\
                 }}\n\
                 static inline void fust_{mangled}_free(fust_{mangled}* v) {{\n\
                     if (v->data) {{ free(v->data); v->data = NULL; }}\n\
                     v->len = 0;\n\
                 }}\n\
                 static inline fust_{mangled} fust_{mangled}_move(fust_{mangled}* v) {{\n\
                     fust_{mangled} _t = *v;\n\
                     v->data = NULL;\n\
                     v->len = 0;\n\
                     return _t;\n\
                 }}\n"
            );
        }

        // Emit Mutex<T> types (refcounted + pthread_mutex_t)
        let mut mtx_keys: Vec<String> = self.checked.mutex_types.keys().cloned().collect();
        mtx_keys.sort();
        for mangled in &mtx_keys {
            let inner_ty = &self.checked.mutex_types[mangled];
            let ic = self.c_type(inner_ty);
            let add_fn = if inner_ty.is_numeric() {
                format!(
                    "static inline void fust_{mangled}_add(fust_{mangled}* m, {ic} delta) {{\n\
                         pthread_mutex_lock(&m->inner->mtx);\n\
                         m->inner->val += delta;\n\
                         pthread_mutex_unlock(&m->inner->mtx);\n\
                     }}\n"
                )
            } else {
                String::new()
            };
            let _ = writeln!(
                self.out,
                "typedef struct {{ {ic} val; pthread_mutex_t mtx; atomic_int refs; }} fust_{mangled}_inner;\n\
                 typedef struct {{ fust_{mangled}_inner* inner; }} fust_{mangled};\n\
                 static inline fust_{mangled} fust_{mangled}_new({ic} val) {{\n\
                     fust_{mangled}_inner* p = (fust_{mangled}_inner*)malloc(sizeof(fust_{mangled}_inner));\n\
                     p->val = val;\n\
                     pthread_mutex_init(&p->mtx, NULL);\n\
                     atomic_init(&p->refs, 1);\n\
                     return (fust_{mangled}){{ p }};\n\
                 }}\n\
                 static inline fust_{mangled} fust_{mangled}_share(fust_{mangled}* m) {{\n\
                     atomic_fetch_add(&m->inner->refs, 1);\n\
                     return (fust_{mangled}){{ m->inner }};\n\
                 }}\n\
                 static inline void fust_{mangled}_free(fust_{mangled}* m) {{\n\
                     if (m->inner && atomic_fetch_sub(&m->inner->refs, 1) == 1) {{\n\
                         pthread_mutex_destroy(&m->inner->mtx);\n\
                         free(m->inner);\n\
                     }}\n\
                     m->inner = NULL;\n\
                 }}\n\
                 static inline fust_{mangled} fust_{mangled}_move(fust_{mangled}* m) {{\n\
                     fust_{mangled} _t = *m; m->inner = NULL; return _t;\n\
                 }}\n\
                 static inline {ic} fust_{mangled}_get(fust_{mangled}* m) {{\n\
                     pthread_mutex_lock(&m->inner->mtx);\n\
                     {ic} v = m->inner->val;\n\
                     pthread_mutex_unlock(&m->inner->mtx);\n\
                     return v;\n\
                 }}\n\
                 static inline void fust_{mangled}_set(fust_{mangled}* m, {ic} val) {{\n\
                     pthread_mutex_lock(&m->inner->mtx);\n\
                     m->inner->val = val;\n\
                     pthread_mutex_unlock(&m->inner->mtx);\n\
                 }}\n{add_fn}"
            );
        }

        // Emit Channel<T> types (thread-safe MPSC/MPMC queue + pthread_cond_t)
        let mut ch_keys: Vec<String> = self.checked.channel_types.keys().cloned().collect();
        ch_keys.sort();
        for mangled in &ch_keys {
            let inner_ty = &self.checked.channel_types[mangled];
            let ic = self.c_type(inner_ty);
            let _ = writeln!(
                self.out,
                "typedef struct {{ {ic}* buf; int64_t head; int64_t tail; int64_t len; int64_t cap; pthread_mutex_t mtx; pthread_cond_t cond; atomic_int refs; }} fust_{mangled}_inner;\n\
                 typedef struct {{ fust_{mangled}_inner* inner; }} fust_{mangled};\n\
                 static inline fust_{mangled} fust_{mangled}_new(void) {{\n\
                     fust_{mangled}_inner* p = (fust_{mangled}_inner*)malloc(sizeof(fust_{mangled}_inner));\n\
                     p->cap = 16; p->head = 0; p->tail = 0; p->len = 0;\n\
                     p->buf = ({ic}*)malloc(sizeof({ic}) * (size_t)p->cap);\n\
                     pthread_mutex_init(&p->mtx, NULL);\n\
                     pthread_cond_init(&p->cond, NULL);\n\
                     atomic_init(&p->refs, 1);\n\
                     return (fust_{mangled}){{ p }};\n\
                 }}\n\
                 static inline fust_{mangled} fust_{mangled}_share(fust_{mangled}* c) {{\n\
                     atomic_fetch_add(&c->inner->refs, 1);\n\
                     return (fust_{mangled}){{ c->inner }};\n\
                 }}\n\
                 static inline void fust_{mangled}_free(fust_{mangled}* c) {{\n\
                     if (c->inner && atomic_fetch_sub(&c->inner->refs, 1) == 1) {{\n\
                         pthread_cond_destroy(&c->inner->cond);\n\
                         pthread_mutex_destroy(&c->inner->mtx);\n\
                         free(c->inner->buf);\n\
                         free(c->inner);\n\
                     }}\n\
                     c->inner = NULL;\n\
                 }}\n\
                 static inline fust_{mangled} fust_{mangled}_move(fust_{mangled}* c) {{\n\
                     fust_{mangled} _t = *c; c->inner = NULL; return _t;\n\
                 }}\n\
                 static inline void fust_{mangled}_send(fust_{mangled}* c, {ic} val) {{\n\
                     pthread_mutex_lock(&c->inner->mtx);\n\
                     if (c->inner->len == c->inner->cap) {{\n\
                         int64_t ncap = c->inner->cap * 2;\n\
                         {ic}* nbuf = ({ic}*)malloc(sizeof({ic}) * (size_t)ncap);\n\
                         for (int64_t i = 0; i < c->inner->len; ++i) {{\n\
                             nbuf[i] = c->inner->buf[(c->inner->head + i) % c->inner->cap];\n\
                         }}\n\
                         free(c->inner->buf);\n\
                         c->inner->buf = nbuf; c->inner->head = 0; c->inner->tail = c->inner->len; c->inner->cap = ncap;\n\
                     }}\n\
                     c->inner->buf[c->inner->tail] = val;\n\
                     c->inner->tail = (c->inner->tail + 1) % c->inner->cap;\n\
                     c->inner->len++;\n\
                     pthread_cond_signal(&c->inner->cond);\n\
                     pthread_mutex_unlock(&c->inner->mtx);\n\
                 }}\n\
                 static inline {ic} fust_{mangled}_recv(fust_{mangled}* c) {{\n\
                     pthread_mutex_lock(&c->inner->mtx);\n\
                     while (c->inner->len == 0) {{\n\
                         pthread_cond_wait(&c->inner->cond, &c->inner->mtx);\n\
                     }}\n\
                     {ic} val = c->inner->buf[c->inner->head];\n\
                     c->inner->head = (c->inner->head + 1) % c->inner->cap;\n\
                     c->inner->len--;\n\
                     pthread_mutex_unlock(&c->inner->mtx);\n\
                     return val;\n\
                 }}\n"
            );
        }

        // Emit primitive array types before structs/enums
        let mut arr_keys: Vec<String> = self.checked.array_types.keys().cloned().collect();
        arr_keys.sort();
        for mangled in &arr_keys {
            let (elem_ty, len) = &self.checked.array_types[mangled];
            if !matches!(elem_ty, Type::Struct(_, _) | Type::Enum(_, _) | Type::Array(_, _)) {
                let ec = self.c_type(elem_ty);
                let _ = writeln!(
                    self.out,
                    "typedef struct {{ {ec} data[{len}]; }} fust_{mangled};\n"
                );
            }
        }

        // Emit concrete and monomorphized structs
        for item in &program.items {
            if let Item::Struct(s) = item {
                if s.type_params.is_empty() {
                    self.emit_struct_def(s, &s.name, &[]);
                } else {
                    let prefix = format!("{}__G_", s.name);
                    let insts: Vec<(String, Vec<Type>)> = self
                        .checked
                        .mono_struct_types
                        .iter()
                        .filter(|(k, _)| k.starts_with(&prefix))
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect();
                    for (mangled, args) in insts {
                        self.emit_struct_def(s, &mangled, &args);
                    }
                }
            }
        }

        // Emit concrete and monomorphized enums
        for item in &program.items {
            if let Item::Enum(e) = item {
                if e.type_params.is_empty() {
                    self.emit_enum_def(e, &e.name, &[]);
                } else {
                    let prefix = format!("{}__G_", e.name);
                    let insts: Vec<(String, Vec<Type>)> = self
                        .checked
                        .mono_enum_types
                        .iter()
                        .filter(|(k, _)| k.starts_with(&prefix))
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect();
                    for (mangled, args) in insts {
                        self.emit_enum_def(e, &mangled, &args);
                    }
                }
            }
        }

        // Emit composite array types (after structs/enums so elements are defined)
        for mangled in &arr_keys {
            let (elem_ty, len) = &self.checked.array_types[mangled];
            if matches!(elem_ty, Type::Struct(_, _) | Type::Enum(_, _) | Type::Array(_, _)) {
                let ec = self.c_type(elem_ty);
                let _ = writeln!(
                    self.out,
                    "typedef struct {{ {ec} data[{len}]; }} fust_{mangled};\n"
                );
            }
        }

        // Forward declare extern functions, functions, and impl methods
        for item in &program.items {
            match item {
                Item::ExternFn(ef) => {
                    if matches!(
                        ef.name.as_str(),
                        "read" | "write" | "close" | "lseek" | "getenv" | "system" | "exit"
                            | "remove" | "rename" | "strcmp" | "strlen" | "strcpy"
                            | "fopen" | "fclose" | "fread" | "fwrite" | "fputs" | "fgets"
                    ) {
                        continue;
                    }
                    let ret_ty = ef
                        .ret_ty
                        .as_ref()
                        .map(|rt| self.resolve_ast_type(rt))
                        .unwrap_or(Type::Unit);
                    let ret_c = self.c_type(&ret_ty);
                    let _ = write!(self.out, "extern {ret_c} {}(", ef.name);
                    if ef.params.is_empty() {
                        self.out.push_str("void");
                    } else {
                        for (idx, p) in ef.params.iter().enumerate() {
                            if idx > 0 {
                                self.out.push_str(", ");
                            }
                            let pty = self.resolve_ast_type(&p.ty);
                            let cty = self.c_type(&pty);
                            if p.is_inout {
                                let _ = write!(self.out, "{cty}* restrict {}", p.name);
                            } else {
                                let _ = write!(self.out, "{cty} {}", p.name);
                            }
                        }
                    }
                    self.out.push_str(");\n");
                }
                Item::Function(f) => {
                    if f.name == "main" {
                        continue;
                    }
                    if f.type_params.is_empty() {
                        self.emit_fn_sig(f, &format!("fust_fn_{}", f.name), None);
                        self.out.push_str(";\n");
                    } else {
                        let prefix = format!("{}__G_", f.name);
                        let insts: Vec<(String, Vec<Type>)> = self
                            .checked
                            .mono_fn_types
                            .iter()
                            .filter(|(k, _)| k.starts_with(&prefix))
                            .map(|(k, v)| (k.clone(), v.clone()))
                            .collect();
                        for (mangled, args) in insts {
                            self.push_type_subst(&f.type_params, &args);
                            self.emit_fn_sig(f, &format!("fust_fn_{mangled}"), None);
                            self.out.push_str(";\n");
                            self.type_subst.clear();
                        }
                    }
                }
                Item::Impl(im) => {
                    let self_ty = if self.checked.structs.contains_key(&im.target_type) {
                        Type::Struct(im.target_type.clone(), Vec::new())
                    } else {
                        Type::Enum(im.target_type.clone(), Vec::new())
                    };
                    self.current_self_ty = Some(self_ty.clone());
                    for m in &im.methods {
                        let cname = format!("fust_method_{}_{}", im.target_type, m.name);
                        self.emit_fn_sig(m, &cname, Some(&self_ty));
                        self.out.push_str(";\n");
                    }
                    self.current_self_ty = None;
                }
                _ => {}
            }
        }
        self.out.push('\n');

        // Emit function & method bodies
        for item in &program.items {
            match item {
                Item::Function(f) => {
                    if f.type_params.is_empty() {
                        self.emit_function(f, &format!("fust_fn_{}", f.name), None);
                    } else {
                        let prefix = format!("{}__G_", f.name);
                        let insts: Vec<(String, Vec<Type>)> = self
                            .checked
                            .mono_fn_types
                            .iter()
                            .filter(|(k, _)| k.starts_with(&prefix))
                            .map(|(k, v)| (k.clone(), v.clone()))
                            .collect();
                        for (mangled, args) in insts {
                            self.push_type_subst(&f.type_params, &args);
                            self.emit_function(f, &format!("fust_fn_{mangled}"), None);
                            self.type_subst.clear();
                        }
                    }
                }
                Item::Impl(im) => {
                    let self_ty = if self.checked.structs.contains_key(&im.target_type) {
                        Type::Struct(im.target_type.clone(), Vec::new())
                    } else {
                        Type::Enum(im.target_type.clone(), Vec::new())
                    };
                    self.current_self_ty = Some(self_ty.clone());
                    for m in &im.methods {
                        let cname = format!("fust_method_{}_{}", im.target_type, m.name);
                        self.emit_function(m, &cname, Some((&im.target_type, &self_ty)));
                    }
                    self.current_self_ty = None;
                }
                _ => {}
            }
        }
    }

    fn push_type_subst(&mut self, params: &[String], args: &[Type]) {
        self.type_subst.clear();
        for (p, a) in params.iter().zip(args.iter()) {
            self.type_subst.insert(p.clone(), a.clone());
        }
    }

    fn emit_struct_def(&mut self, s: &StructDef, mangled: &str, args: &[Type]) {
        self.push_type_subst(&s.type_params, args);
        let _ = writeln!(self.out, "typedef struct {{");
        for f in &s.fields {
            let ty = self.resolve_ast_type(&f.ty);
            let _ = writeln!(self.out, "    {} {};", self.c_type(&ty), f.name);
        }
        let _ = writeln!(self.out, "}} fust_{mangled};\n");
        self.type_subst.clear();
    }

    fn emit_enum_def(&mut self, e: &EnumDef, mangled: &str, args: &[Type]) {
        self.push_type_subst(&e.type_params, args);
        let _ = writeln!(self.out, "typedef struct {{");
        let _ = writeln!(self.out, "    int32_t tag;");
        let has_payload = e.variants.iter().any(|v| !v.fields.is_empty());
        if has_payload {
            let _ = writeln!(self.out, "    union {{");
            for v in &e.variants {
                if !v.fields.is_empty() {
                    let _ = writeln!(self.out, "        struct {{");
                    for (idx, ft) in v.fields.iter().enumerate() {
                        let ty = self.resolve_ast_type(ft);
                        let _ = writeln!(self.out, "            {} f{idx};", self.c_type(&ty));
                    }
                    let _ = writeln!(self.out, "        }} v_{};", v.name);
                }
            }
            let _ = writeln!(self.out, "    }} data;");
        }
        let _ = writeln!(self.out, "}} fust_{mangled};\n");
        self.type_subst.clear();
    }

    fn emit_fn_sig(&mut self, f: &Function, emit_c_name: &str, self_ty: Option<&Type>) {
        let ret_ty = f
            .ret_ty
            .as_ref()
            .map(|rt| self.resolve_ast_type(rt))
            .unwrap_or(Type::Unit);
        let ret_c = self.c_type(&ret_ty);
        let _ = write!(self.out, "{ret_c} {emit_c_name}(");
        let mut first = true;
        if f.has_self {
            if let Some(st) = self_ty {
                let scty = self.c_type(st);
                if f.self_inout {
                    let _ = write!(self.out, "{scty}* restrict self");
                } else {
                    let _ = write!(self.out, "{scty} self");
                }
                first = false;
            }
        }
        if first && f.params.is_empty() {
            self.out.push_str("void");
        } else {
            for p in &f.params {
                if !first {
                    self.out.push_str(", ");
                }
                first = false;
                let pty = self.resolve_ast_type(&p.ty);
                let cty = self.c_type(&pty);
                if p.is_inout {
                    let _ = write!(self.out, "{cty}* restrict {}", p.name);
                } else {
                    let _ = write!(self.out, "{cty} {}", p.name);
                }
            }
        }
        self.out.push(')');
    }

    fn emit_function(
        &mut self,
        f: &Function,
        emit_c_name: &str,
        method_ctx: Option<(&str, &Type)>,
    ) {
        let ret_ty = f
            .ret_ty
            .as_ref()
            .map(|rt| self.resolve_ast_type(rt))
            .unwrap_or(Type::Unit);
        self.push_scope();
        if f.has_self {
            if let Some((_, st)) = method_ctx {
                self.set_local("self", st.clone(), f.self_inout);
            }
        }
        for p in &f.params {
            let pty = self.resolve_ast_type(&p.ty);
            if !p.is_inout {
                self.register_drop(&p.name, &pty);
            }
            self.set_local(&p.name, pty, p.is_inout);
        }

        if f.name == "main" && method_ctx.is_none() {
            self.out.push_str("int main(int argc, char** argv) {\n");
            self.out.push_str("    _fust_argc = argc;\n    _fust_argv = argv;\n");
            self.emit_block_body(&f.body, 1, ret_ty != Type::Unit);
            if ret_ty == Type::Unit {
                self.emit_drops_top(1);
                self.out.push_str("    return 0;\n");
            }
            self.out.push_str("}\n\n");
        } else {
            self.emit_fn_sig(f, emit_c_name, method_ctx.map(|(_, st)| st));
            self.out.push_str(" {\n");
            self.emit_block_body(&f.body, 1, ret_ty != Type::Unit);
            if ret_ty == Type::Unit {
                self.emit_drops_top(1);
            }
            self.out.push_str("}\n\n");
            if method_ctx.is_none() && f.params.is_empty() && ret_ty == Type::Unit && f.type_params.is_empty() {
                let _ = writeln!(
                    self.out,
                    "static void* _fust_tramp_{}(void* _arg) {{ (void)_arg; {emit_c_name}(); return NULL; }}\n",
                    f.name
                );
            }
            if method_ctx.is_none() && f.params.len() == 1 && ret_ty == Type::Unit && f.type_params.is_empty() {
                if let Some(arg_ty) = self.checked.spawned_arg_fns.get(&f.name) {
                    let acty = self.c_type(arg_ty);
                    let _ = writeln!(
                        self.out,
                        "static void* _fust_tramp_arg_{}(void* _p) {{ {acty}* _box = ({acty}*)_p; {acty} _val = *_box; free(_box); {emit_c_name}(_val); return NULL; }}\n",
                        f.name
                    );
                }
            }
        }

        self.pop_scope();
    }

    fn indent(&mut self, level: usize) {
        for _ in 0..level {
            self.out.push_str("    ");
        }
    }

    fn emit_block_body(&mut self, block: &Block, level: usize, return_tail: bool) {
        self.push_scope();
        for stmt in &block.stmts {
            self.emit_stmt(stmt, level);
        }
        if let Some(tail) = &block.tail {
            let expr_c = self.emit_expr(tail, level);
            if !expr_c.is_empty() {
                if return_tail {
                    let tail_ty = self.expr_type(tail.span, tail);
                    let cty = self.c_type(&tail_ty);
                    let tmp = self.next_tmp();
                    self.indent(level);
                    let _ = writeln!(self.out, "{cty} {tmp} = {expr_c};");
                    self.emit_drops_since(0, level);
                    self.indent(level);
                    let _ = writeln!(self.out, "return {tmp};");
                } else {
                    self.indent(level);
                    let _ = writeln!(self.out, "{expr_c};");
                    self.emit_drops_top(level);
                }
            } else {
                self.emit_drops_top(level);
            }
        } else {
            self.emit_drops_top(level);
        }
        self.pop_scope();
    }

    fn emit_stmt(&mut self, stmt: &Stmt, level: usize) {
        match stmt {
            Stmt::Let {
                name, ty, init, ..
            } => {
                let final_ty = ty
                    .as_ref()
                    .map(|t| self.resolve_ast_type(t))
                    .unwrap_or_else(|| self.expr_type(init.span, init));
                let cty = self.c_type(&final_ty);
                let val_c = self.emit_expr(init, level);
                self.register_drop(name, &final_ty);
                self.set_local(name, final_ty, false);
                self.indent(level);
                let _ = writeln!(self.out, "{cty} {name} = {val_c};");
            }
            Stmt::Assign { target, value, .. } => {
                let lhs = self.emit_expr(target, level);
                let rhs = self.emit_expr(value, level);
                self.indent(level);
                let _ = writeln!(self.out, "{lhs} = {rhs};");
            }
            Stmt::While { cond, body, .. } => {
                let c = self.emit_expr(cond, level);
                self.indent(level);
                let _ = writeln!(self.out, "while ({c}) {{");
                self.loop_drop_depth.push(self.drop_scopes.len());
                self.emit_block_body(body, level + 1, false);
                self.loop_drop_depth.pop();
                self.indent(level);
                self.out.push_str("}\n");
            }
            Stmt::ForRange {
                var,
                start,
                end,
                body,
                ..
            } => {
                let s = self.emit_expr(start, level);
                let e = self.emit_expr(end, level);
                let end_tmp = self.next_tmp();
                self.indent(level);
                let _ = writeln!(self.out, "int64_t {end_tmp} = {e};");
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "for (int64_t {var} = {s}; {var} < {end_tmp}; ++{var}) {{"
                );
                self.push_scope();
                self.set_local(var, Type::I64, false);
                self.loop_drop_depth.push(self.drop_scopes.len());
                self.emit_block_body(body, level + 1, false);
                self.loop_drop_depth.pop();
                self.pop_scope();
                self.indent(level);
                self.out.push_str("}\n");
            }
            Stmt::Loop { body, .. } => {
                self.indent(level);
                self.out.push_str("for (;;) {\n");
                self.loop_drop_depth.push(self.drop_scopes.len());
                self.emit_block_body(body, level + 1, false);
                self.loop_drop_depth.pop();
                self.indent(level);
                self.out.push_str("}\n");
            }
            Stmt::Arena { name, body, .. } => {
                self.indent(level);
                let _ = writeln!(self.out, "{{");
                self.indent(level + 1);
                let _ = writeln!(self.out, "FustArena {name} = fust_arena_new(65536);");
                self.emit_block_body(body, level + 1, false);
                self.indent(level + 1);
                let _ = writeln!(self.out, "fust_arena_free(&{name});");
                self.indent(level);
                let _ = writeln!(self.out, "}}");
            }
            Stmt::Return { value, .. } => {
                if let Some(v) = value {
                    let vc = self.emit_expr(v, level);
                    let vty = self.expr_type(v.span, v);
                    let cty = self.c_type(&vty);
                    let tmp = self.next_tmp();
                    self.indent(level);
                    let _ = writeln!(self.out, "{cty} {tmp} = {vc};");
                    self.emit_drops_since(0, level);
                    self.indent(level);
                    let _ = writeln!(self.out, "return {tmp};");
                } else {
                    self.emit_drops_since(0, level);
                    self.indent(level);
                    self.out.push_str("return;\n");
                }
            }
            Stmt::Become { call, .. } => {
                let cc = self.emit_expr(call, level);
                self.emit_drops_since(0, level);
                self.indent(level);
                let _ = writeln!(self.out, "FUST_MUSTTAIL return {cc};");
            }
            Stmt::Break(_) => {
                let d = self
                    .loop_drop_depth
                    .last()
                    .copied()
                    .unwrap_or(self.drop_scopes.len());
                self.emit_drops_since(d, level);
                self.indent(level);
                self.out.push_str("break;\n");
            }
            Stmt::Continue(_) => {
                let d = self
                    .loop_drop_depth
                    .last()
                    .copied()
                    .unwrap_or(self.drop_scopes.len());
                self.emit_drops_since(d, level);
                self.indent(level);
                self.out.push_str("continue;\n");
            }
            Stmt::Expr(expr) => {
                let c = self.emit_expr(expr, level);
                if !c.is_empty() {
                    self.indent(level);
                    let _ = writeln!(self.out, "{c};");
                }
            }
        }
    }

    fn emit_expr(&mut self, expr: &Expr, level: usize) -> String {
        match &expr.kind {
            ExprKind::Int(v) => format!("INT64_C({v})"),
            ExprKind::Float(s) => s.clone(),
            ExprKind::Str(s) => escape_c_str(s),
            ExprKind::Bool(b) => if *b { "true" } else { "false" }.into(),
            ExprKind::SelfVal => {
                if self.is_inout_var("self") {
                    "(*self)".into()
                } else {
                    "self".into()
                }
            }
            ExprKind::Ident(name) => {
                if self
                    .checked
                    .moved_spans
                    .contains(&(expr.span.start, expr.span.end))
                {
                    if let Some(ty) = self.lookup_local(name).cloned() {
                        match ty {
                            Type::FustString => return format!("fust_string_move(&({name}))"),
                            Type::Vec(_)
                            | Type::HashMap(_, _)
                            | Type::Mutex(_)
                            | Type::Channel(_) => {
                                let mangled = ty.mangle();
                                return format!("fust_{mangled}_move(&({name}))");
                            }
                            Type::TcpListener => return format!("fust_tcp_listener_move(&({name}))"),
                            Type::TcpStream => return format!("fust_tcp_stream_move(&({name}))"),
                            _ => {}
                        }
                    }
                }
                if self.is_inout_var(name) {
                    format!("(*{name})")
                } else {
                    name.clone()
                }
            }
            ExprKind::ArrayLit { elems } => {
                let aty = self.expr_type(expr.span, expr);
                let mangled = aty.mangle();
                let items: Vec<String> = elems.iter().map(|e| self.emit_expr(e, level)).collect();
                format!("(fust_{mangled}){{ .data = {{ {} }} }}", items.join(", "))
            }
            ExprKind::ArrayRepeat { val, count } => {
                let aty = self.expr_type(expr.span, expr);
                let mangled = aty.mangle();
                let vc = self.emit_expr(val, level);
                if vc == "INT64_C(0)" || vc == "false" || vc == "0.0" {
                    format!("(fust_{mangled}){{ .data = {{ 0 }} }}")
                } else {
                    let tmp = self.next_tmp();
                    self.indent(level);
                    let _ = writeln!(self.out, "fust_{mangled} {tmp};");
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "for (size_t _i = 0; _i < {count}; ++_i) {{ {tmp}.data[_i] = {vc}; }}"
                    );
                    tmp
                }
            }
            ExprKind::Index { base, index } => {
                let bty = self.expr_type(base.span, base);
                let bc = self.emit_expr(base, level);
                let ic = self.emit_expr(index, level);
                match bty {
                    Type::Vec(_) => {
                        format!("{bc}.data[fust_bounds_check((int64_t)({ic}), {bc}.len)]")
                    }
                    Type::Slice(_) => {
                        format!("{bc}.ptr[fust_bounds_check((int64_t)({ic}), {bc}.len)]")
                    }
                    Type::Array(_, len) => {
                        if self
                            .checked
                            .bounds_elided
                            .contains(&(index.span.start, index.span.end))
                        {
                            format!("{bc}.data[{ic}]")
                        } else {
                            format!("{bc}.data[fust_bounds_check((int64_t)({ic}), INT64_C({len}))]")
                        }
                    }
                    _ => format!("{bc}.data[{ic}]"),
                }
            }
            ExprKind::Unary { op, expr: inner } => {
                let ic = self.emit_expr(inner, level);
                match op {
                    UnaryOp::Neg => format!("(-{ic})"),
                    UnaryOp::Not => format!("(!{ic})"),
                }
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let l = self.emit_expr(lhs, level);
                let r = self.emit_expr(rhs, level);
                let op_s = match op {
                    BinaryOp::Add => "+",
                    BinaryOp::Sub => "-",
                    BinaryOp::Mul => "*",
                    BinaryOp::Div => "/",
                    BinaryOp::Rem => "%",
                    BinaryOp::Eq => "==",
                    BinaryOp::Ne => "!=",
                    BinaryOp::Lt => "<",
                    BinaryOp::Le => "<=",
                    BinaryOp::Gt => ">",
                    BinaryOp::Ge => ">=",
                    BinaryOp::And => "&&",
                    BinaryOp::Or => "||",
                };
                format!("({l} {op_s} {r})")
            }
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => {
                let rty = self.expr_type(receiver.span, receiver);
                if let Type::Array(ref elem, len) = rty {
                    if method == "len" {
                        return format!("INT64_C({len})");
                    }
                    if method == "as_slice" {
                        let rc = self.emit_expr(receiver, level);
                        let sl_mangled = Type::Slice(elem.clone()).mangle();
                        return format!("(fust_{sl_mangled}){{ .ptr = {rc}.data, .len = INT64_C({len}) }}");
                    }
                }
                if let Type::Vec(ref elem) = rty {
                    let mangled = rty.mangle();
                    let rc = self.emit_expr(receiver, level);
                    match method.as_str() {
                        "len" => return format!("{rc}.len"),
                        "push" => {
                            let ac = self.emit_expr(&args[0], level);
                            return format!("fust_{mangled}_push(&({rc}), {ac})");
                        }
                        "pop" => return format!("fust_{mangled}_pop(&({rc}))"),
                        "get" => {
                            let ic = self.emit_expr(&args[0], level);
                            return format!("{rc}.data[fust_bounds_check((int64_t)({ic}), {rc}.len)]");
                        }
                        "as_slice" => {
                            let sl_mangled = Type::Slice(elem.clone()).mangle();
                            return format!("(fust_{sl_mangled}){{ .ptr = {rc}.data, .len = {rc}.len }}");
                        }
                        "free" => return format!("fust_{mangled}_free(&({rc}))"),
                        _ => {}
                    }
                }
                if let Type::Slice(_) = rty {
                    if method == "len" {
                        let rc = self.emit_expr(receiver, level);
                        return format!("{rc}.len");
                    }
                }
                if rty == Type::FustString {
                    let rc = self.emit_expr(receiver, level);
                    match method.as_str() {
                        "len" => return format!("{rc}.len"),
                        "as_str" => return format!("{rc}.data"),
                        "push_str" => {
                            let ac = self.emit_expr(&args[0], level);
                            return format!("fust_string_push_str(&({rc}), {ac})");
                        }
                        "eq" => {
                            let ac = self.emit_expr(&args[0], level);
                            return format!("fust_string_eq({rc}, {ac})");
                        }
                        "starts_with" => {
                            let ac = self.emit_expr(&args[0], level);
                            return format!("fust_string_starts_with({rc}, {ac})");
                        }
                        "slice" => {
                            let s0 = self.emit_expr(&args[0], level);
                            let s1 = self.emit_expr(&args[1], level);
                            return format!("fust_string_slice({rc}, {s0}, {s1})");
                        }
                        "free" => return format!("fust_string_free(&({rc}))"),
                        _ => {}
                    }
                }
                if rty == Type::Thread && method == "join" {
                    let rc = self.emit_expr(receiver, level);
                    return format!("fust_thread_join({rc})");
                }
                if let Type::HashMap(_, _) = rty {
                    let mangled = rty.mangle();
                    let rc = self.emit_expr(receiver, level);
                    match method.as_str() {
                        "len" => return format!("{rc}.len"),
                        "insert" => {
                            let kc = self.emit_expr(&args[0], level);
                            let vc = self.emit_expr(&args[1], level);
                            return format!("fust_{mangled}_insert(&({rc}), {kc}, {vc})");
                        }
                        "contains" => {
                            let kc = self.emit_expr(&args[0], level);
                            return format!("fust_{mangled}_contains(&({rc}), {kc})");
                        }
                        "get_or" => {
                            let kc = self.emit_expr(&args[0], level);
                            let dc = self.emit_expr(&args[1], level);
                            return format!("fust_{mangled}_get_or(&({rc}), {kc}, {dc})");
                        }
                        "get" => {
                            let kc = self.emit_expr(&args[0], level);
                            return format!("fust_{mangled}_get_or(&({rc}), {kc}, 0)");
                        }
                        "free" => return format!("fust_{mangled}_free(&({rc}))"),
                        _ => {}
                    }
                }
                if rty == Type::TcpListener {
                    let rc = self.emit_expr(receiver, level);
                    match method.as_str() {
                        "accept" => return format!("fust_tcp_listener_accept(&({rc}))"),
                        "close" => return format!("fust_tcp_listener_close(&({rc}))"),
                        _ => {}
                    }
                }
                if rty == Type::TcpStream {
                    let rc = self.emit_expr(receiver, level);
                    match method.as_str() {
                        "write_str" => {
                            let ac = self.emit_expr(&args[0], level);
                            return format!("fust_tcp_stream_write_str(&({rc}), {ac})");
                        }
                        "read_str" => return format!("fust_tcp_stream_read_str(&({rc}))"),
                        "close" => return format!("fust_tcp_stream_close(&({rc}))"),
                        _ => {}
                    }
                }
                if let Type::Mutex(_) = rty {
                    let mangled = rty.mangle();
                    let rc = self.emit_expr(receiver, level);
                    match method.as_str() {
                        "get" => return format!("fust_{mangled}_get(&({rc}))"),
                        "set" => {
                            let ac = self.emit_expr(&args[0], level);
                            return format!("fust_{mangled}_set(&({rc}), {ac})");
                        }
                        "add" => {
                            let ac = self.emit_expr(&args[0], level);
                            return format!("fust_{mangled}_add(&({rc}), {ac})");
                        }
                        "share" => return format!("fust_{mangled}_share(&({rc}))"),
                        "free" => return format!("fust_{mangled}_free(&({rc}))"),
                        _ => {}
                    }
                }
                if let Type::Channel(_) = rty {
                    let mangled = rty.mangle();
                    let rc = self.emit_expr(receiver, level);
                    match method.as_str() {
                        "send" => {
                            let ac = self.emit_expr(&args[0], level);
                            return format!("fust_{mangled}_send(&({rc}), {ac})");
                        }
                        "recv" => return format!("fust_{mangled}_recv(&({rc}))"),
                        "share" => return format!("fust_{mangled}_share(&({rc}))"),
                        "free" => return format!("fust_{mangled}_free(&({rc}))"),
                        _ => {}
                    }
                }
                let tname = match &rty {
                    Type::Struct(n, _) | Type::Enum(n, _) => n.clone(),
                    _ => "unknown".into(),
                };
                let msig = self.checked.methods.get(&(tname.clone(), method.clone())).cloned();
                let rc = self.emit_expr(receiver, level);
                let mut call_args = Vec::new();
                if let Some(ref sig) = msig {
                    if sig.has_self {
                        if sig.self_inout {
                            call_args.push(format!("&({rc})"));
                        } else {
                            call_args.push(rc);
                        }
                    }
                    for (idx, a) in args.iter().enumerate() {
                        let is_inout = sig.params.get(idx).map(|(io, _)| *io).unwrap_or(false);
                        let ac = self.emit_expr(a, level);
                        if is_inout {
                            call_args.push(format!("&({ac})"));
                        } else {
                            call_args.push(ac);
                        }
                    }
                }
                format!("fust_method_{tname}_{method}({})", call_args.join(", "))
            }
            ExprKind::Call {
                callee,
                type_args,
                args,
            } => {
                if callee == "println" || callee == "print" || callee == "eprintln" || callee == "eprint" {
                    let stream = if callee.starts_with('e') { "stderr" } else { "stdout" };
                    self.emit_print_stream(callee == "println" || callee == "eprintln", stream, args, level);
                    return String::new();
                }
                if callee == "fs_write" {
                    let p = self.emit_expr(&args[0], level);
                    let c = self.emit_expr(&args[1], level);
                    return format!("fust_fs_write({p}, {c})");
                }
                if callee == "fs_read" {
                    let p = self.emit_expr(&args[0], level);
                    return format!("fust_fs_read({p})");
                }
                if callee == "fs_list_dir" {
                    let p = self.emit_expr(&args[0], level);
                    return format!("fust_fs_list_dir({p})");
                }
                if callee == "read_line" {
                    return "fust_read_line()".to_string();
                }
                if callee == "env_get" {
                    let name = self.emit_expr(&args[0], level);
                    return format!("fust_env_get({name})");
                }
                if callee == "exec_status" {
                    let cmd = self.emit_expr(&args[0], level);
                    return format!("fust_exec_status({cmd})");
                }
                if callee == "arg_count" {
                    return "fust_arg_count()".to_string();
                }
                if callee == "arg_get" {
                    let idx = self.emit_expr(&args[0], level);
                    return format!("fust_arg_get({idx})");
                }
                if callee == "exec_line" {
                    let cmd = self.emit_expr(&args[0], level);
                    return format!("fust_exec_line({cmd})");
                }
                if callee == "fb_init" {
                    return "fust_fb_init()".to_string();
                }
                if callee == "fb_width" {
                    return "fust_fb_width()".to_string();
                }
                if callee == "fb_height" {
                    return "fust_fb_height()".to_string();
                }
                if callee == "fb_clear" {
                    let rgb = self.emit_expr(&args[0], level);
                    return format!("fust_fb_clear({rgb})");
                }
                if callee == "fb_rect" {
                    let x = self.emit_expr(&args[0], level);
                    let y = self.emit_expr(&args[1], level);
                    let w = self.emit_expr(&args[2], level);
                    let h = self.emit_expr(&args[3], level);
                    let rgb = self.emit_expr(&args[4], level);
                    return format!("fust_fb_rect({x}, {y}, {w}, {h}, {rgb})");
                }
                if callee == "fb_text" {
                    let x = self.emit_expr(&args[0], level);
                    let y = self.emit_expr(&args[1], level);
                    let s = self.emit_expr(&args[2], level);
                    let rgb = self.emit_expr(&args[3], level);
                    return format!("fust_fb_text({x}, {y}, {s}, {rgb})");
                }
                if callee == "fb_present" {
                    return "fust_fb_present()".to_string();
                }
                if callee == "fb_poll_key" {
                    return "fust_fb_poll_key()".to_string();
                }
                if callee == "fb_mouse_x" {
                    return "fust_fb_mouse_x()".to_string();
                }
                if callee == "fb_mouse_y" {
                    return "fust_fb_mouse_y()".to_string();
                }
                if callee == "fb_mouse_btn" {
                    return "fust_fb_mouse_btn()".to_string();
                }
                if callee == "fb_sleep_ms" {
                    let ms = self.emit_expr(&args[0], level);
                    return format!("fust_fb_sleep_ms({ms})");
                }
                if callee == "sys_cpu_pct" {
                    return "fust_sys_cpu_pct()".to_string();
                }
                if callee == "sys_mem_pct" {
                    return "fust_sys_mem_pct()".to_string();
                }
                if callee == "sys_uptime_str" {
                    return "fust_sys_uptime_str()".to_string();
                }
                if callee == "sys_getcwd" {
                    return "fust_sys_getcwd()".to_string();
                }
                if callee == "sys_spawn_pipe" {
                    let cmd = self.emit_expr(&args[0], level);
                    return format!("fust_sys_spawn_pipe({cmd})");
                }
                if callee == "sys_atoi" {
                    let s = self.emit_expr(&args[0], level);
                    return format!("fust_sys_atoi({s})");
                }
                if callee == "sys_unlink" {
                    let p = self.emit_expr(&args[0], level);
                    return format!("fust_sys_unlink({p})");
                }
                if callee == "sys_kill" {
                    let pid = self.emit_expr(&args[0], level);
                    let sig = self.emit_expr(&args[1], level);
                    return format!("fust_sys_kill({pid}, {sig})");
                }
                if callee == "sys_rename" {
                    let a = self.emit_expr(&args[0], level);
                    let b = self.emit_expr(&args[1], level);
                    return format!("fust_sys_rename({a}, {b})");
                }
                if callee == "thread_spawn" {
                    if let ExprKind::Ident(fn_name) = &args[0].kind {
                        if args.len() == 1 {
                            return format!("fust_thread_spawn_raw(_fust_tramp_{fn_name})");
                        } else if args.len() == 2 {
                            let arg_ty = self.expr_type(args[1].span, &args[1]);
                            let acty = self.c_type(&arg_ty);
                            let ac = self.emit_expr(&args[1], level);
                            let box_tmp = self.next_tmp();
                            self.indent(level);
                            let _ = writeln!(self.out, "{acty}* {box_tmp} = ({acty}*)malloc(sizeof({acty}));");
                            self.indent(level);
                            let _ = writeln!(self.out, "*{box_tmp} = {ac};");
                            return format!("fust_thread_spawn_with_arg(_fust_tramp_arg_{fn_name}, {box_tmp})");
                        }
                    }
                }
                let sig = self.checked.functions.get(callee).cloned();
                let mut emit_callee = callee.clone();
                if let Some(ref s) = sig {
                    if !s.type_params.is_empty() {
                        let concrete: Vec<Type> = if !type_args.is_empty() {
                            type_args.iter().map(|t| self.resolve_ast_type(t)).collect()
                        } else {
                            let mut map = HashMap::new();
                            for (a, (_, pt)) in args.iter().zip(s.params.iter()) {
                                let at = self.expr_type(a.span, a);
                                unify_simple(pt, &at, &mut map);
                            }
                            s.type_params
                                .iter()
                                .map(|tp| map.get(tp).cloned().unwrap_or(Type::I64))
                                .collect()
                        };
                        let mangled: Vec<String> = concrete.iter().map(|t| t.mangle()).collect();
                        emit_callee = format!("{callee}__G_{}", mangled.join("_"));
                    }
                }
                let mut arg_strs = Vec::new();
                for (idx, a) in args.iter().enumerate() {
                    let is_inout = sig
                        .as_ref()
                        .and_then(|s| s.params.get(idx))
                        .map(|(io, _)| *io)
                        .unwrap_or(false);
                    let ac = self.emit_expr(a, level);
                    if is_inout {
                        arg_strs.push(format!("&({ac})"));
                    } else {
                        arg_strs.push(ac);
                    }
                }
                if self.checked.extern_fns.contains(callee) {
                    format!("{callee}({})", arg_strs.join(", "))
                } else {
                    format!("fust_fn_{emit_callee}({})", arg_strs.join(", "))
                }
            }
            ExprKind::PathUnit { enum_name, variant } => {
                let ety = self.expr_type(expr.span, expr);
                let mangled = ety.mangle();
                let tag = self.variant_tag(enum_name, variant);
                format!("(fust_{mangled}){{ .tag = {tag} }}")
            }
            ExprKind::PathCall {
                enum_name,
                variant,
                args,
            } => {
                if enum_name == "Mutex" && variant == "new" {
                    let mty = self.expr_type(expr.span, expr);
                    let mangled = mty.mangle();
                    let vc = self.emit_expr(&args[0], level);
                    return format!("fust_{mangled}_new({vc})");
                }
                if enum_name == "Channel" && variant == "new" {
                    let cty = self.expr_type(expr.span, expr);
                    let mangled = cty.mangle();
                    return format!("fust_{mangled}_new()");
                }
                if enum_name == "HashMap" && variant == "new" {
                    let mty = self.expr_type(expr.span, expr);
                    let mangled = mty.mangle();
                    return format!("fust_{mangled}_new()");
                }
                if enum_name == "TcpListener" && variant == "bind" {
                    let h = self.emit_expr(&args[0], level);
                    let p = self.emit_expr(&args[1], level);
                    return format!("fust_tcp_listener_bind({h}, {p})");
                }
                if enum_name == "TcpStream" && variant == "connect" {
                    let h = self.emit_expr(&args[0], level);
                    let p = self.emit_expr(&args[1], level);
                    return format!("fust_tcp_stream_connect({h}, {p})");
                }
                if enum_name == "Vec" && variant == "new" {
                    let vty = self.expr_type(expr.span, expr);
                    let mangled = vty.mangle();
                    return format!("fust_{mangled}_new()");
                }
                if enum_name == "String" && variant == "new" {
                    return "fust_string_new()".into();
                }
                if enum_name == "String" && variant == "from" {
                    let ac = self.emit_expr(&args[0], level);
                    return format!("fust_string_from({ac})");
                }
                let ety = self.expr_type(expr.span, expr);
                let mangled = ety.mangle();
                let tag = self.variant_tag(enum_name, variant);
                let mut fields_c = Vec::new();
                for (idx, a) in args.iter().enumerate() {
                    let ac = self.emit_expr(a, level);
                    fields_c.push(format!(".f{idx} = {ac}"));
                }
                format!(
                    "(fust_{mangled}){{ .tag = {tag}, .data = {{ .v_{variant} = {{ {} }} }} }}",
                    fields_c.join(", ")
                )
            }
            ExprKind::Field { base, field } => {
                let bc = self.emit_expr(base, level);
                format!("{bc}.{field}")
            }
            ExprKind::StructLit { name: _, fields } => {
                let sty = self.expr_type(expr.span, expr);
                let mangled = sty.mangle();
                let inits: Vec<String> = fields
                    .iter()
                    .map(|(fnm, fe)| {
                        let fc = self.emit_expr(fe, level);
                        format!(".{fnm} = {fc}")
                    })
                    .collect();
                format!("(fust_{mangled}){{ {} }}", inits.join(", "))
            }
            ExprKind::If {
                cond,
                then_branch,
                else_branch,
            } => {
                let ty = self.expr_type(expr.span, expr);
                let cc = self.emit_expr(cond, level);
                if ty != Type::Unit && else_branch.is_some() {
                    let tmp = self.next_tmp();
                    let cty = self.c_type(&ty);
                    self.indent(level);
                    let _ = writeln!(self.out, "{cty} {tmp};");
                    self.indent(level);
                    let _ = writeln!(self.out, "if ({cc}) {{");
                    self.emit_block_assign(then_branch, &tmp, level + 1);
                    self.indent(level);
                    self.out.push_str("} else {\n");
                    self.emit_block_assign(else_branch.as_ref().unwrap(), &tmp, level + 1);
                    self.indent(level);
                    self.out.push_str("}\n");
                    tmp
                } else {
                    self.indent(level);
                    let _ = writeln!(self.out, "if ({cc}) {{");
                    self.emit_block_body(then_branch, level + 1, false);
                    if let Some(eb) = else_branch {
                        self.indent(level);
                        self.out.push_str("} else {\n");
                        self.emit_block_body(eb, level + 1, false);
                    }
                    self.indent(level);
                    self.out.push_str("}\n");
                    String::new()
                }
            }
            ExprKind::Match { scrutinee, arms } => {
                self.emit_match(expr.span, scrutinee, arms, level)
            }
            ExprKind::Block(b) => {
                let ty = self.expr_type(expr.span, expr);
                if ty != Type::Unit {
                    let tmp = self.next_tmp();
                    let cty = self.c_type(&ty);
                    self.indent(level);
                    let _ = writeln!(self.out, "{cty} {tmp};");
                    self.indent(level);
                    self.out.push_str("{\n");
                    self.emit_block_assign(b, &tmp, level + 1);
                    self.indent(level);
                    self.out.push_str("}\n");
                    tmp
                } else {
                    self.indent(level);
                    self.out.push_str("{\n");
                    self.emit_block_body(b, level + 1, false);
                    self.indent(level);
                    self.out.push_str("}\n");
                    String::new()
                }
            }
        }
    }

    fn variant_tag(&self, enum_name: &str, variant: &str) -> usize {
        self.checked
            .enums
            .get(enum_name)
            .and_then(|e| e.variants.iter().position(|(n, _)| n == variant))
            .unwrap_or(0)
    }

    fn emit_match(
        &mut self,
        match_span: Span,
        scrutinee: &Expr,
        arms: &[MatchArm],
        level: usize,
    ) -> String {
        let sty = self.expr_type(scrutinee.span, scrutinee);
        let sc = self.emit_expr(scrutinee, level);
        let scrut_var = self.next_tmp();
        let scrut_cty = self.c_type(&sty);
        self.indent(level);
        let _ = writeln!(self.out, "{scrut_cty} {scrut_var} = {sc};");

        let res_ty = self
            .checked
            .expr_types
            .get(&(match_span.start, match_span.end))
            .map(|t| self.subst(t))
            .unwrap_or(Type::Unit);
        let has_val = res_ty != Type::Unit;
        let res_var = if has_val {
            let rv = self.next_tmp();
            let rcty = self.c_type(&res_ty);
            self.indent(level);
            let _ = writeln!(self.out, "{rcty} {rv} = {{0}};");
            Some(rv)
        } else {
            None
        };

        for (idx, arm) in arms.iter().enumerate() {
            let cond = match &arm.pattern {
                Pattern::Wildcard(_) => "true".to_string(),
                Pattern::Int(v, _) => format!("{scrut_var} == INT64_C({v})"),
                Pattern::Bool(b, _) => {
                    format!("{scrut_var} == {}", if *b { "true" } else { "false" })
                }
                Pattern::Ident(name, _) => {
                    if let Type::Enum(ename, _) = &sty {
                        if let Some(einfo) = self.checked.enums.get(ename) {
                            if let Some(tag) = einfo
                                .variants
                                .iter()
                                .position(|(vn, vf)| vn == name && vf.is_empty())
                            {
                                format!("{scrut_var}.tag == {tag}")
                            } else {
                                "true".to_string()
                            }
                        } else {
                            "true".to_string()
                        }
                    } else {
                        "true".to_string()
                    }
                }
                Pattern::Variant { variant, .. } => {
                    if let Type::Enum(ename, _) = &sty {
                        let tag = self.variant_tag(ename, variant);
                        format!("{scrut_var}.tag == {tag}")
                    } else {
                        "false".to_string()
                    }
                }
            };

            self.indent(level);
            if idx == 0 {
                let _ = writeln!(self.out, "if ({cond}) {{");
            } else if cond == "true" {
                let _ = writeln!(self.out, "else {{");
            } else {
                let _ = writeln!(self.out, "else if ({cond}) {{");
            }

            self.push_scope();
            match &arm.pattern {
                Pattern::Ident(name, _) => {
                    let is_unit_var = matches!(&sty, Type::Enum(en, _) if self.checked.enums.get(en).map(|ei| ei.variants.iter().any(|(vn, vf)| vn == name && vf.is_empty())).unwrap_or(false));
                    if !is_unit_var {
                        let cty = self.c_type(&sty);
                        self.indent(level + 1);
                        let _ = writeln!(self.out, "{cty} {name} = {scrut_var};");
                        self.set_local(name, sty.clone(), false);
                    }
                }
                Pattern::Variant {
                    variant, bindings, ..
                } => {
                    if let Type::Enum(ename, eargs) = &sty {
                        if let Some(einfo) = self.checked.enums.get(ename).cloned() {
                            if let Some((_, vfields)) =
                                einfo.variants.iter().find(|(vn, _)| vn == variant)
                            {
                                let mut map = HashMap::new();
                                for (tp, ea) in einfo.type_params.iter().zip(eargs.iter()) {
                                    map.insert(tp.clone(), ea.clone());
                                }
                                for (bidx, (bname, fty)) in
                                    bindings.iter().zip(vfields.iter()).enumerate()
                                {
                                    let conc = subst_map(fty, &map);
                                    let bcty = self.c_type(&conc);
                                    self.indent(level + 1);
                                    let _ = writeln!(
                                        self.out,
                                        "{bcty} {bname} = {scrut_var}.data.v_{variant}.f{bidx};"
                                    );
                                    self.set_local(bname, conc, false);
                                }
                            }
                        }
                    }
                }
                _ => {}
            }

            let body_c = self.emit_expr(&arm.body, level + 1);
            if let Some(rv) = &res_var {
                if !body_c.is_empty() {
                    self.indent(level + 1);
                    let _ = writeln!(self.out, "{rv} = {body_c};");
                }
            } else if !body_c.is_empty() {
                self.indent(level + 1);
                let _ = writeln!(self.out, "{body_c};");
            }
            self.pop_scope();

            self.indent(level);
            self.out.push_str("}\n");
        }

        res_var.unwrap_or_default()
    }

    fn emit_block_assign(&mut self, block: &Block, target: &str, level: usize) {
        self.push_scope();
        for stmt in &block.stmts {
            self.emit_stmt(stmt, level);
        }
        if let Some(tail) = &block.tail {
            let val = self.emit_expr(tail, level);
            if !val.is_empty() {
                self.indent(level);
                let _ = writeln!(self.out, "{target} = {val};");
            }
        }
        self.pop_scope();
    }

    fn emit_print_stream(&mut self, newline: bool, stream: &str, args: &[Expr], level: usize) {
        if args.is_empty() {
            if newline {
                self.indent(level);
                let _ = writeln!(self.out, "fputc('\\n', {stream});");
            }
            return;
        }
        for (idx, a) in args.iter().enumerate() {
            if idx > 0 {
                self.indent(level);
                let _ = writeln!(self.out, "fputc(' ', {stream});");
            }
            let ty = self.expr_type(a.span, a);
            let ac = self.emit_expr(a, level);
            self.indent(level);
            match ty {
                Type::Str => {
                    let _ = writeln!(self.out, "fputs({ac}, {stream});");
                }
                Type::FustString => {
                    let _ = writeln!(self.out, "fputs({ac}.data, {stream});");
                }
                Type::I64 | Type::I32 => {
                    let _ = writeln!(self.out, "fprintf({stream}, \"%\" PRId64, (int64_t)({ac}));");
                }
                Type::U64 | Type::U32 => {
                    let _ = writeln!(self.out, "fprintf({stream}, \"%\" PRIu64, (uint64_t)({ac}));");
                }
                Type::F64 | Type::F32 => {
                    let _ = writeln!(self.out, "fprintf({stream}, \"%g\", (double)({ac}));");
                }
                Type::Bool => {
                    let _ = writeln!(self.out, "fputs(({ac}) ? \"true\" : \"false\", {stream});");
                }
                _ => {
                    let _ = writeln!(self.out, "fputs(\"<value>\", {stream});");
                }
            }
        }
        if newline {
            self.indent(level);
            let _ = writeln!(self.out, "fputc('\\n', {stream});");
        }
    }

    fn infer_expr_type(&self, expr: &Expr) -> Type {
        match &expr.kind {
            ExprKind::Int(_) => Type::I64,
            ExprKind::Float(_) => Type::F64,
            ExprKind::Str(_) => Type::Str,
            ExprKind::Bool(_) => Type::Bool,
            ExprKind::SelfVal => self.lookup_local("self").cloned().unwrap_or(Type::Unknown),
            ExprKind::Ident(n) => self.lookup_local(n).cloned().unwrap_or(Type::I64),
            ExprKind::ArrayLit { elems } => {
                let et = elems
                    .first()
                    .map(|e| self.infer_expr_type(e))
                    .unwrap_or(Type::I64);
                Type::Array(Box::new(et), elems.len())
            }
            ExprKind::ArrayRepeat { val, count } => {
                Type::Array(Box::new(self.infer_expr_type(val)), *count)
            }
            ExprKind::Index { base, .. } => match self.infer_expr_type(base) {
                Type::Array(elem, _) => *elem,
                _ => Type::I64,
            },
            ExprKind::Unary { expr: inner, .. } => self.infer_expr_type(inner),
            ExprKind::Binary { op, lhs, .. } => match op {
                BinaryOp::Eq
                | BinaryOp::Ne
                | BinaryOp::Lt
                | BinaryOp::Le
                | BinaryOp::Gt
                | BinaryOp::Ge
                | BinaryOp::And
                | BinaryOp::Or => Type::Bool,
                _ => self.infer_expr_type(lhs),
            },
            ExprKind::MethodCall {
                receiver, method, ..
            } => {
                let rty = self.infer_expr_type(receiver);
                if matches!(rty, Type::Array(_, _)) && method == "len" {
                    return Type::I64;
                }
                if let Type::Struct(n, _) | Type::Enum(n, _) = rty {
                    if let Some(ms) = self.checked.methods.get(&(n, method.clone())) {
                        return ms.ret.clone();
                    }
                }
                Type::Unit
            }
            ExprKind::Call { callee, .. } => {
                if callee == "println" || callee == "print" || callee == "eprintln" || callee == "eprint" {
                    Type::Unit
                } else if callee == "env_get" || callee == "fs_read" || callee == "fs_list_dir" || callee == "read_line" {
                    Type::FustString
                } else if callee == "exec_status" || callee == "arg_count" {
                    Type::I32
                } else if callee == "fs_write" {
                    Type::Bool
                } else {
                    self.checked
                        .functions
                        .get(callee)
                        .map(|s| self.subst(&s.ret))
                        .unwrap_or(Type::Unit)
                }
            }
            ExprKind::PathUnit { enum_name, .. } | ExprKind::PathCall { enum_name, .. } => {
                Type::Enum(enum_name.clone(), Vec::new())
            }
            ExprKind::Field { base, field } => {
                let bt = self.infer_expr_type(base);
                if let Type::Struct(sname, _) = bt {
                    if let Some(sinfo) = self.checked.structs.get(&sname) {
                        if let Some((_, ft)) = sinfo.fields.iter().find(|(n, _)| n == field) {
                            return self.subst(ft);
                        }
                    }
                }
                Type::I64
            }
            ExprKind::StructLit { name, .. } => Type::Struct(name.clone(), Vec::new()),
            ExprKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                if else_branch.is_some() {
                    then_branch
                        .tail
                        .as_ref()
                        .map(|t| self.infer_expr_type(t))
                        .unwrap_or(Type::Unit)
                } else {
                    Type::Unit
                }
            }
            ExprKind::Match { arms, .. } => arms
                .first()
                .map(|a| self.infer_expr_type(&a.body))
                .unwrap_or(Type::Unit),
            ExprKind::Block(b) => b
                .tail
                .as_ref()
                .map(|t| self.infer_expr_type(t))
                .unwrap_or(Type::Unit),
        }
    }
}

fn unify_simple(pattern: &Type, concrete: &Type, map: &mut HashMap<String, Type>) {
    match (pattern, concrete) {
        (Type::Param(p), c) if !matches!(c, Type::Unknown | Type::Param(_)) => {
            map.entry(p.clone()).or_insert_with(|| c.clone());
        }
        (Type::Array(e1, l1), Type::Array(e2, l2)) if l1 == l2 => {
            unify_simple(e1, e2, map);
        }
        (Type::Struct(n1, a1), Type::Struct(n2, a2)) if n1 == n2 && a1.len() == a2.len() => {
            for (x, y) in a1.iter().zip(a2.iter()) {
                unify_simple(x, y, map);
            }
        }
        (Type::Enum(n1, a1), Type::Enum(n2, a2)) if n1 == n2 && a1.len() == a2.len() => {
            for (x, y) in a1.iter().zip(a2.iter()) {
                unify_simple(x, y, map);
            }
        }
        _ => {}
    }
}

fn subst_map(ty: &Type, map: &HashMap<String, Type>) -> Type {
    match ty {
        Type::Param(p) => map.get(p).cloned().unwrap_or_else(|| ty.clone()),
        Type::Array(e, l) => Type::Array(Box::new(subst_map(e, map)), *l),
        Type::Struct(n, args) => {
            Type::Struct(n.clone(), args.iter().map(|a| subst_map(a, map)).collect())
        }
        Type::Enum(n, args) => {
            Type::Enum(n.clone(), args.iter().map(|a| subst_map(a, map)).collect())
        }
        _ => ty.clone(),
    }
}

fn escape_c_str(s: &str) -> String {
    let mut out = String::from("\"");
    for ch in s.chars() {
        match ch {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
