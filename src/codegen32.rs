/// Direct GrapeLang AST -> Native Windows x86-32 (i686) PE32 machine code generator!
/// Supports both Console (CUI) and Win32 GUI 32-bit BGRA framebuffer applications with zero CRT/linker.
/// User functions use cdecl; Win32 API calls and WNDPROC use stdcall; integer/pointer slots are 32-bit.

use std::collections::HashMap;

use crate::ast::*;
use crate::codegen::CompileStats;
use crate::pe::{build_pe32, Pe32BuildInput};
use crate::x86::{AbsTarget, Asm32, Cond32, Reg32};

const FB_W: i32 = 480;
const FB_H: i32 = 270;

const IAT_GET_STD_HANDLE: usize = 0;
const IAT_WRITE_FILE: usize = 1;
const IAT_EXIT_PROCESS: usize = 2;
const IAT_SLEEP: usize = 3;
const IAT_GET_TICK_COUNT: usize = 4;
const IAT_GET_MODULE_HANDLE: usize = 5;
const IAT_VIRTUAL_ALLOC: usize = 6;
const IAT_REGISTER_CLASS: usize = 7;
const IAT_CREATE_WINDOW_EX: usize = 8;
const IAT_DEF_WINDOW_PROC: usize = 9;
const IAT_PEEK_MESSAGE: usize = 10;
const IAT_TRANSLATE_MESSAGE: usize = 11;
const IAT_DISPATCH_MESSAGE: usize = 12;
const IAT_GET_DC: usize = 13;
const IAT_RELEASE_DC: usize = 14;
const IAT_GET_ASYNC_KEY_STATE: usize = 15;
const IAT_GET_CURSOR_POS: usize = 16;
const IAT_SCREEN_TO_CLIENT: usize = 17;
const IAT_POST_QUIT_MESSAGE: usize = 18;
const IAT_GET_CLIENT_RECT: usize = 19;
const IAT_GET_FOREGROUND_WINDOW: usize = 20;
const IAT_STRETCH_DI_BITS: usize = 21;

fn build_import_table_32() -> Vec<(&'static str, Vec<&'static str>)> {
    vec![
        (
            "KERNEL32.dll",
            vec![
                "GetStdHandle",     // 0
                "WriteFile",        // 1
                "ExitProcess",      // 2
                "Sleep",            // 3
                "GetTickCount",     // 4 (XP+ compatible!)
                "GetModuleHandleA", // 5
                "VirtualAlloc",     // 6
            ],
        ),
        (
            "USER32.dll",
            vec![
                "RegisterClassA",   // 7
                "CreateWindowExA",  // 8
                "DefWindowProcA",   // 9
                "PeekMessageA",     // 10
                "TranslateMessage", // 11
                "DispatchMessageA", // 12
                "GetDC",            // 13
                "ReleaseDC",        // 14
                "GetAsyncKeyState", // 15
                "GetCursorPos",     // 16
                "ScreenToClient",   // 17
                "PostQuitMessage",     // 18
                "GetClientRect",       // 19
                "GetForegroundWindow", // 20
            ],
        ),
        (
            "GDI32.dll",
            vec![
                "StretchDIBits", // 21
            ],
        ),
    ]
}

#[derive(Clone, Copy, Debug)]
struct LocalSlot {
    offset: i32,
    ty: Ty,
}

#[derive(Clone, Copy, Debug)]
struct GlobalSlot {
    index: usize,
    ty: Ty,
}

struct LoopCtx {
    break_label: usize,
    cont_label: usize,
}

pub struct Codegen32 {
    asm: Asm32,
    rdata: Vec<u8>,
    data_count: usize,
    globals: HashMap<String, GlobalSlot>,
    fn_labels: HashMap<String, usize>,
    fn_rets: HashMap<String, Ty>,
    fn_params: HashMap<String, Vec<Ty>>,

    // Internal system global slots (in .data, 4 bytes each)
    g_hwnd: usize,
    g_fb: usize,
    g_scale: usize,
    g_quit: usize,

    // Runtime labels
    rt_print_str: usize,
    rt_print_cstr: usize,
    rt_print_i32: usize,
    rt_print_bool: usize,
    rt_print_nl: usize,
    rt_assert_fail: usize,
    rt_wndproc: usize,
    rt_win_open: usize,
    rt_win_poll: usize,
    rt_win_clear: usize,
    rt_win_rect: usize,
    rt_win_present: usize,
    rt_win_mouse: usize,
    rt_win_key: usize,

    // Common rdata
    str_true: (usize, usize),
    str_false: (usize, usize),
    str_nl: (usize, usize),
    str_assert_pfx: (usize, usize),
    str_wnd_cls: (usize, usize),
    bmi_off: usize,

    // Per-function state
    locals: HashMap<String, LocalSlot>,
    next_slot: i32,
    cur_ret_label: usize,
    cur_frame_size: i32,
    loops: Vec<LoopCtx>,
}

impl Codegen32 {
    pub fn compile(prog: &Program, gui: bool) -> Result<(Vec<u8>, CompileStats), String> {
        let mut cg = Self {
            asm: Asm32::new(),
            rdata: Vec::new(),
            data_count: 0,
            globals: HashMap::new(),
            fn_labels: HashMap::new(),
            fn_rets: HashMap::new(),
            fn_params: HashMap::new(),
            g_hwnd: 0,
            g_fb: 0,
            g_scale: 0,
            g_quit: 0,
            rt_print_str: 0,
            rt_print_cstr: 0,
            rt_print_i32: 0,
            rt_print_bool: 0,
            rt_print_nl: 0,
            rt_assert_fail: 0,
            rt_wndproc: 0,
            rt_win_open: 0,
            rt_win_poll: 0,
            rt_win_clear: 0,
            rt_win_rect: 0,
            rt_win_present: 0,
            rt_win_mouse: 0,
            rt_win_key: 0,
            str_true: (0, 0),
            str_false: (0, 0),
            str_nl: (0, 0),
            str_assert_pfx: (0, 0),
            str_wnd_cls: (0, 0),
            bmi_off: 0,
            locals: HashMap::new(),
            next_slot: 0,
            cur_ret_label: 0,
            cur_frame_size: 0,
            loops: Vec::new(),
        };

        cg.g_hwnd = cg.alloc_sys_global();
        cg.g_fb = cg.alloc_sys_global();
        cg.g_scale = cg.alloc_sys_global();
        cg.g_quit = cg.alloc_sys_global();

        cg.str_true = cg.intern_bytes(b"true");
        cg.str_false = cg.intern_bytes(b"false");
        cg.str_nl = cg.intern_bytes(b"\r\n");
        cg.str_assert_pfx = cg.intern_bytes(b"ASSERTION FAILED at line ");
        cg.str_wnd_cls = cg.intern_bytes(b"GrapeWinCls");

        while cg.rdata.len() % 4 != 0 {
            cg.rdata.push(0);
        }
        cg.bmi_off = cg.rdata.len();
        let mut bmi = [0u8; 40];
        bmi[0..4].copy_from_slice(&40u32.to_le_bytes());
        bmi[4..8].copy_from_slice(&FB_W.to_le_bytes());
        bmi[8..12].copy_from_slice(&(-FB_H).to_le_bytes());
        bmi[12..14].copy_from_slice(&1u16.to_le_bytes());
        bmi[14..16].copy_from_slice(&32u16.to_le_bytes());
        cg.rdata.extend_from_slice(&bmi);

        cg.rt_print_str = cg.asm.new_label();
        cg.rt_print_cstr = cg.asm.new_label();
        cg.rt_print_i32 = cg.asm.new_label();
        cg.rt_print_bool = cg.asm.new_label();
        cg.rt_print_nl = cg.asm.new_label();
        cg.rt_assert_fail = cg.asm.new_label();
        cg.rt_wndproc = cg.asm.new_label();
        cg.rt_win_open = cg.asm.new_label();
        cg.rt_win_poll = cg.asm.new_label();
        cg.rt_win_clear = cg.asm.new_label();
        cg.rt_win_rect = cg.asm.new_label();
        cg.rt_win_present = cg.asm.new_label();
        cg.rt_win_mouse = cg.asm.new_label();
        cg.rt_win_key = cg.asm.new_label();

        for g in &prog.globals {
            let idx = cg.data_count;
            cg.data_count += 1;
            cg.globals.insert(g.name.clone(), GlobalSlot { index: idx, ty: g.ty });
        }

        for f in &prog.functions {
            let lbl = cg.asm.new_label();
            cg.fn_labels.insert(f.name.clone(), lbl);
            cg.fn_rets.insert(f.name.clone(), f.ret);
            cg.fn_params
                .insert(f.name.clone(), f.params.iter().map(|p| p.ty).collect());
        }

        if !cg.fn_labels.contains_key("main") {
            return Err("No `main` function or top-level statements found!".to_string());
        }

        // 1. Entry point `_start`
        let entry_offset = cg.asm.pos() as u32;
        cg.asm.push(Reg32::Ebp);
        cg.asm.mov_rr(Reg32::Ebp, Reg32::Esp);

        cg.locals.clear();
        for g in &prog.globals {
            let slot = cg.globals[&g.name];
            cg.compile_expr(&g.init)?;
            cg.asm.mov_data_r(slot.index, Reg32::Eax);
        }

        let main_lbl = cg.fn_labels["main"];
        cg.asm.call_label(main_lbl);

        let main_ret = cg.fn_rets["main"];
        if main_ret == Ty::I64 {
            cg.asm.push(Reg32::Eax);
        } else {
            cg.asm.push_imm(0);
        }
        cg.asm.call_iat(IAT_EXIT_PROCESS);

        // 2. Emit inline zero-CRT console + Win32 GUI runtime
        cg.emit_runtime();

        // 3. Compile user functions
        for f in &prog.functions {
            cg.compile_function(f)?;
        }

        cg.asm.resolve_labels()?;

        let data_bytes = vec![0u8; cg.data_count.max(1) * 4];
        let stats = CompileStats {
            text_bytes: cg.asm.code.len(),
            rdata_bytes: cg.rdata.len(),
            data_bytes: data_bytes.len(),
            functions: prog.functions.len(),
            globals: prog.globals.len(),
        };

        let exe = build_pe32(Pe32BuildInput {
            text: cg.asm.code,
            rdata: cg.rdata,
            data: data_bytes,
            entry_offset,
            abs_fixups: cg.asm.abs_fixups,
            imports: build_import_table_32(),
            subsystem: if gui { 2 } else { 3 },
        });

        Ok((exe, stats))
    }

    fn alloc_sys_global(&mut self) -> usize {
        let idx = self.data_count;
        self.data_count += 1;
        idx
    }

    fn intern_bytes(&mut self, bytes: &[u8]) -> (usize, usize) {
        let off = self.rdata.len();
        self.rdata.extend_from_slice(bytes);
        self.rdata.push(0);
        (off, bytes.len())
    }

    fn emit_runtime(&mut self) {
        // ---- __gw_print_str(cdecl: [ebp+8]=ptr, [ebp+12]=len) ----
        self.asm.bind(self.rt_print_str);
        self.asm.push(Reg32::Ebp);
        self.asm.mov_rr(Reg32::Ebp, Reg32::Esp);
        self.asm.sub_ri32(Reg32::Esp, 16); // written dword at [ebp-4]
        self.asm.push_imm(-11); // STD_OUTPUT_HANDLE
        self.asm.call_iat(IAT_GET_STD_HANDLE);
        self.asm.push_imm(0); // lpOverlapped
        self.asm.lea_ebp(Reg32::Ecx, -4);
        self.asm.push(Reg32::Ecx); // lpNumberOfBytesWritten
        self.asm.push_ebp(12); // len
        self.asm.push_ebp(8); // ptr
        self.asm.push(Reg32::Eax); // hFile
        self.asm.call_iat(IAT_WRITE_FILE);
        self.asm.mov_rr(Reg32::Esp, Reg32::Ebp);
        self.asm.pop(Reg32::Ebp);
        self.asm.ret();

        // ---- __gw_print_cstr(cdecl: [ebp+8]=ptr) ----
        self.asm.bind(self.rt_print_cstr);
        self.asm.push(Reg32::Ebp);
        self.asm.mov_rr(Reg32::Ebp, Reg32::Esp);
        self.asm.mov_r_ebp(Reg32::Ecx, 8);
        self.asm.mov_ri32(Reg32::Edx, 0);
        let l_clen = self.asm.new_label();
        let l_cdone = self.asm.new_label();
        self.asm.test_rr(Reg32::Ecx, Reg32::Ecx);
        self.asm.jcc(Cond32::E, l_cdone);
        self.asm.bind(l_clen);
        self.asm.code.extend_from_slice(&[0x80, 0x3C, 0x11, 0x00]); // cmp byte ptr [ecx+edx], 0
        self.asm.jcc(Cond32::E, l_cdone);
        self.asm.inc_r(Reg32::Edx);
        self.asm.jmp(l_clen);
        self.asm.bind(l_cdone);
        self.asm.push(Reg32::Edx);
        self.asm.push(Reg32::Ecx);
        self.asm.call_label(self.rt_print_str);
        self.asm.add_ri32(Reg32::Esp, 8);
        self.asm.pop(Reg32::Ebp);
        self.asm.ret();

        // ---- __gw_print_nl() ----
        self.asm.bind(self.rt_print_nl);
        self.asm.push(Reg32::Ebp);
        self.asm.mov_rr(Reg32::Ebp, Reg32::Esp);
        self.asm.push_imm(self.str_nl.1 as i32);
        self.asm.push_abs(AbsTarget::Rdata, self.str_nl.0);
        self.asm.call_label(self.rt_print_str);
        self.asm.add_ri32(Reg32::Esp, 8);
        self.asm.pop(Reg32::Ebp);
        self.asm.ret();

        // ---- __gw_print_bool(cdecl: [ebp+8]=0/1) ----
        self.asm.bind(self.rt_print_bool);
        self.asm.push(Reg32::Ebp);
        self.asm.mov_rr(Reg32::Ebp, Reg32::Esp);
        let l_false = self.asm.new_label();
        let l_done = self.asm.new_label();
        self.asm.mov_r_ebp(Reg32::Eax, 8);
        self.asm.test_rr(Reg32::Eax, Reg32::Eax);
        self.asm.jcc(Cond32::E, l_false);
        self.asm.push_imm(self.str_true.1 as i32);
        self.asm.push_abs(AbsTarget::Rdata, self.str_true.0);
        self.asm.jmp(l_done);
        self.asm.bind(l_false);
        self.asm.push_imm(self.str_false.1 as i32);
        self.asm.push_abs(AbsTarget::Rdata, self.str_false.0);
        self.asm.bind(l_done);
        self.asm.call_label(self.rt_print_str);
        self.asm.add_ri32(Reg32::Esp, 8);
        self.asm.pop(Reg32::Ebp);
        self.asm.ret();

        // ---- __gw_print_i32(cdecl: [ebp+8]=signed 32-bit, handles i32::MIN!) ----
        self.asm.bind(self.rt_print_i32);
        self.asm.push(Reg32::Ebp);
        self.asm.mov_rr(Reg32::Ebp, Reg32::Esp);
        self.asm.push(Reg32::Ebx);
        self.asm.push(Reg32::Esi);
        self.asm.push(Reg32::Edi);
        self.asm.sub_ri32(Reg32::Esp, 32); // digit buffer ends at [ebp-12]
        let l_pos = self.asm.new_label();
        let l_loop = self.asm.new_label();
        let l_after_sign = self.asm.new_label();
        self.asm.mov_r_ebp(Reg32::Eax, 8);
        self.asm.lea_ebp(Reg32::Esi, -12);
        self.asm.mov_ri32(Reg32::Edi, 0); // is_neg
        self.asm.mov_ri32(Reg32::Ebx, 10);
        self.asm.test_rr(Reg32::Eax, Reg32::Eax);
        self.asm.jcc(Cond32::Ge, l_pos);
        self.asm.mov_ri32(Reg32::Edi, 1);
        self.asm.neg_r(Reg32::Eax);
        self.asm.bind(l_pos);
        self.asm.bind(l_loop);
        self.asm.dec_r(Reg32::Esi);
        self.asm.xor_rr(Reg32::Edx, Reg32::Edx); // unsigned div handles 0x80000000 cleanly!
        self.asm.div_r(Reg32::Ebx);
        self.asm.add_ri32(Reg32::Edx, b'0' as i32);
        self.asm.mov_rr(Reg32::Ecx, Reg32::Eax);
        self.asm.mov_rr(Reg32::Eax, Reg32::Edx);
        self.asm.mov_mem_byte_al(Reg32::Esi);
        self.asm.mov_rr(Reg32::Eax, Reg32::Ecx);
        self.asm.test_rr(Reg32::Eax, Reg32::Eax);
        self.asm.jcc(Cond32::Ne, l_loop);
        self.asm.test_rr(Reg32::Edi, Reg32::Edi);
        self.asm.jcc(Cond32::E, l_after_sign);
        self.asm.dec_r(Reg32::Esi);
        self.asm.mov_ri32(Reg32::Eax, b'-' as i32);
        self.asm.mov_mem_byte_al(Reg32::Esi);
        self.asm.bind(l_after_sign);
        self.asm.lea_ebp(Reg32::Edx, -12);
        self.asm.sub_rr(Reg32::Edx, Reg32::Esi);
        self.asm.push(Reg32::Edx);
        self.asm.push(Reg32::Esi);
        self.asm.call_label(self.rt_print_str);
        self.asm.add_ri32(Reg32::Esp, 8);
        self.asm.add_ri32(Reg32::Esp, 32);
        self.asm.pop(Reg32::Edi);
        self.asm.pop(Reg32::Esi);
        self.asm.pop(Reg32::Ebx);
        self.asm.pop(Reg32::Ebp);
        self.asm.ret();

        // ---- __gw_assert_fail(cdecl: [ebp+8]=line) ----
        self.asm.bind(self.rt_assert_fail);
        self.asm.push(Reg32::Ebp);
        self.asm.mov_rr(Reg32::Ebp, Reg32::Esp);
        self.asm.push_imm(self.str_assert_pfx.1 as i32);
        self.asm.push_abs(AbsTarget::Rdata, self.str_assert_pfx.0);
        self.asm.call_label(self.rt_print_str);
        self.asm.add_ri32(Reg32::Esp, 8);
        self.asm.push_ebp(8);
        self.asm.call_label(self.rt_print_i32);
        self.asm.add_ri32(Reg32::Esp, 4);
        self.asm.call_label(self.rt_print_nl);
        self.asm.push_imm(1);
        self.asm.call_iat(IAT_EXIT_PROCESS);

        // ---- __gw_wndproc(stdcall: [esp+4]=hwnd, [esp+8]=msg, [esp+12]=wparam, [esp+16]=lparam) ----
        self.asm.bind(self.rt_wndproc);
        let l_default = self.asm.new_label();
        let l_close = self.asm.new_label();
        self.asm.mov_r_mem_disp(Reg32::Eax, Reg32::Esp, 8); // msg
        self.asm.mov_ri32(Reg32::Ecx, 0x0010); // WM_CLOSE
        self.asm.cmp_rr(Reg32::Eax, Reg32::Ecx);
        self.asm.jcc(Cond32::E, l_close);
        self.asm.mov_ri32(Reg32::Ecx, 0x0002); // WM_DESTROY
        self.asm.cmp_rr(Reg32::Eax, Reg32::Ecx);
        self.asm.jcc(Cond32::Ne, l_default);
        self.asm.bind(l_close);
        self.asm.push(Reg32::Ebp);
        self.asm.mov_rr(Reg32::Ebp, Reg32::Esp);
        self.asm.mov_ri32(Reg32::Eax, 1);
        self.asm.mov_data_r(self.g_quit, Reg32::Eax);
        self.asm.push_imm(0);
        self.asm.call_iat(IAT_POST_QUIT_MESSAGE);
        self.asm.xor_rr(Reg32::Eax, Reg32::Eax);
        self.asm.pop(Reg32::Ebp);
        self.asm.ret_imm(16); // stdcall 4 args
        self.asm.bind(l_default);
        self.asm.jmp_iat(IAT_DEF_WINDOW_PROC);

        // ---- __gw_win_open(cdecl: [ebp+8]=title_cstr, [ebp+12]=scale) ----
        self.asm.bind(self.rt_win_open);
        self.asm.push(Reg32::Ebp);
        self.asm.mov_rr(Reg32::Ebp, Reg32::Esp);
        self.asm.sub_ri32(Reg32::Esp, 64); // hInstance at [ebp-4], WNDCLASSA(40B) at [ebp-48..-8]
        self.asm.mov_r_ebp(Reg32::Eax, 12);
        self.asm.mov_data_r(self.g_scale, Reg32::Eax);

        // Zero WNDCLASSA (10 dwords)
        self.asm.xor_rr(Reg32::Eax, Reg32::Eax);
        for k in 0..10 {
            self.asm.mov_ebp_r(-48 + k * 4, Reg32::Eax);
        }

        // hInstance = GetModuleHandleA(NULL)
        self.asm.push_imm(0);
        self.asm.call_iat(IAT_GET_MODULE_HANDLE);
        self.asm.mov_ebp_r(-4, Reg32::Eax);

        // WNDCLASSA (x86 offsets: lpfnWndProc=4, hInstance=16, lpszClassName=36)
        self.asm.mov_r_label(Reg32::Ecx, self.rt_wndproc);
        self.asm.mov_ebp_r(-48 + 4, Reg32::Ecx);
        self.asm.mov_ebp_r(-48 + 16, Reg32::Eax);
        self.asm.mov_r_abs(Reg32::Ecx, AbsTarget::Rdata, self.str_wnd_cls.0);
        self.asm.mov_ebp_r(-48 + 36, Reg32::Ecx);

        self.asm.lea_ebp(Reg32::Ecx, -48);
        self.asm.push(Reg32::Ecx);
        self.asm.call_iat(IAT_REGISTER_CLASS);

        // Allocate framebuffer: 480 * 270 * 4 = 518400 bytes
        self.asm.push_imm(0x04); // PAGE_READWRITE
        self.asm.push_imm(0x3000); // MEM_COMMIT | MEM_RESERVE
        self.asm.push_imm(FB_W * FB_H * 4);
        self.asm.push_imm(0);
        self.asm.call_iat(IAT_VIRTUAL_ALLOC);
        self.asm.mov_data_r(self.g_fb, Reg32::Eax);

        // CreateWindowExA(0, cls, title, WS_OVERLAPPEDWINDOW|WS_VISIBLE, CW_USEDEFAULT, CW_USEDEFAULT, w, h, 0, 0, hInst, 0)
        self.asm.push_imm(0); // lpParam
        self.asm.push_ebp(-4); // hInstance
        self.asm.push_imm(0); // hMenu
        self.asm.push_imm(0); // hWndParent
        // height = FB_H * scale + 39
        self.asm.mov_r_ebp(Reg32::Ecx, 12);
        self.asm.mov_ri32(Reg32::Eax, FB_H);
        self.asm.imul_rr(Reg32::Eax, Reg32::Ecx);
        self.asm.add_ri32(Reg32::Eax, 39);
        self.asm.push(Reg32::Eax);
        // width = FB_W * scale + 16
        self.asm.mov_ri32(Reg32::Eax, FB_W);
        self.asm.imul_rr(Reg32::Eax, Reg32::Ecx);
        self.asm.add_ri32(Reg32::Eax, 16);
        self.asm.push(Reg32::Eax);
        self.asm.push_imm(0x8000_0000u32 as i32); // CW_USEDEFAULT (Y)
        self.asm.push_imm(0x8000_0000u32 as i32); // CW_USEDEFAULT (X)
        self.asm.push_imm(0x10CF_0000); // WS_OVERLAPPEDWINDOW | WS_VISIBLE
        self.asm.push_ebp(8); // title
        self.asm.push_abs(AbsTarget::Rdata, self.str_wnd_cls.0);
        self.asm.push_imm(0); // dwExStyle
        self.asm.call_iat(IAT_CREATE_WINDOW_EX);
        self.asm.mov_data_r(self.g_hwnd, Reg32::Eax);
        self.asm.mov_rr(Reg32::Esp, Reg32::Ebp);
        self.asm.pop(Reg32::Ebp);
        self.asm.ret();

        // ---- __gw_win_poll() -> eax=1 running, eax=0 quit ----
        self.asm.bind(self.rt_win_poll);
        self.asm.push(Reg32::Ebp);
        self.asm.mov_rr(Reg32::Ebp, Reg32::Esp);
        self.asm.sub_ri32(Reg32::Esp, 32); // MSG(28B) at [ebp-32]
        let l_ploop = self.asm.new_label();
        let l_pdone = self.asm.new_label();
        let l_pquit = self.asm.new_label();
        self.asm.bind(l_ploop);
        self.asm.push_imm(1); // PM_REMOVE
        self.asm.push_imm(0);
        self.asm.push_imm(0);
        self.asm.push_imm(0);
        self.asm.lea_ebp(Reg32::Ecx, -32);
        self.asm.push(Reg32::Ecx);
        self.asm.call_iat(IAT_PEEK_MESSAGE);
        self.asm.test_rr(Reg32::Eax, Reg32::Eax);
        self.asm.jcc(Cond32::E, l_pdone);
        // Check MSG.message (x86 offset +4) == WM_QUIT (0x12)
        self.asm.mov_r_ebp(Reg32::Eax, -32 + 4);
        self.asm.mov_ri32(Reg32::Ecx, 0x12);
        self.asm.cmp_rr(Reg32::Eax, Reg32::Ecx);
        self.asm.jcc(Cond32::E, l_pquit);
        self.asm.lea_ebp(Reg32::Ecx, -32);
        self.asm.push(Reg32::Ecx);
        self.asm.call_iat(IAT_TRANSLATE_MESSAGE);
        self.asm.lea_ebp(Reg32::Ecx, -32);
        self.asm.push(Reg32::Ecx);
        self.asm.call_iat(IAT_DISPATCH_MESSAGE);
        self.asm.jmp(l_ploop);
        self.asm.bind(l_pquit);
        self.asm.mov_ri32(Reg32::Eax, 1);
        self.asm.mov_data_r(self.g_quit, Reg32::Eax);
        self.asm.bind(l_pdone);
        self.asm.mov_r_data(Reg32::Ecx, self.g_quit);
        self.asm.mov_ri32(Reg32::Eax, 1);
        self.asm.sub_rr(Reg32::Eax, Reg32::Ecx);
        self.asm.mov_rr(Reg32::Esp, Reg32::Ebp);
        self.asm.pop(Reg32::Ebp);
        self.asm.ret();

        // ---- __gw_win_clear(cdecl: [ebp+8]=rgb) ----
        self.asm.bind(self.rt_win_clear);
        self.asm.push(Reg32::Ebp);
        self.asm.mov_rr(Reg32::Ebp, Reg32::Esp);
        self.asm.push(Reg32::Edi);
        self.asm.mov_r_ebp(Reg32::Eax, 8);
        self.asm.mov_r_data(Reg32::Edi, self.g_fb);
        self.asm.mov_ri32(Reg32::Ecx, FB_W * FB_H);
        self.asm.rep_stosd();
        self.asm.pop(Reg32::Edi);
        self.asm.pop(Reg32::Ebp);
        self.asm.ret();

        // ---- __gw_win_rect(cdecl: x, y, w, h, rgb) ----
        self.asm.bind(self.rt_win_rect);
        self.asm.push(Reg32::Ebp);
        self.asm.mov_rr(Reg32::Ebp, Reg32::Esp);
        self.asm.push(Reg32::Ebx);
        self.asm.push(Reg32::Esi);
        self.asm.push(Reg32::Edi);
        // [ebp+8]=x, [ebp+12]=y, [ebp+16]=w, [ebp+20]=h, [ebp+24]=color
        self.asm.sub_ri32(Reg32::Esp, 16); // [ebp-16]=x0, [ebp-20]=y0, [ebp-24]=x1, [ebp-28]=y1
        self.asm.mov_r_ebp(Reg32::Eax, 8); // x0
        self.asm.mov_r_ebp(Reg32::Ecx, 16); // w
        self.asm.add_rr(Reg32::Ecx, Reg32::Eax); // x1
        self.asm.mov_r_ebp(Reg32::Edx, 12); // y0
        self.asm.mov_r_ebp(Reg32::Ebx, 20); // h
        self.asm.add_rr(Reg32::Ebx, Reg32::Edx); // y1

        let l_r_ret = self.asm.new_label();
        let l_cx0 = self.asm.new_label();
        let l_cy0 = self.asm.new_label();
        let l_cx1 = self.asm.new_label();
        let l_cy1 = self.asm.new_label();
        self.asm.mov_ri32(Reg32::Esi, 0);
        self.asm.cmp_rr(Reg32::Eax, Reg32::Esi);
        self.asm.jcc(Cond32::Ge, l_cx0);
        self.asm.mov_ri32(Reg32::Eax, 0);
        self.asm.bind(l_cx0);
        self.asm.cmp_rr(Reg32::Edx, Reg32::Esi);
        self.asm.jcc(Cond32::Ge, l_cy0);
        self.asm.mov_ri32(Reg32::Edx, 0);
        self.asm.bind(l_cy0);
        self.asm.mov_ri32(Reg32::Esi, FB_W);
        self.asm.cmp_rr(Reg32::Ecx, Reg32::Esi);
        self.asm.jcc(Cond32::Le, l_cx1);
        self.asm.mov_ri32(Reg32::Ecx, FB_W);
        self.asm.bind(l_cx1);
        self.asm.mov_ri32(Reg32::Esi, FB_H);
        self.asm.cmp_rr(Reg32::Ebx, Reg32::Esi);
        self.asm.jcc(Cond32::Le, l_cy1);
        self.asm.mov_ri32(Reg32::Ebx, FB_H);
        self.asm.bind(l_cy1);
        self.asm.cmp_rr(Reg32::Eax, Reg32::Ecx);
        self.asm.jcc(Cond32::Ge, l_r_ret);
        self.asm.cmp_rr(Reg32::Edx, Reg32::Ebx);
        self.asm.jcc(Cond32::Ge, l_r_ret);

        self.asm.mov_ebp_r(-16, Reg32::Eax); // x0
        self.asm.mov_ebp_r(-20, Reg32::Edx); // y0
        self.asm.mov_ebp_r(-24, Reg32::Ecx); // x1
        self.asm.mov_ebp_r(-28, Reg32::Ebx); // y1

        // esi = fb + (y0 * FB_W + x0) * 4
        self.asm.mov_r_data(Reg32::Esi, self.g_fb);
        self.asm.mov_rr(Reg32::Eax, Reg32::Edx);
        self.asm.mov_ri32(Reg32::Ecx, FB_W);
        self.asm.imul_rr(Reg32::Eax, Reg32::Ecx);
        self.asm.mov_r_ebp(Reg32::Ecx, -16);
        self.asm.add_rr(Reg32::Eax, Reg32::Ecx);
        self.asm.shl_ri8(Reg32::Eax, 2);
        self.asm.add_rr(Reg32::Esi, Reg32::Eax);

        self.asm.mov_r_ebp(Reg32::Edx, 24); // color
        let l_ry = self.asm.new_label();
        let l_rx = self.asm.new_label();
        self.asm.bind(l_ry);
        self.asm.mov_rr(Reg32::Edi, Reg32::Esi);
        self.asm.mov_r_ebp(Reg32::Ecx, -16); // x = x0
        self.asm.mov_r_ebp(Reg32::Ebx, -24); // x1
        self.asm.bind(l_rx);
        self.asm.mov_mem_r32(Reg32::Edi, Reg32::Edx);
        self.asm.add_ri32(Reg32::Edi, 4);
        self.asm.inc_r(Reg32::Ecx);
        self.asm.cmp_rr(Reg32::Ecx, Reg32::Ebx);
        self.asm.jcc(Cond32::L, l_rx);

        self.asm.add_ri32(Reg32::Esi, FB_W * 4);
        self.asm.mov_r_ebp(Reg32::Eax, -20);
        self.asm.inc_r(Reg32::Eax);
        self.asm.mov_ebp_r(-20, Reg32::Eax);
        self.asm.mov_r_ebp(Reg32::Ebx, -28);
        self.asm.cmp_rr(Reg32::Eax, Reg32::Ebx);
        self.asm.jcc(Cond32::L, l_ry);

        self.asm.bind(l_r_ret);
        self.asm.add_ri32(Reg32::Esp, 16);
        self.asm.pop(Reg32::Edi);
        self.asm.pop(Reg32::Esi);
        self.asm.pop(Reg32::Ebx);
        self.asm.pop(Reg32::Ebp);
        self.asm.ret();

        // ---- __gw_win_present() ----
        self.asm.bind(self.rt_win_present);
        self.asm.push(Reg32::Ebp);
        self.asm.mov_rr(Reg32::Ebp, Reg32::Esp);
        self.asm.sub_ri32(Reg32::Esp, 24); // hdc at [ebp-4], RECT(16B) at [ebp-20]
        self.asm.lea_ebp(Reg32::Ecx, -20);
        self.asm.push(Reg32::Ecx);
        self.asm.push_data(self.g_hwnd);
        self.asm.call_iat(IAT_GET_CLIENT_RECT);
        self.asm.push_data(self.g_hwnd);
        self.asm.call_iat(IAT_GET_DC);
        self.asm.mov_ebp_r(-4, Reg32::Eax);

        // StretchDIBits(hdc, 0, 0, dstW, dstH, 0, 0, FB_W, FB_H, fb, bmi, 0, SRCCOPY)
        self.asm.push_imm(0x00CC_0020); // SRCCOPY
        self.asm.push_imm(0); // DIB_RGB_COLORS
        self.asm.push_abs(AbsTarget::Rdata, self.bmi_off);
        self.asm.push_data(self.g_fb);
        self.asm.push_imm(FB_H);
        self.asm.push_imm(FB_W);
        self.asm.push_imm(0); // ySrc
        self.asm.push_imm(0); // xSrc
        self.asm.push_ebp(-20 + 12); // RECT.bottom
        self.asm.push_ebp(-20 + 8); // RECT.right
        self.asm.push_imm(0); // yDest
        self.asm.push_imm(0); // xDest
        self.asm.push(Reg32::Eax); // hdc
        self.asm.call_iat(IAT_STRETCH_DI_BITS);

        self.asm.push_ebp(-4); // hdc
        self.asm.push_data(self.g_hwnd);
        self.asm.call_iat(IAT_RELEASE_DC);
        self.asm.mov_rr(Reg32::Esp, Reg32::Ebp);
        self.asm.pop(Reg32::Ebp);
        self.asm.ret();

        // ---- __gw_win_mouse(cdecl: [ebp+8]=0 for X, 1 for Y) ----
        self.asm.bind(self.rt_win_mouse);
        self.asm.push(Reg32::Ebp);
        self.asm.mov_rr(Reg32::Ebp, Reg32::Esp);
        self.asm.sub_ri32(Reg32::Esp, 24); // POINT(8B) at [ebp-8], RECT(16B) at [ebp-24]
        self.asm.lea_ebp(Reg32::Ecx, -8);
        self.asm.push(Reg32::Ecx);
        self.asm.call_iat(IAT_GET_CURSOR_POS);
        self.asm.lea_ebp(Reg32::Ecx, -8);
        self.asm.push(Reg32::Ecx);
        self.asm.push_data(self.g_hwnd);
        self.asm.call_iat(IAT_SCREEN_TO_CLIENT);
        self.asm.lea_ebp(Reg32::Ecx, -24);
        self.asm.push(Reg32::Ecx);
        self.asm.push_data(self.g_hwnd);
        self.asm.call_iat(IAT_GET_CLIENT_RECT);
        let l_my = self.asm.new_label();
        let l_mdone = self.asm.new_label();
        self.asm.mov_r_ebp(Reg32::Eax, 8);
        self.asm.test_rr(Reg32::Eax, Reg32::Eax);
        self.asm.jcc(Cond32::Ne, l_my);
        // X = pt.x * FB_W / max(1, rect.right)
        self.asm.mov_r_ebp(Reg32::Eax, -8);
        self.asm.mov_ri32(Reg32::Ecx, FB_W);
        self.asm.imul_rr(Reg32::Eax, Reg32::Ecx);
        self.asm.mov_r_ebp(Reg32::Ecx, -24 + 8);
        self.asm.test_rr(Reg32::Ecx, Reg32::Ecx);
        let l_xd = self.asm.new_label();
        self.asm.jcc(Cond32::G, l_xd);
        self.asm.mov_ri32(Reg32::Ecx, 1);
        self.asm.bind(l_xd);
        self.asm.cdq();
        self.asm.idiv_r(Reg32::Ecx);
        self.asm.jmp(l_mdone);
        self.asm.bind(l_my);
        // Y = pt.y * FB_H / max(1, rect.bottom)
        self.asm.mov_r_ebp(Reg32::Eax, -8 + 4);
        self.asm.mov_ri32(Reg32::Ecx, FB_H);
        self.asm.imul_rr(Reg32::Eax, Reg32::Ecx);
        self.asm.mov_r_ebp(Reg32::Ecx, -24 + 12);
        self.asm.test_rr(Reg32::Ecx, Reg32::Ecx);
        let l_yd = self.asm.new_label();
        self.asm.jcc(Cond32::G, l_yd);
        self.asm.mov_ri32(Reg32::Ecx, 1);
        self.asm.bind(l_yd);
        self.asm.cdq();
        self.asm.idiv_r(Reg32::Ecx);
        self.asm.bind(l_mdone);
        self.asm.mov_rr(Reg32::Esp, Reg32::Ebp);
        self.asm.pop(Reg32::Ebp);
        self.asm.ret();

        // ---- __gw_win_key(cdecl: [ebp+8]=vk) -> 1 only if our window is foreground AND key is down ----
        self.asm.bind(self.rt_win_key);
        self.asm.push(Reg32::Ebp);
        self.asm.mov_rr(Reg32::Ebp, Reg32::Esp);
        self.asm.call_iat(IAT_GET_FOREGROUND_WINDOW);
        self.asm.mov_r_data(Reg32::Ecx, self.g_hwnd);
        let l_k_active = self.asm.new_label();
        self.asm.cmp_rr(Reg32::Eax, Reg32::Ecx);
        self.asm.jcc(Cond32::E, l_k_active);
        self.asm.xor_rr(Reg32::Eax, Reg32::Eax);
        self.asm.pop(Reg32::Ebp);
        self.asm.ret();
        self.asm.bind(l_k_active);
        self.asm.push_ebp(8);
        self.asm.call_iat(IAT_GET_ASYNC_KEY_STATE);
        self.asm.shr_ri8(Reg32::Eax, 15);
        self.asm.mov_ri32(Reg32::Ecx, 1);
        self.asm.and_rr(Reg32::Eax, Reg32::Ecx);
        self.asm.pop(Reg32::Ebp);
        self.asm.ret();
    }

    fn alloc_local(&mut self, name: &str, ty: Ty) -> i32 {
        self.next_slot += 1;
        let off = -self.next_slot * 4;
        self.locals.insert(name.to_string(), LocalSlot { offset: off, ty });
        off
    }

    fn count_locals_stmt(s: &Stmt) -> i32 {
        match s {
            Stmt::VarDecl { .. } => 1,
            Stmt::If {
                then_body,
                elifs,
                else_body,
                ..
            } => {
                let mut c: i32 = then_body.iter().map(Self::count_locals_stmt).sum();
                for (_, eb) in elifs {
                    c += eb.iter().map(Self::count_locals_stmt).sum::<i32>();
                }
                c += else_body.iter().map(Self::count_locals_stmt).sum::<i32>();
                c
            }
            Stmt::While { body, .. } => body.iter().map(Self::count_locals_stmt).sum(),
            Stmt::ForRange { body, .. } => 2 + body.iter().map(Self::count_locals_stmt).sum::<i32>(),
            _ => 0,
        }
    }

    fn count_temps_expr(e: &Expr) -> i32 {
        match e {
            Expr::Call { args, .. } => {
                args.len() as i32 + args.iter().map(Self::count_temps_expr).sum::<i32>()
            }
            Expr::Bin { lhs, rhs, .. } => Self::count_temps_expr(lhs) + Self::count_temps_expr(rhs),
            Expr::Unary { expr, .. } => Self::count_temps_expr(expr),
            Expr::Ternary {
                cond,
                then_e,
                else_e,
            } => {
                Self::count_temps_expr(cond)
                    + Self::count_temps_expr(then_e)
                    + Self::count_temps_expr(else_e)
            }
            Expr::FStr(parts) => parts
                .iter()
                .map(|p| match p {
                    FStrPart::Expr(ex) => Self::count_temps_expr(ex),
                    _ => 0,
                })
                .sum(),
            _ => 0,
        }
    }

    fn count_temps_stmt(s: &Stmt) -> i32 {
        match s {
            Stmt::VarDecl { init, .. } => Self::count_temps_expr(init),
            Stmt::Assign { expr, .. } => Self::count_temps_expr(expr),
            Stmt::Return(Some(e)) | Stmt::Expr(e) => Self::count_temps_expr(e),
            Stmt::Assert { cond, .. } => Self::count_temps_expr(cond),
            Stmt::If {
                cond,
                then_body,
                elifs,
                else_body,
            } => {
                let mut c = Self::count_temps_expr(cond)
                    + then_body.iter().map(Self::count_temps_stmt).sum::<i32>()
                    + else_body.iter().map(Self::count_temps_stmt).sum::<i32>();
                for (ec, eb) in elifs {
                    c += Self::count_temps_expr(ec)
                        + eb.iter().map(Self::count_temps_stmt).sum::<i32>();
                }
                c
            }
            Stmt::While { cond, body } => {
                Self::count_temps_expr(cond) + body.iter().map(Self::count_temps_stmt).sum::<i32>()
            }
            Stmt::ForRange {
                start, end, body, ..
            } => {
                Self::count_temps_expr(start)
                    + Self::count_temps_expr(end)
                    + body.iter().map(Self::count_temps_stmt).sum::<i32>()
            }
            _ => 0,
        }
    }

    fn compile_function(&mut self, f: &Function) -> Result<(), String> {
        let lbl = self.fn_labels[&f.name];
        self.asm.bind(lbl);
        self.locals.clear();
        self.next_slot = 0;
        self.cur_ret_label = self.asm.new_label();

        let param_slots = f.params.len() as i32;
        let body_slots: i32 = f.body.iter().map(Self::count_locals_stmt).sum();
        let temp_slots: i32 = f.body.iter().map(Self::count_temps_stmt).sum::<i32>() + 16;
        let total_bytes = (param_slots + body_slots + temp_slots) * 4 + 32;
        self.cur_frame_size = (total_bytes + 15) & !15;

        self.asm.push(Reg32::Ebp);
        self.asm.mov_rr(Reg32::Ebp, Reg32::Esp);
        self.asm.sub_ri32(Reg32::Esp, self.cur_frame_size);

        // cdecl args are at [ebp+8], [ebp+12], ...
        for (idx, p) in f.params.iter().enumerate() {
            let off = self.alloc_local(&p.name, p.ty);
            let caller_off = 8 + (idx as i32) * 4;
            self.asm.mov_r_ebp(Reg32::Eax, caller_off);
            self.asm.mov_ebp_r(off, Reg32::Eax);
        }

        for s in &f.body {
            self.compile_stmt(s)?;
        }

        self.asm.bind(self.cur_ret_label);
        self.asm.mov_rr(Reg32::Esp, Reg32::Ebp);
        self.asm.pop(Reg32::Ebp);
        self.asm.ret();
        Ok(())
    }

    fn expr_ty(&self, e: &Expr) -> Ty {
        match e {
            Expr::Int(_) => Ty::I64,
            Expr::Bool(_) => Ty::Bool,
            Expr::Str(_) | Expr::FStr(_) => Ty::Str,
            Expr::Var(n) => self
                .locals
                .get(n)
                .map(|l| l.ty)
                .or_else(|| self.globals.get(n).map(|g| g.ty))
                .unwrap_or(Ty::I64),
            Expr::Bin { op, .. } => match op {
                BinOp::Eq
                | BinOp::Neq
                | BinOp::Lt
                | BinOp::Le
                | BinOp::Gt
                | BinOp::Ge
                | BinOp::And
                | BinOp::Or => Ty::Bool,
                _ => Ty::I64,
            },
            Expr::Unary { op, .. } => match op {
                UnOp::Not => Ty::Bool,
                _ => Ty::I64,
            },
            Expr::Ternary { then_e, .. } => self.expr_ty(then_e),
            Expr::Call { name, .. } => self.fn_rets.get(name).copied().unwrap_or(Ty::I64),
        }
    }

    fn compile_stmt(&mut self, s: &Stmt) -> Result<(), String> {
        match s {
            Stmt::Pass => Ok(()),
            Stmt::VarDecl { name, ty, init, .. } => {
                let resolved_ty = ty.unwrap_or_else(|| self.expr_ty(init));
                self.compile_expr(init)?;
                let off = self.alloc_local(name, resolved_ty);
                self.asm.mov_ebp_r(off, Reg32::Eax);
                Ok(())
            }
            Stmt::Assign { name, expr } => {
                self.compile_expr(expr)?;
                if let Some(loc) = self.locals.get(name).copied() {
                    self.asm.mov_ebp_r(loc.offset, Reg32::Eax);
                } else if let Some(gl) = self.globals.get(name).copied() {
                    self.asm.mov_data_r(gl.index, Reg32::Eax);
                } else {
                    return Err(format!("Undefined variable '{}' in assignment", name));
                }
                Ok(())
            }
            Stmt::If {
                cond,
                then_body,
                elifs,
                else_body,
            } => {
                let l_end = self.asm.new_label();
                let mut l_next = self.asm.new_label();
                self.compile_expr(cond)?;
                self.asm.test_rr(Reg32::Eax, Reg32::Eax);
                self.asm.jcc(Cond32::E, l_next);
                for st in then_body {
                    self.compile_stmt(st)?;
                }
                self.asm.jmp(l_end);
                for (ec, eb) in elifs {
                    self.asm.bind(l_next);
                    l_next = self.asm.new_label();
                    self.compile_expr(ec)?;
                    self.asm.test_rr(Reg32::Eax, Reg32::Eax);
                    self.asm.jcc(Cond32::E, l_next);
                    for st in eb {
                        self.compile_stmt(st)?;
                    }
                    self.asm.jmp(l_end);
                }
                self.asm.bind(l_next);
                for st in else_body {
                    self.compile_stmt(st)?;
                }
                self.asm.bind(l_end);
                Ok(())
            }
            Stmt::While { cond, body } => {
                let l_top = self.asm.new_label();
                let l_end = self.asm.new_label();
                self.loops.push(LoopCtx {
                    break_label: l_end,
                    cont_label: l_top,
                });
                self.asm.bind(l_top);
                self.compile_expr(cond)?;
                self.asm.test_rr(Reg32::Eax, Reg32::Eax);
                self.asm.jcc(Cond32::E, l_end);
                for st in body {
                    self.compile_stmt(st)?;
                }
                self.asm.jmp(l_top);
                self.asm.bind(l_end);
                self.loops.pop();
                Ok(())
            }
            Stmt::ForRange {
                var,
                start,
                end,
                inclusive,
                body,
            } => {
                self.compile_expr(start)?;
                let var_off = self.alloc_local(var, Ty::I64);
                self.asm.mov_ebp_r(var_off, Reg32::Eax);
                self.compile_expr(end)?;
                let end_off = self.alloc_local(&format!("__end_{}", self.next_slot), Ty::I64);
                self.asm.mov_ebp_r(end_off, Reg32::Eax);
                let l_top = self.asm.new_label();
                let l_step = self.asm.new_label();
                let l_end = self.asm.new_label();
                self.loops.push(LoopCtx {
                    break_label: l_end,
                    cont_label: l_step,
                });
                self.asm.bind(l_top);
                self.asm.mov_r_ebp(Reg32::Eax, var_off);
                self.asm.mov_r_ebp(Reg32::Ecx, end_off);
                self.asm.cmp_rr(Reg32::Eax, Reg32::Ecx);
                self.asm.jcc(if *inclusive { Cond32::G } else { Cond32::Ge }, l_end);
                for st in body {
                    self.compile_stmt(st)?;
                }
                self.asm.bind(l_step);
                self.asm.mov_r_ebp(Reg32::Eax, var_off);
                self.asm.add_ri32(Reg32::Eax, 1);
                self.asm.mov_ebp_r(var_off, Reg32::Eax);
                self.asm.jmp(l_top);
                self.asm.bind(l_end);
                self.loops.pop();
                Ok(())
            }
            Stmt::Return(opt) => {
                if let Some(e) = opt {
                    self.compile_expr(e)?;
                }
                self.asm.jmp(self.cur_ret_label);
                Ok(())
            }
            Stmt::Break => {
                let lbl = self.loops.last().ok_or("`break` outside of loop")?.break_label;
                self.asm.jmp(lbl);
                Ok(())
            }
            Stmt::Continue => {
                let lbl = self.loops.last().ok_or("`continue` outside of loop")?.cont_label;
                self.asm.jmp(lbl);
                Ok(())
            }
            Stmt::Assert { cond, line } => {
                let l_ok = self.asm.new_label();
                self.compile_expr(cond)?;
                self.asm.test_rr(Reg32::Eax, Reg32::Eax);
                self.asm.jcc(Cond32::Ne, l_ok);
                self.asm.push_imm(*line as i32);
                self.asm.call_label(self.rt_assert_fail);
                self.asm.bind(l_ok);
                Ok(())
            }
            Stmt::Expr(e) => self.compile_expr(e),
        }
    }

    fn emit_print_expr(&mut self, e: &Expr, newline: bool) -> Result<(), String> {
        match e {
            Expr::FStr(parts) => {
                for p in parts {
                    match p {
                        FStrPart::Lit(s) => {
                            let (off, len) = self.intern_bytes(s.as_bytes());
                            self.asm.push_imm(len as i32);
                            self.asm.push_abs(AbsTarget::Rdata, off);
                            self.asm.call_label(self.rt_print_str);
                            self.asm.add_ri32(Reg32::Esp, 8);
                        }
                        FStrPart::Expr(ex) => self.emit_print_expr(ex, false)?,
                    }
                }
            }
            Expr::Str(s) => {
                let (off, len) = self.intern_bytes(s.as_bytes());
                self.asm.push_imm(len as i32);
                self.asm.push_abs(AbsTarget::Rdata, off);
                self.asm.call_label(self.rt_print_str);
                self.asm.add_ri32(Reg32::Esp, 8);
            }
            _ => {
                let ty = self.expr_ty(e);
                self.compile_expr(e)?;
                self.asm.push(Reg32::Eax);
                match ty {
                    Ty::Bool => self.asm.call_label(self.rt_print_bool),
                    Ty::Str => self.asm.call_label(self.rt_print_cstr),
                    _ => self.asm.call_label(self.rt_print_i32),
                }
                self.asm.add_ri32(Reg32::Esp, 4);
            }
        }
        if newline {
            self.asm.call_label(self.rt_print_nl);
        }
        Ok(())
    }

    fn eval_args_to_slots(&mut self, args: &[Expr]) -> Result<Vec<i32>, String> {
        let mut offs = Vec::with_capacity(args.len());
        for a in args {
            self.compile_expr(a)?;
            let t = self.alloc_local(&format!("__arg_{}", self.next_slot), Ty::I64);
            self.asm.mov_ebp_r(t, Reg32::Eax);
            offs.push(t);
        }
        Ok(offs)
    }

    fn push_args_rtl(&mut self, offs: &[i32]) {
        for t_off in offs.iter().rev() {
            self.asm.push_ebp(*t_off);
        }
    }

    fn compile_expr(&mut self, e: &Expr) -> Result<(), String> {
        match e {
            Expr::Int(n) => {
                self.asm.mov_ri32(Reg32::Eax, *n as i32);
                Ok(())
            }
            Expr::Bool(b) => {
                self.asm.mov_ri32(Reg32::Eax, if *b { 1 } else { 0 });
                Ok(())
            }
            Expr::Str(s) => {
                let (off, _) = self.intern_bytes(s.as_bytes());
                self.asm.mov_r_abs(Reg32::Eax, AbsTarget::Rdata, off);
                Ok(())
            }
            Expr::FStr(parts) => {
                if let Some(FStrPart::Lit(s)) = parts.first() {
                    let (off, _) = self.intern_bytes(s.as_bytes());
                    self.asm.mov_r_abs(Reg32::Eax, AbsTarget::Rdata, off);
                } else {
                    self.asm.mov_ri32(Reg32::Eax, 0);
                }
                Ok(())
            }
            Expr::Var(name) => {
                if let Some(loc) = self.locals.get(name).copied() {
                    self.asm.mov_r_ebp(Reg32::Eax, loc.offset);
                    Ok(())
                } else if let Some(gl) = self.globals.get(name).copied() {
                    self.asm.mov_r_data(Reg32::Eax, gl.index);
                    Ok(())
                } else {
                    Err(format!("Undefined variable '{}'", name))
                }
            }
            Expr::Unary { op, expr } => {
                self.compile_expr(expr)?;
                match op {
                    UnOp::Neg => self.asm.neg_r(Reg32::Eax),
                    UnOp::BitNot => self.asm.not_r(Reg32::Eax),
                    UnOp::Not => {
                        self.asm.mov_ri32(Reg32::Ecx, 0);
                        self.asm.cmp_rr(Reg32::Eax, Reg32::Ecx);
                        self.asm.setcc_eax(Cond32::E);
                    }
                }
                Ok(())
            }
            Expr::Ternary {
                cond,
                then_e,
                else_e,
            } => {
                let l_else = self.asm.new_label();
                let l_end = self.asm.new_label();
                self.compile_expr(cond)?;
                self.asm.test_rr(Reg32::Eax, Reg32::Eax);
                self.asm.jcc(Cond32::E, l_else);
                self.compile_expr(then_e)?;
                self.asm.jmp(l_end);
                self.asm.bind(l_else);
                self.compile_expr(else_e)?;
                self.asm.bind(l_end);
                Ok(())
            }
            Expr::Bin { op, lhs, rhs } => {
                if *op == BinOp::And {
                    let l_false = self.asm.new_label();
                    let l_end = self.asm.new_label();
                    self.compile_expr(lhs)?;
                    self.asm.test_rr(Reg32::Eax, Reg32::Eax);
                    self.asm.jcc(Cond32::E, l_false);
                    self.compile_expr(rhs)?;
                    self.asm.test_rr(Reg32::Eax, Reg32::Eax);
                    self.asm.setcc_eax(Cond32::Ne);
                    self.asm.jmp(l_end);
                    self.asm.bind(l_false);
                    self.asm.mov_ri32(Reg32::Eax, 0);
                    self.asm.bind(l_end);
                    return Ok(());
                }
                if *op == BinOp::Or {
                    let l_true = self.asm.new_label();
                    let l_end = self.asm.new_label();
                    self.compile_expr(lhs)?;
                    self.asm.test_rr(Reg32::Eax, Reg32::Eax);
                    self.asm.jcc(Cond32::Ne, l_true);
                    self.compile_expr(rhs)?;
                    self.asm.test_rr(Reg32::Eax, Reg32::Eax);
                    self.asm.setcc_eax(Cond32::Ne);
                    self.asm.jmp(l_end);
                    self.asm.bind(l_true);
                    self.asm.mov_ri32(Reg32::Eax, 1);
                    self.asm.bind(l_end);
                    return Ok(());
                }
                self.compile_expr(lhs)?;
                self.asm.push(Reg32::Eax);
                self.compile_expr(rhs)?;
                self.asm.mov_rr(Reg32::Ecx, Reg32::Eax);
                self.asm.pop(Reg32::Eax);
                match op {
                    BinOp::Add => self.asm.add_rr(Reg32::Eax, Reg32::Ecx),
                    BinOp::Sub => self.asm.sub_rr(Reg32::Eax, Reg32::Ecx),
                    BinOp::Mul => self.asm.imul_rr(Reg32::Eax, Reg32::Ecx),
                    BinOp::Div => {
                        self.asm.cdq();
                        self.asm.idiv_r(Reg32::Ecx);
                    }
                    BinOp::Rem => {
                        self.asm.cdq();
                        self.asm.idiv_r(Reg32::Ecx);
                        self.asm.mov_rr(Reg32::Eax, Reg32::Edx);
                    }
                    BinOp::BitAnd => self.asm.and_rr(Reg32::Eax, Reg32::Ecx),
                    BinOp::BitOr => self.asm.or_rr(Reg32::Eax, Reg32::Ecx),
                    BinOp::BitXor => self.asm.xor_rr(Reg32::Eax, Reg32::Ecx),
                    BinOp::Shl => self.asm.shl_cl(Reg32::Eax),
                    BinOp::Shr => self.asm.sar_cl(Reg32::Eax),
                    BinOp::UShr => self.asm.shr_cl(Reg32::Eax),
                    BinOp::Eq => {
                        self.asm.cmp_rr(Reg32::Eax, Reg32::Ecx);
                        self.asm.setcc_eax(Cond32::E);
                    }
                    BinOp::Neq => {
                        self.asm.cmp_rr(Reg32::Eax, Reg32::Ecx);
                        self.asm.setcc_eax(Cond32::Ne);
                    }
                    BinOp::Lt => {
                        self.asm.cmp_rr(Reg32::Eax, Reg32::Ecx);
                        self.asm.setcc_eax(Cond32::L);
                    }
                    BinOp::Le => {
                        self.asm.cmp_rr(Reg32::Eax, Reg32::Ecx);
                        self.asm.setcc_eax(Cond32::Le);
                    }
                    BinOp::Gt => {
                        self.asm.cmp_rr(Reg32::Eax, Reg32::Ecx);
                        self.asm.setcc_eax(Cond32::G);
                    }
                    BinOp::Ge => {
                        self.asm.cmp_rr(Reg32::Eax, Reg32::Ecx);
                        self.asm.setcc_eax(Cond32::Ge);
                    }
                    BinOp::And | BinOp::Or => unreachable!(),
                }
                Ok(())
            }
            Expr::Call { name, args } => {
                match name.as_str() {
                    "print" | "println" => {
                        for (i, a) in args.iter().enumerate() {
                            if i > 0 {
                                let (off, len) = self.intern_bytes(b" ");
                                self.asm.push_imm(len as i32);
                                self.asm.push_abs(AbsTarget::Rdata, off);
                                self.asm.call_label(self.rt_print_str);
                                self.asm.add_ri32(Reg32::Esp, 8);
                            }
                            self.emit_print_expr(a, false)?;
                        }
                        self.asm.call_label(self.rt_print_nl);
                        return Ok(());
                    }
                    "printInline" => {
                        for a in args {
                            self.emit_print_expr(a, false)?;
                        }
                        return Ok(());
                    }
                    "exit" => {
                        if let Some(a) = args.first() {
                            self.compile_expr(a)?;
                            self.asm.push(Reg32::Eax);
                        } else {
                            self.asm.push_imm(0);
                        }
                        self.asm.call_iat(IAT_EXIT_PROCESS);
                        return Ok(());
                    }
                    "sleep" => {
                        if let Some(a) = args.first() {
                            self.compile_expr(a)?;
                            self.asm.push(Reg32::Eax);
                        } else {
                            self.asm.push_imm(0);
                        }
                        self.asm.call_iat(IAT_SLEEP);
                        return Ok(());
                    }
                    "ticks" => {
                        self.asm.call_iat(IAT_GET_TICK_COUNT);
                        return Ok(());
                    }
                    "abs" if args.len() == 1 => {
                        let l_ok = self.asm.new_label();
                        self.compile_expr(&args[0])?;
                        self.asm.test_rr(Reg32::Eax, Reg32::Eax);
                        self.asm.jcc(Cond32::Ge, l_ok);
                        self.asm.neg_r(Reg32::Eax);
                        self.asm.bind(l_ok);
                        return Ok(());
                    }
                    // ---- Native Win32 GUI & Memory Built-ins ----
                    "win_open" if args.len() == 2 => {
                        let offs = self.eval_args_to_slots(args)?;
                        self.push_args_rtl(&offs);
                        self.asm.call_label(self.rt_win_open);
                        self.asm.add_ri32(Reg32::Esp, 8);
                        return Ok(());
                    }
                    "win_poll" if args.is_empty() => {
                        self.asm.call_label(self.rt_win_poll);
                        return Ok(());
                    }
                    "win_clear" if args.len() == 1 => {
                        self.compile_expr(&args[0])?;
                        self.asm.push(Reg32::Eax);
                        self.asm.call_label(self.rt_win_clear);
                        self.asm.add_ri32(Reg32::Esp, 4);
                        return Ok(());
                    }
                    "win_rect" if args.len() == 5 => {
                        let offs = self.eval_args_to_slots(args)?;
                        self.push_args_rtl(&offs);
                        self.asm.call_label(self.rt_win_rect);
                        self.asm.add_ri32(Reg32::Esp, 20);
                        return Ok(());
                    }
                    "win_present" if args.is_empty() => {
                        self.asm.call_label(self.rt_win_present);
                        return Ok(());
                    }
                    "win_key" if args.len() == 1 => {
                        self.compile_expr(&args[0])?;
                        self.asm.push(Reg32::Eax);
                        self.asm.call_label(self.rt_win_key);
                        self.asm.add_ri32(Reg32::Esp, 4);
                        return Ok(());
                    }
                    "win_mouse_x" if args.is_empty() => {
                        self.asm.push_imm(0);
                        self.asm.call_label(self.rt_win_mouse);
                        self.asm.add_ri32(Reg32::Esp, 4);
                        return Ok(());
                    }
                    "win_mouse_y" if args.is_empty() => {
                        self.asm.push_imm(1);
                        self.asm.call_label(self.rt_win_mouse);
                        self.asm.add_ri32(Reg32::Esp, 4);
                        return Ok(());
                    }
                    "win_mouse_down" if args.is_empty() => {
                        self.asm.push_imm(1); // VK_LBUTTON
                        self.asm.call_label(self.rt_win_key);
                        self.asm.add_ri32(Reg32::Esp, 4);
                        return Ok(());
                    }
                    "sfx_init" if args.is_empty() => {
                        return Ok(());
                    }
                    "sfx_play" if args.len() == 1 => {
                        self.compile_expr(&args[0])?;
                        return Ok(());
                    }
                    "bgm_toggle" if args.is_empty() => {
                        self.asm.mov_ri32(Reg32::Eax, 0);
                        return Ok(());
                    }
                    "mem_alloc" if args.len() == 1 => {
                        self.compile_expr(&args[0])?;
                        self.asm.shl_ri8(Reg32::Eax, 2); // * 4 bytes on x86-32
                        self.asm.push_imm(0x04); // PAGE_READWRITE
                        self.asm.push_imm(0x3000); // MEM_COMMIT | MEM_RESERVE
                        self.asm.push(Reg32::Eax);
                        self.asm.push_imm(0);
                        self.asm.call_iat(IAT_VIRTUAL_ALLOC);
                        return Ok(());
                    }
                    "mem_get" if args.len() == 2 => {
                        let offs = self.eval_args_to_slots(args)?;
                        self.asm.mov_r_ebp(Reg32::Ecx, offs[0]);
                        self.asm.mov_r_ebp(Reg32::Edx, offs[1]);
                        self.asm.mov_sib4_load(Reg32::Eax, Reg32::Ecx, Reg32::Edx);
                        return Ok(());
                    }
                    "mem_set" if args.len() == 3 => {
                        let offs = self.eval_args_to_slots(args)?;
                        self.asm.mov_r_ebp(Reg32::Ecx, offs[0]);
                        self.asm.mov_r_ebp(Reg32::Edx, offs[1]);
                        self.asm.mov_r_ebp(Reg32::Eax, offs[2]);
                        self.asm.mov_sib4_store(Reg32::Ecx, Reg32::Edx, Reg32::Eax);
                        return Ok(());
                    }
                    _ => {}
                }

                let target_lbl = *self
                    .fn_labels
                    .get(name)
                    .ok_or_else(|| format!("Undefined function '{}'", name))?;
                let expected = self.fn_params[name].len();
                if args.len() != expected {
                    return Err(format!(
                        "Function '{}' expects {} arg(s), got {}",
                        name, expected, args.len()
                    ));
                }
                let offs = self.eval_args_to_slots(args)?;
                self.push_args_rtl(&offs);
                self.asm.call_label(target_lbl);
                if !offs.is_empty() {
                    self.asm.add_ri32(Reg32::Esp, (offs.len() * 4) as i32);
                }
                Ok(())
            }
        }
    }
}
