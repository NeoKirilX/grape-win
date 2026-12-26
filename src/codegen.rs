/// Direct GrapeLang AST -> Native Windows x86-64 machine code generator!
/// Supports both Console (CUI) and Win32 GUI 8-bit framebuffer applications with zero CRT/linker.

use std::collections::HashMap;

use crate::ast::*;
use crate::audio::{build_audio_bank, NUM_SFX, SAMPLE_RATE};
use crate::pe::{build_pe64, PeBuildInput};
use crate::x64::{Asm, Cond, FixupTarget, Reg};

const FB_W: i64 = 480;
const FB_H: i64 = 270;

const IAT_GET_STD_HANDLE: usize = 0;
const IAT_WRITE_FILE: usize = 1;
const IAT_EXIT_PROCESS: usize = 2;
const IAT_SLEEP: usize = 3;
const IAT_GET_TICK_COUNT64: usize = 4;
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
const IAT_WAVE_OUT_OPEN: usize = 22;
const IAT_WAVE_OUT_PREPARE_HEADER: usize = 23;
const IAT_WAVE_OUT_WRITE: usize = 24;
const IAT_WAVE_OUT_RESET: usize = 25;
const IAT_WAVE_OUT_PAUSE: usize = 26;
const IAT_WAVE_OUT_RESTART: usize = 27;

fn build_import_table() -> Vec<(&'static str, Vec<&'static str>)> {
    vec![
        (
            "KERNEL32.dll",
            vec![
                "GetStdHandle",   // 0
                "WriteFile",      // 1
                "ExitProcess",    // 2
                "Sleep",          // 3
                "GetTickCount64", // 4
                "GetModuleHandleA", // 5
                "VirtualAlloc",   // 6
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
        (
            "WINMM.dll",
            vec![
                "waveOutOpen",          // 22
                "waveOutPrepareHeader", // 23
                "waveOutWrite",         // 24
                "waveOutReset",         // 25
                "waveOutPause",         // 26
                "waveOutRestart",       // 27
            ],
        ),
    ]
}

const ARG_REGS: [Reg; 4] = [Reg::Rcx, Reg::Rdx, Reg::R8, Reg::R9];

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

pub struct CompileStats {
    pub text_bytes: usize,
    pub rdata_bytes: usize,
    pub data_bytes: usize,
    pub functions: usize,
    pub globals: usize,
}

pub struct Codegen {
    asm: Asm,
    rdata: Vec<u8>,
    data_count: usize,
    globals: HashMap<String, GlobalSlot>,
    fn_labels: HashMap<String, usize>,
    fn_rets: HashMap<String, Ty>,
    fn_params: HashMap<String, Vec<Ty>>,

    // Internal system global slots (in .data)
    g_hwnd: usize,
    g_fb: usize,
    g_scale: usize,
    g_quit: usize,
    g_hwave_bgm: usize,
    g_hwave_sfx: usize,
    g_bgm_muted: usize,
    g_bgm_hdr: usize,  // 6 qwords (48B WAVEHDR)
    g_sfx_hdrs: usize, // NUM_SFX * 6 qwords
    has_audio: bool,

    // Runtime labels
    rt_print_str: usize,
    rt_print_cstr: usize,
    rt_print_i64: usize,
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
    rt_sfx_init: usize,
    rt_sfx_play: usize,
    rt_bgm_toggle: usize,

    // Common rdata
    str_true: (usize, usize),
    str_false: (usize, usize),
    str_nl: (usize, usize),
    str_assert_pfx: (usize, usize),
    str_wnd_cls: (usize, usize),
    bmi_off: usize,
    wfx_off: usize,
    bgm_off: usize,
    bgm_len: usize,
    sfx_meta: Vec<(usize, usize)>,

    // Per-function state
    locals: HashMap<String, LocalSlot>,
    next_slot: i32,
    cur_ret_label: usize,
    cur_frame_size: i32,
    loops: Vec<LoopCtx>,
}

impl Codegen {
    fn expr_uses_audio(e: &Expr) -> bool {
        match e {
            Expr::Call { name, args } => {
                matches!(name.as_str(), "sfx_init" | "sfx_play" | "bgm_toggle")
                    || args.iter().any(Self::expr_uses_audio)
            }
            Expr::Bin { lhs, rhs, .. } => Self::expr_uses_audio(lhs) || Self::expr_uses_audio(rhs),
            Expr::Unary { expr, .. } => Self::expr_uses_audio(expr),
            Expr::Ternary { cond, then_e, else_e } => {
                Self::expr_uses_audio(cond)
                    || Self::expr_uses_audio(then_e)
                    || Self::expr_uses_audio(else_e)
            }
            Expr::FStr(parts) => parts.iter().any(|p| match p {
                FStrPart::Expr(ex) => Self::expr_uses_audio(ex),
                _ => false,
            }),
            _ => false,
        }
    }

    fn stmt_uses_audio(s: &Stmt) -> bool {
        match s {
            Stmt::VarDecl { init, .. } => Self::expr_uses_audio(init),
            Stmt::Assign { expr, .. } => Self::expr_uses_audio(expr),
            Stmt::Return(Some(e)) | Stmt::Expr(e) => Self::expr_uses_audio(e),
            Stmt::Assert { cond, .. } => Self::expr_uses_audio(cond),
            Stmt::If { cond, then_body, elifs, else_body } => {
                Self::expr_uses_audio(cond)
                    || then_body.iter().any(Self::stmt_uses_audio)
                    || else_body.iter().any(Self::stmt_uses_audio)
                    || elifs.iter().any(|(c, b)| Self::expr_uses_audio(c) || b.iter().any(Self::stmt_uses_audio))
            }
            Stmt::While { cond, body } => {
                Self::expr_uses_audio(cond) || body.iter().any(Self::stmt_uses_audio)
            }
            Stmt::ForRange { start, end, body, .. } => {
                Self::expr_uses_audio(start)
                    || Self::expr_uses_audio(end)
                    || body.iter().any(Self::stmt_uses_audio)
            }
            _ => false,
        }
    }

    pub fn compile(prog: &Program, gui: bool) -> Result<(Vec<u8>, CompileStats), String> {
        let has_audio = prog
            .functions
            .iter()
            .any(|f| f.body.iter().any(Self::stmt_uses_audio));
        let mut cg = Self {
            asm: Asm::new(),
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
            g_hwave_bgm: 0,
            g_hwave_sfx: 0,
            g_bgm_muted: 0,
            g_bgm_hdr: 0,
            g_sfx_hdrs: 0,
            has_audio,
            rt_print_str: 0,
            rt_print_cstr: 0,
            rt_print_i64: 0,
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
            rt_sfx_init: 0,
            rt_sfx_play: 0,
            rt_bgm_toggle: 0,
            str_true: (0, 0),
            str_false: (0, 0),
            str_nl: (0, 0),
            str_assert_pfx: (0, 0),
            str_wnd_cls: (0, 0),
            bmi_off: 0,
            wfx_off: 0,
            bgm_off: 0,
            bgm_len: 0,
            sfx_meta: Vec::new(),
            locals: HashMap::new(),
            next_slot: 0,
            cur_ret_label: 0,
            cur_frame_size: 0,
            loops: Vec::new(),
        };

        // Reserve internal runtime slots
        cg.g_hwnd = cg.alloc_sys_global();
        cg.g_fb = cg.alloc_sys_global();
        cg.g_scale = cg.alloc_sys_global();
        cg.g_quit = cg.alloc_sys_global();
        if has_audio {
            cg.g_hwave_bgm = cg.alloc_sys_global();
            cg.g_hwave_sfx = cg.alloc_sys_global();
            cg.g_bgm_muted = cg.alloc_sys_global();
            cg.g_bgm_hdr = cg.data_count;
            cg.data_count += 6;
            cg.g_sfx_hdrs = cg.data_count;
            cg.data_count += NUM_SFX * 6;
        }

        cg.str_true = cg.intern_bytes(b"true");
        cg.str_false = cg.intern_bytes(b"false");
        cg.str_nl = cg.intern_bytes(b"\r\n");
        cg.str_assert_pfx = cg.intern_bytes(b"ASSERTION FAILED at line ");
        cg.str_wnd_cls = cg.intern_bytes(b"GrapeWinCls");

        // Align & embed 40-byte BITMAPINFOHEADER (480 x -270 top-down 32-bit BGRA)
        while cg.rdata.len() % 4 != 0 {
            cg.rdata.push(0);
        }
        cg.bmi_off = cg.rdata.len();
        let mut bmi = [0u8; 40];
        bmi[0..4].copy_from_slice(&40u32.to_le_bytes()); // biSize
        bmi[4..8].copy_from_slice(&(FB_W as i32).to_le_bytes()); // biWidth
        bmi[8..12].copy_from_slice(&(-(FB_H as i32)).to_le_bytes()); // biHeight (top-down!)
        bmi[12..14].copy_from_slice(&1u16.to_le_bytes()); // biPlanes
        bmi[14..16].copy_from_slice(&32u16.to_le_bytes()); // biBitCount
        cg.rdata.extend_from_slice(&bmi);

        // Embed procedural 8-bit chiptune audio bank only when program uses audio built-ins
        if has_audio {
            while cg.rdata.len() % 4 != 0 {
                cg.rdata.push(0);
            }
            cg.wfx_off = cg.rdata.len();
            let mut wfx = [0u8; 20];
            wfx[0..2].copy_from_slice(&1u16.to_le_bytes()); // WAVE_FORMAT_PCM
            wfx[2..4].copy_from_slice(&1u16.to_le_bytes()); // mono
            wfx[4..8].copy_from_slice(&SAMPLE_RATE.to_le_bytes());
            wfx[8..12].copy_from_slice(&SAMPLE_RATE.to_le_bytes());
            wfx[12..14].copy_from_slice(&1u16.to_le_bytes()); // blockAlign
            wfx[14..16].copy_from_slice(&8u16.to_le_bytes()); // 8-bit
            cg.rdata.extend_from_slice(&wfx);

            let bank = build_audio_bank();
            cg.bgm_off = cg.rdata.len();
            cg.bgm_len = bank.bgm.len();
            cg.rdata.extend_from_slice(&bank.bgm);
            for s in &bank.sfx {
                let off = cg.rdata.len();
                let len = s.len();
                cg.rdata.extend_from_slice(s);
                cg.sfx_meta.push((off, len));
            }
        }

        cg.rt_print_str = cg.asm.new_label();
        cg.rt_print_cstr = cg.asm.new_label();
        cg.rt_print_i64 = cg.asm.new_label();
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
        cg.rt_sfx_init = cg.asm.new_label();
        cg.rt_sfx_play = cg.asm.new_label();
        cg.rt_bgm_toggle = cg.asm.new_label();

        // Register user globals
        for g in &prog.globals {
            let idx = cg.data_count;
            cg.data_count += 1;
            cg.globals.insert(g.name.clone(), GlobalSlot { index: idx, ty: g.ty });
        }

        // Register user functions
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
        cg.asm.push(Reg::Rbp);
        cg.asm.mov_rr(Reg::Rbp, Reg::Rsp);
        cg.asm.sub_ri32(Reg::Rsp, 32);

        cg.locals.clear();
        for g in &prog.globals {
            let slot = cg.globals[&g.name];
            cg.compile_expr(&g.init)?;
            cg.asm.mov_data_r(slot.index, Reg::Rax);
        }

        let main_lbl = cg.fn_labels["main"];
        cg.asm.call_label(main_lbl);

        let main_ret = cg.fn_rets["main"];
        if main_ret == Ty::I64 {
            cg.asm.mov_rr(Reg::Rcx, Reg::Rax);
        } else {
            cg.asm.mov_ri64(Reg::Rcx, 0);
        }
        cg.asm.call_iat(IAT_EXIT_PROCESS);

        // 2. Emit inline zero-CRT console + Win32 GUI runtime
        cg.emit_runtime();

        // 3. Compile user functions
        for f in &prog.functions {
            cg.compile_function(f)?;
        }

        cg.asm.resolve_labels()?;

        let data_bytes = vec![0u8; cg.data_count.max(1) * 8];
        let stats = CompileStats {
            text_bytes: cg.asm.code.len(),
            rdata_bytes: cg.rdata.len(),
            data_bytes: data_bytes.len(),
            functions: prog.functions.len(),
            globals: prog.globals.len(),
        };

        let exe = build_pe64(PeBuildInput {
            text: cg.asm.code,
            rdata: cg.rdata,
            data: data_bytes,
            entry_offset,
            rip_fixups: cg.asm.rip_fixups,
            imports: build_import_table(),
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
        // ---- __gw_print_str(rcx = ptr, rdx = len) ----
        self.asm.bind(self.rt_print_str);
        self.asm.push(Reg::Rbp);
        self.asm.mov_rr(Reg::Rbp, Reg::Rsp);
        self.asm.sub_ri32(Reg::Rsp, 64);
        self.asm.mov_rbp_r(-8, Reg::Rcx);
        self.asm.mov_rbp_r(-16, Reg::Rdx);
        self.asm.mov_ri64(Reg::Rcx, -11);
        self.asm.call_iat(IAT_GET_STD_HANDLE);
        self.asm.mov_rr(Reg::Rcx, Reg::Rax);
        self.asm.mov_r_rbp(Reg::Rdx, -8);
        self.asm.mov_r_rbp(Reg::R8, -16);
        self.asm.lea_rbp(Reg::R9, -24);
        self.asm.mov_ri64(Reg::Rax, 0);
        self.asm.mov_rsp_disp_r(32, Reg::Rax);
        self.asm.call_iat(IAT_WRITE_FILE);
        self.asm.mov_rr(Reg::Rsp, Reg::Rbp);
        self.asm.pop(Reg::Rbp);
        self.asm.ret();

        // ---- __gw_print_cstr(rcx = ptr) ----
        self.asm.bind(self.rt_print_cstr);
        self.asm.push(Reg::Rbp);
        self.asm.mov_rr(Reg::Rbp, Reg::Rsp);
        self.asm.sub_ri32(Reg::Rsp, 48);
        self.asm.mov_ri64(Reg::Rdx, 0);
        let l_clen = self.asm.new_label();
        let l_cdone = self.asm.new_label();
        self.asm.test_rr(Reg::Rcx, Reg::Rcx);
        self.asm.jcc(Cond::E, l_cdone);
        self.asm.bind(l_clen);
        self.asm.code.extend_from_slice(&[0x80, 0x3C, 0x11, 0x00]); // cmp byte ptr [rcx+rdx], 0
        self.asm.jcc(Cond::E, l_cdone);
        self.asm.add_ri32(Reg::Rdx, 1);
        self.asm.jmp(l_clen);
        self.asm.bind(l_cdone);
        self.asm.call_label(self.rt_print_str);
        self.asm.mov_rr(Reg::Rsp, Reg::Rbp);
        self.asm.pop(Reg::Rbp);
        self.asm.ret();

        // ---- __gw_print_nl() ----
        self.asm.bind(self.rt_print_nl);
        self.asm.push(Reg::Rbp);
        self.asm.mov_rr(Reg::Rbp, Reg::Rsp);
        self.asm.sub_ri32(Reg::Rsp, 32);
        self.asm.lea_rip(Reg::Rcx, FixupTarget::Rdata, self.str_nl.0);
        self.asm.mov_ri64(Reg::Rdx, self.str_nl.1 as i64);
        self.asm.call_label(self.rt_print_str);
        self.asm.mov_rr(Reg::Rsp, Reg::Rbp);
        self.asm.pop(Reg::Rbp);
        self.asm.ret();

        // ---- __gw_print_bool(rcx = 0/1) ----
        self.asm.bind(self.rt_print_bool);
        self.asm.push(Reg::Rbp);
        self.asm.mov_rr(Reg::Rbp, Reg::Rsp);
        self.asm.sub_ri32(Reg::Rsp, 32);
        let l_false = self.asm.new_label();
        let l_done = self.asm.new_label();
        self.asm.test_rr(Reg::Rcx, Reg::Rcx);
        self.asm.jcc(Cond::E, l_false);
        self.asm.lea_rip(Reg::Rcx, FixupTarget::Rdata, self.str_true.0);
        self.asm.mov_ri64(Reg::Rdx, self.str_true.1 as i64);
        self.asm.jmp(l_done);
        self.asm.bind(l_false);
        self.asm.lea_rip(Reg::Rcx, FixupTarget::Rdata, self.str_false.0);
        self.asm.mov_ri64(Reg::Rdx, self.str_false.1 as i64);
        self.asm.bind(l_done);
        self.asm.call_label(self.rt_print_str);
        self.asm.mov_rr(Reg::Rsp, Reg::Rbp);
        self.asm.pop(Reg::Rbp);
        self.asm.ret();

        // ---- __gw_print_i64(rcx = signed 64-bit) ----
        self.asm.bind(self.rt_print_i64);
        self.asm.push(Reg::Rbp);
        self.asm.mov_rr(Reg::Rbp, Reg::Rsp);
        self.asm.push(Reg::R12);
        self.asm.push(Reg::R13);
        self.asm.push(Reg::R14);
        self.asm.sub_ri32(Reg::Rsp, 72);
        let l_pos = self.asm.new_label();
        let l_loop = self.asm.new_label();
        let l_after_sign = self.asm.new_label();
        self.asm.mov_rr(Reg::Rax, Reg::Rcx);
        self.asm.lea_rbp(Reg::R12, -32);
        self.asm.mov_ri64(Reg::R13, 0);
        self.asm.mov_ri64(Reg::R14, 10);
        self.asm.mov_ri64(Reg::Rdx, 0);
        self.asm.cmp_rr(Reg::Rax, Reg::Rdx);
        self.asm.jcc(Cond::Ge, l_pos);
        self.asm.mov_ri64(Reg::R13, 1);
        self.asm.neg_r(Reg::Rax);
        self.asm.bind(l_pos);
        self.asm.bind(l_loop);
        self.asm.dec_r(Reg::R12);
        self.asm.cqo();
        self.asm.idiv_r(Reg::R14);
        self.asm.add_ri32(Reg::Rdx, b'0' as i32);
        self.asm.mov_rr(Reg::Rcx, Reg::Rax);
        self.asm.mov_rr(Reg::Rax, Reg::Rdx);
        self.asm.mov_mem_byte_al(Reg::R12);
        self.asm.mov_rr(Reg::Rax, Reg::Rcx);
        self.asm.test_rr(Reg::Rax, Reg::Rax);
        self.asm.jcc(Cond::Ne, l_loop);
        self.asm.test_rr(Reg::R13, Reg::R13);
        self.asm.jcc(Cond::E, l_after_sign);
        self.asm.dec_r(Reg::R12);
        self.asm.mov_ri64(Reg::Rax, b'-' as i64);
        self.asm.mov_mem_byte_al(Reg::R12);
        self.asm.bind(l_after_sign);
        self.asm.lea_rbp(Reg::Rdx, -32);
        self.asm.sub_rr(Reg::Rdx, Reg::R12);
        self.asm.mov_rr(Reg::Rcx, Reg::R12);
        self.asm.call_label(self.rt_print_str);
        self.asm.add_ri32(Reg::Rsp, 72);
        self.asm.pop(Reg::R14);
        self.asm.pop(Reg::R13);
        self.asm.pop(Reg::R12);
        self.asm.pop(Reg::Rbp);
        self.asm.ret();

        // ---- __gw_assert_fail(rcx = line) ----
        self.asm.bind(self.rt_assert_fail);
        self.asm.push(Reg::Rbp);
        self.asm.mov_rr(Reg::Rbp, Reg::Rsp);
        self.asm.sub_ri32(Reg::Rsp, 48);
        self.asm.mov_rbp_r(-8, Reg::Rcx);
        self.asm.lea_rip(Reg::Rcx, FixupTarget::Rdata, self.str_assert_pfx.0);
        self.asm.mov_ri64(Reg::Rdx, self.str_assert_pfx.1 as i64);
        self.asm.call_label(self.rt_print_str);
        self.asm.mov_r_rbp(Reg::Rcx, -8);
        self.asm.call_label(self.rt_print_i64);
        self.asm.call_label(self.rt_print_nl);
        self.asm.mov_ri64(Reg::Rcx, 1);
        self.asm.call_iat(IAT_EXIT_PROCESS);

        // ---- __gw_wndproc(rcx=hwnd, rdx=msg, r8=wparam, r9=lparam) ----
        self.asm.bind(self.rt_wndproc);
        let l_default = self.asm.new_label();
        self.asm.mov_ri64(Reg::Rax, 0x0010); // WM_CLOSE
        self.asm.cmp_rr(Reg::Rdx, Reg::Rax);
        let l_close = self.asm.new_label();
        self.asm.jcc(Cond::E, l_close);
        self.asm.mov_ri64(Reg::Rax, 0x0002); // WM_DESTROY
        self.asm.cmp_rr(Reg::Rdx, Reg::Rax);
        self.asm.jcc(Cond::Ne, l_default);
        self.asm.bind(l_close);
        self.asm.push(Reg::Rbp);
        self.asm.mov_rr(Reg::Rbp, Reg::Rsp);
        self.asm.sub_ri32(Reg::Rsp, 32);
        self.asm.mov_ri64(Reg::Rax, 1);
        self.asm.mov_data_r(self.g_quit, Reg::Rax);
        self.asm.mov_ri64(Reg::Rcx, 0);
        self.asm.call_iat(IAT_POST_QUIT_MESSAGE);
        self.asm.mov_ri64(Reg::Rax, 0);
        self.asm.mov_rr(Reg::Rsp, Reg::Rbp);
        self.asm.pop(Reg::Rbp);
        self.asm.ret();
        self.asm.bind(l_default);
        self.asm.jmp_iat(IAT_DEF_WINDOW_PROC);

        // ---- __gw_win_open(rcx = title_cstr, rdx = scale) ----
        self.asm.bind(self.rt_win_open);
        self.asm.push(Reg::Rbp);
        self.asm.mov_rr(Reg::Rbp, Reg::Rsp);
        self.asm.sub_ri32(Reg::Rsp, 256); // 16B-aligned; holds WNDCLASSA(72B) + outgoing args(96B)
        self.asm.mov_rbp_r(-8, Reg::Rcx); // title
        self.asm.mov_rbp_r(-16, Reg::Rdx); // scale
        self.asm.mov_data_r(self.g_scale, Reg::Rdx);

        // Zero WNDCLASSA at [rbp - 112 .. rbp - 40] (72 bytes -> 9 qwords)
        self.asm.mov_ri64(Reg::Rax, 0);
        for k in 0..10 {
            self.asm.mov_rbp_r(-112 + k * 8, Reg::Rax);
        }
        // hInstance = GetModuleHandleA(NULL)
        self.asm.mov_ri64(Reg::Rcx, 0);
        self.asm.call_iat(IAT_GET_MODULE_HANDLE);
        self.asm.mov_rbp_r(-24, Reg::Rax); // hInstance

        // Fill WNDCLASSA (x64 offsets: lpfnWndProc=8, hInstance=24, lpszClassName=64)
        self.asm.lea_label(Reg::Rcx, self.rt_wndproc);
        self.asm.mov_rbp_r(-112 + 8, Reg::Rcx);
        self.asm.mov_rbp_r(-112 + 24, Reg::Rax);
        self.asm.lea_rip(Reg::Rcx, FixupTarget::Rdata, self.str_wnd_cls.0);
        self.asm.mov_rbp_r(-112 + 64, Reg::Rcx);

        self.asm.lea_rbp(Reg::Rcx, -112);
        self.asm.call_iat(IAT_REGISTER_CLASS);

        // Allocate framebuffer: 480 * 270 * 4 = 518400 bytes via VirtualAlloc
        self.asm.mov_ri64(Reg::Rcx, 0);
        self.asm.mov_ri64(Reg::Rdx, FB_W * FB_H * 4);
        self.asm.mov_ri64(Reg::R8, 0x3000); // MEM_COMMIT | MEM_RESERVE
        self.asm.mov_ri64(Reg::R9, 0x04); // PAGE_READWRITE
        self.asm.call_iat(IAT_VIRTUAL_ALLOC);
        self.asm.mov_data_r(self.g_fb, Reg::Rax);

        // CreateWindowExA(0, cls, title, WS_OVERLAPPEDWINDOW|WS_VISIBLE, CW_USEDEFAULT, CW_USEDEFAULT, w, h, 0, 0, hInst, 0)
        self.asm.mov_ri64(Reg::Rcx, 0);
        self.asm.lea_rip(Reg::Rdx, FixupTarget::Rdata, self.str_wnd_cls.0);
        self.asm.mov_r_rbp(Reg::R8, -8); // title
        self.asm.mov_ri64(Reg::R9, 0x10CF_0000); // WS_OVERLAPPEDWINDOW | WS_VISIBLE
        self.asm.mov_ri64(Reg::Rax, 0x8000_0000u32 as i64); // CW_USEDEFAULT
        self.asm.mov_rsp_disp_r(32, Reg::Rax);
        self.asm.mov_rsp_disp_r(40, Reg::Rax);
        // width = FB_W * scale + 16, height = FB_H * scale + 39 (non-client borders)
        self.asm.mov_r_rbp(Reg::R10, -16);
        self.asm.mov_ri64(Reg::Rax, FB_W);
        self.asm.imul_rr(Reg::Rax, Reg::R10);
        self.asm.add_ri32(Reg::Rax, 16);
        self.asm.mov_rsp_disp_r(48, Reg::Rax);
        self.asm.mov_ri64(Reg::Rax, FB_H);
        self.asm.imul_rr(Reg::Rax, Reg::R10);
        self.asm.add_ri32(Reg::Rax, 39);
        self.asm.mov_rsp_disp_r(56, Reg::Rax);
        self.asm.mov_ri64(Reg::Rax, 0);
        self.asm.mov_rsp_disp_r(64, Reg::Rax); // hWndParent
        self.asm.mov_rsp_disp_r(72, Reg::Rax); // hMenu
        self.asm.mov_r_rbp(Reg::R11, -24);
        self.asm.mov_rsp_disp_r(80, Reg::R11); // hInstance
        self.asm.mov_rsp_disp_r(88, Reg::Rax); // lpParam
        self.asm.call_iat(IAT_CREATE_WINDOW_EX);
        self.asm.mov_data_r(self.g_hwnd, Reg::Rax);
        self.asm.mov_rr(Reg::Rsp, Reg::Rbp);
        self.asm.pop(Reg::Rbp);
        self.asm.ret();

        // ---- __gw_win_poll() -> rax=1 running, rax=0 quit ----
        self.asm.bind(self.rt_win_poll);
        self.asm.push(Reg::Rbp);
        self.asm.mov_rr(Reg::Rbp, Reg::Rsp);
        self.asm.sub_ri32(Reg::Rsp, 112); // MSG(48B at rbp-56) + shadow(32) + args(16)
        let l_ploop = self.asm.new_label();
        let l_pdone = self.asm.new_label();
        let l_pquit = self.asm.new_label();
        self.asm.bind(l_ploop);
        self.asm.lea_rbp(Reg::Rcx, -56);
        self.asm.mov_ri64(Reg::Rdx, 0);
        self.asm.mov_ri64(Reg::R8, 0);
        self.asm.mov_ri64(Reg::R9, 0);
        self.asm.mov_ri64(Reg::Rax, 1); // PM_REMOVE
        self.asm.mov_rsp_disp_r(32, Reg::Rax);
        self.asm.call_iat(IAT_PEEK_MESSAGE);
        self.asm.test_rr(Reg::Rax, Reg::Rax);
        self.asm.jcc(Cond::E, l_pdone);
        // Check MSG.message (offset +8, dword) == WM_QUIT (0x12)
        self.asm.movsxd_r_mem_disp(Reg::Rax, Reg::Rbp, -56 + 8);
        self.asm.mov_ri64(Reg::Rcx, 0x12);
        self.asm.cmp_rr(Reg::Rax, Reg::Rcx);
        self.asm.jcc(Cond::E, l_pquit);
        self.asm.lea_rbp(Reg::Rcx, -56);
        self.asm.call_iat(IAT_TRANSLATE_MESSAGE);
        self.asm.lea_rbp(Reg::Rcx, -56);
        self.asm.call_iat(IAT_DISPATCH_MESSAGE);
        self.asm.jmp(l_ploop);
        self.asm.bind(l_pquit);
        self.asm.mov_ri64(Reg::Rax, 1);
        self.asm.mov_data_r(self.g_quit, Reg::Rax);
        self.asm.bind(l_pdone);
        self.asm.mov_r_data(Reg::Rcx, self.g_quit);
        self.asm.mov_ri64(Reg::Rax, 1);
        self.asm.sub_rr(Reg::Rax, Reg::Rcx);
        self.asm.mov_rr(Reg::Rsp, Reg::Rbp);
        self.asm.pop(Reg::Rbp);
        self.asm.ret();

        // ---- __gw_win_clear(rcx = rgb) ----
        self.asm.bind(self.rt_win_clear);
        self.asm.push(Reg::Rdi);
        self.asm.mov_rr(Reg::Rax, Reg::Rcx);
        self.asm.mov_r_data(Reg::Rdi, self.g_fb);
        self.asm.mov_ri64(Reg::Rcx, FB_W * FB_H);
        self.asm.rep_stosd();
        self.asm.pop(Reg::Rdi);
        self.asm.ret();

        // ---- __gw_win_rect(rcx=x, rdx=y, r8=w, r9=h, [rsp+40]=rgb) ----
        self.asm.bind(self.rt_win_rect);
        self.asm.push(Reg::Rbp);
        self.asm.mov_rr(Reg::Rbp, Reg::Rsp);
        self.asm.push(Reg::R12);
        self.asm.push(Reg::R13);
        self.asm.push(Reg::R14);
        self.asm.push(Reg::R15);
        // After push rbp (16B from ret) -> 5th arg is at [rbp + 48]!
        self.asm.mov_r_rbp(Reg::R15, 48); // color
        // x0 = max(0, x), y0 = max(0, y), x1 = min(FB_W, x+w), y1 = min(FB_H, y+h)
        self.asm.mov_rr(Reg::R10, Reg::Rcx); // x0
        self.asm.mov_rr(Reg::R11, Reg::Rdx); // y0
        self.asm.add_rr(Reg::R8, Reg::Rcx);  // x1
        self.asm.add_rr(Reg::R9, Reg::Rdx);  // y1
        let l_r_ret = self.asm.new_label();
        let l_cx0 = self.asm.new_label();
        let l_cy0 = self.asm.new_label();
        let l_cx1 = self.asm.new_label();
        let l_cy1 = self.asm.new_label();
        self.asm.mov_ri64(Reg::Rax, 0);
        self.asm.cmp_rr(Reg::R10, Reg::Rax);
        self.asm.jcc(Cond::Ge, l_cx0);
        self.asm.mov_ri64(Reg::R10, 0);
        self.asm.bind(l_cx0);
        self.asm.cmp_rr(Reg::R11, Reg::Rax);
        self.asm.jcc(Cond::Ge, l_cy0);
        self.asm.mov_ri64(Reg::R11, 0);
        self.asm.bind(l_cy0);
        self.asm.mov_ri64(Reg::Rax, FB_W);
        self.asm.cmp_rr(Reg::R8, Reg::Rax);
        self.asm.jcc(Cond::Le, l_cx1);
        self.asm.mov_ri64(Reg::R8, FB_W);
        self.asm.bind(l_cx1);
        self.asm.mov_ri64(Reg::Rax, FB_H);
        self.asm.cmp_rr(Reg::R9, Reg::Rax);
        self.asm.jcc(Cond::Le, l_cy1);
        self.asm.mov_ri64(Reg::R9, FB_H);
        self.asm.bind(l_cy1);
        self.asm.cmp_rr(Reg::R10, Reg::R8);
        self.asm.jcc(Cond::Ge, l_r_ret);
        self.asm.cmp_rr(Reg::R11, Reg::R9);
        self.asm.jcc(Cond::Ge, l_r_ret);

        // r12 = fb + (y0 * FB_W + x0) * 4, r13 = y loop, r14 = x cursor
        self.asm.mov_r_data(Reg::R12, self.g_fb);
        self.asm.mov_rr(Reg::Rax, Reg::R11);
        self.asm.mov_ri64(Reg::Rcx, FB_W);
        self.asm.imul_rr(Reg::Rax, Reg::Rcx);
        self.asm.add_rr(Reg::Rax, Reg::R10);
        self.asm.shl_ri8(Reg::Rax, 2);
        self.asm.add_rr(Reg::R12, Reg::Rax);

        let l_ry = self.asm.new_label();
        let l_rx = self.asm.new_label();
        self.asm.bind(l_ry);
        self.asm.mov_rr(Reg::R14, Reg::R12);
        self.asm.mov_rr(Reg::Rcx, Reg::R10); // x = x0
        self.asm.bind(l_rx);
        self.asm.mov_mem_r32(Reg::R14, Reg::R15);
        self.asm.add_ri32(Reg::R14, 4);
        self.asm.inc_r(Reg::Rcx);
        self.asm.cmp_rr(Reg::Rcx, Reg::R8);
        self.asm.jcc(Cond::L, l_rx);

        self.asm.add_ri32(Reg::R12, (FB_W * 4) as i32);
        self.asm.inc_r(Reg::R11);
        self.asm.cmp_rr(Reg::R11, Reg::R9);
        self.asm.jcc(Cond::L, l_ry);

        self.asm.bind(l_r_ret);
        self.asm.pop(Reg::R15);
        self.asm.pop(Reg::R14);
        self.asm.pop(Reg::R13);
        self.asm.pop(Reg::R12);
        self.asm.pop(Reg::Rbp);
        self.asm.ret();

        // ---- __gw_win_present() ----
        self.asm.bind(self.rt_win_present);
        self.asm.push(Reg::Rbp);
        self.asm.mov_rr(Reg::Rbp, Reg::Rsp);
        self.asm.sub_ri32(Reg::Rsp, 160); // RECT(16B at rbp-24) + hdc(rbp-8) + outgoing args(112B)
        self.asm.mov_r_data(Reg::Rcx, self.g_hwnd);
        self.asm.lea_rbp(Reg::Rdx, -24);
        self.asm.call_iat(IAT_GET_CLIENT_RECT);
        self.asm.mov_r_data(Reg::Rcx, self.g_hwnd);
        self.asm.call_iat(IAT_GET_DC);
        self.asm.mov_rbp_r(-8, Reg::Rax); // hdc
        // StretchDIBits(hdc, 0, 0, dstW, dstH, 0, 0, FB_W, FB_H, fb, bmi, 0, SRCCOPY)
        self.asm.mov_rr(Reg::Rcx, Reg::Rax);
        self.asm.mov_ri64(Reg::Rdx, 0);
        self.asm.mov_ri64(Reg::R8, 0);
        self.asm.movsxd_r_mem_disp(Reg::R9, Reg::Rbp, -24 + 8); // RECT.right
        self.asm.movsxd_r_mem_disp(Reg::Rax, Reg::Rbp, -24 + 12); // RECT.bottom
        self.asm.mov_rsp_disp_r(32, Reg::Rax);
        self.asm.mov_ri64(Reg::Rax, 0);
        self.asm.mov_rsp_disp_r(40, Reg::Rax); // xSrc
        self.asm.mov_rsp_disp_r(48, Reg::Rax); // ySrc
        self.asm.mov_ri64(Reg::Rax, FB_W);
        self.asm.mov_rsp_disp_r(56, Reg::Rax);
        self.asm.mov_ri64(Reg::Rax, FB_H);
        self.asm.mov_rsp_disp_r(64, Reg::Rax);
        self.asm.mov_r_data(Reg::Rax, self.g_fb);
        self.asm.mov_rsp_disp_r(72, Reg::Rax);
        self.asm.lea_rip(Reg::Rax, FixupTarget::Rdata, self.bmi_off);
        self.asm.mov_rsp_disp_r(80, Reg::Rax);
        self.asm.mov_ri64(Reg::Rax, 0); // DIB_RGB_COLORS
        self.asm.mov_rsp_disp_r(88, Reg::Rax);
        self.asm.mov_ri64(Reg::Rax, 0x00CC_0020); // SRCCOPY
        self.asm.mov_rsp_disp_r(96, Reg::Rax);
        self.asm.call_iat(IAT_STRETCH_DI_BITS);
        self.asm.mov_r_data(Reg::Rcx, self.g_hwnd);
        self.asm.mov_r_rbp(Reg::Rdx, -8);
        self.asm.call_iat(IAT_RELEASE_DC);
        self.asm.mov_rr(Reg::Rsp, Reg::Rbp);
        self.asm.pop(Reg::Rbp);
        self.asm.ret();

        // ---- __gw_win_mouse(rcx = 0 for X, 1 for Y) -> virtual coord in 480x270 ----
        self.asm.bind(self.rt_win_mouse);
        self.asm.push(Reg::Rbp);
        self.asm.mov_rr(Reg::Rbp, Reg::Rsp);
        self.asm.sub_ri32(Reg::Rsp, 64); // POINT(8B at rbp-16), RECT(16B at rbp-32), flag(rbp-8)
        self.asm.mov_rbp_r(-8, Reg::Rcx);
        self.asm.lea_rbp(Reg::Rcx, -16);
        self.asm.call_iat(IAT_GET_CURSOR_POS);
        self.asm.mov_r_data(Reg::Rcx, self.g_hwnd);
        self.asm.lea_rbp(Reg::Rdx, -16);
        self.asm.call_iat(IAT_SCREEN_TO_CLIENT);
        self.asm.mov_r_data(Reg::Rcx, self.g_hwnd);
        self.asm.lea_rbp(Reg::Rdx, -32);
        self.asm.call_iat(IAT_GET_CLIENT_RECT);
        let l_my = self.asm.new_label();
        let l_mdone = self.asm.new_label();
        self.asm.mov_r_rbp(Reg::Rax, -8);
        self.asm.test_rr(Reg::Rax, Reg::Rax);
        self.asm.jcc(Cond::Ne, l_my);
        // X = pt.x * FB_W / max(1, rect.right)
        self.asm.movsxd_r_mem_disp(Reg::Rax, Reg::Rbp, -16);
        self.asm.mov_ri64(Reg::Rcx, FB_W);
        self.asm.imul_rr(Reg::Rax, Reg::Rcx);
        self.asm.movsxd_r_mem_disp(Reg::Rcx, Reg::Rbp, -32 + 8);
        self.asm.test_rr(Reg::Rcx, Reg::Rcx);
        let l_xd = self.asm.new_label();
        self.asm.jcc(Cond::G, l_xd);
        self.asm.mov_ri64(Reg::Rcx, 1);
        self.asm.bind(l_xd);
        self.asm.cqo();
        self.asm.idiv_r(Reg::Rcx);
        self.asm.jmp(l_mdone);
        self.asm.bind(l_my);
        self.asm.movsxd_r_mem_disp(Reg::Rax, Reg::Rbp, -16 + 4);
        self.asm.mov_ri64(Reg::Rcx, FB_H);
        self.asm.imul_rr(Reg::Rax, Reg::Rcx);
        self.asm.movsxd_r_mem_disp(Reg::Rcx, Reg::Rbp, -32 + 12);
        self.asm.test_rr(Reg::Rcx, Reg::Rcx);
        let l_yd = self.asm.new_label();
        self.asm.jcc(Cond::G, l_yd);
        self.asm.mov_ri64(Reg::Rcx, 1);
        self.asm.bind(l_yd);
        self.asm.cqo();
        self.asm.idiv_r(Reg::Rcx);
        self.asm.bind(l_mdone);
        self.asm.mov_rr(Reg::Rsp, Reg::Rbp);
        self.asm.pop(Reg::Rbp);
        self.asm.ret();

        // ---- __gw_win_key(rcx = vk) -> 1 only if our window is foreground AND key is down ----
        self.asm.bind(self.rt_win_key);
        self.asm.push(Reg::Rbp);
        self.asm.mov_rr(Reg::Rbp, Reg::Rsp);
        self.asm.sub_ri32(Reg::Rsp, 48); // [rbp-8] = vk
        self.asm.mov_rbp_r(-8, Reg::Rcx);
        self.asm.call_iat(IAT_GET_FOREGROUND_WINDOW);
        self.asm.mov_r_data(Reg::Rcx, self.g_hwnd);
        let l_k_active = self.asm.new_label();
        self.asm.cmp_rr(Reg::Rax, Reg::Rcx);
        self.asm.jcc(Cond::E, l_k_active);
        self.asm.mov_ri64(Reg::Rax, 0);
        self.asm.mov_rr(Reg::Rsp, Reg::Rbp);
        self.asm.pop(Reg::Rbp);
        self.asm.ret();
        self.asm.bind(l_k_active);
        self.asm.mov_r_rbp(Reg::Rcx, -8);
        self.asm.call_iat(IAT_GET_ASYNC_KEY_STATE);
        self.asm.shr_ri8(Reg::Rax, 15);
        self.asm.mov_ri64(Reg::Rcx, 1);
        self.asm.and_rr(Reg::Rax, Reg::Rcx);
        self.asm.mov_rr(Reg::Rsp, Reg::Rbp);
        self.asm.pop(Reg::Rbp);
        self.asm.ret();

        if self.has_audio {
            // ---- __gw_sfx_init() ----
            self.asm.bind(self.rt_sfx_init);
            self.asm.push(Reg::Rbp);
            self.asm.mov_rr(Reg::Rbp, Reg::Rsp);
            self.asm.sub_ri32(Reg::Rsp, 64);

            // Open BGM channel: waveOutOpen(&g_hwave_bgm, WAVE_MAPPER, &wfx, 0, 0, 0)
            self.asm.lea_rip(Reg::Rcx, FixupTarget::Data, self.g_hwave_bgm);
            self.asm.mov_ri64(Reg::Rdx, 0xFFFF_FFFFu32 as i64);
            self.asm.lea_rip(Reg::R8, FixupTarget::Rdata, self.wfx_off);
            self.asm.mov_ri64(Reg::R9, 0);
            self.asm.mov_rsp_disp_r(32, Reg::R9);
            self.asm.mov_rsp_disp_r(40, Reg::R9);
            self.asm.call_iat(IAT_WAVE_OUT_OPEN);
            let l_no_bgm = self.asm.new_label();
            self.asm.test_rr(Reg::Rax, Reg::Rax);
            self.asm.jcc(Cond::Ne, l_no_bgm);

            // Fill BGM WAVEHDR (WHDR_BEGINLOOP|WHDR_ENDLOOP = 0x0C, dwLoops = 0xFFFFFFFF)
            self.asm.lea_rip(Reg::R10, FixupTarget::Data, self.g_bgm_hdr);
            self.asm.lea_rip(Reg::Rax, FixupTarget::Rdata, self.bgm_off);
            self.asm.mov_mem_disp_r(Reg::R10, 0, Reg::Rax);
            self.asm.mov_ri64(Reg::Rax, self.bgm_len as i64);
            self.asm.mov_mem_disp_r32(Reg::R10, 8, Reg::Rax);
            self.asm.mov_ri64(Reg::Rax, 0x0C);
            self.asm.mov_mem_disp_r32(Reg::R10, 24, Reg::Rax);
            self.asm.mov_ri64(Reg::Rax, 0xFFFF_FFFFu32 as i64);
            self.asm.mov_mem_disp_r32(Reg::R10, 28, Reg::Rax);

            self.asm.mov_r_data(Reg::Rcx, self.g_hwave_bgm);
            self.asm.lea_rip(Reg::Rdx, FixupTarget::Data, self.g_bgm_hdr);
            self.asm.mov_ri64(Reg::R8, 48);
            self.asm.call_iat(IAT_WAVE_OUT_PREPARE_HEADER);

            self.asm.mov_r_data(Reg::Rcx, self.g_hwave_bgm);
            self.asm.lea_rip(Reg::Rdx, FixupTarget::Data, self.g_bgm_hdr);
            self.asm.mov_ri64(Reg::R8, 48);
            self.asm.call_iat(IAT_WAVE_OUT_WRITE);
            self.asm.bind(l_no_bgm);

            // Open SFX channel: waveOutOpen(&g_hwave_sfx, WAVE_MAPPER, &wfx, 0, 0, 0)
            self.asm.lea_rip(Reg::Rcx, FixupTarget::Data, self.g_hwave_sfx);
            self.asm.mov_ri64(Reg::Rdx, 0xFFFF_FFFFu32 as i64);
            self.asm.lea_rip(Reg::R8, FixupTarget::Rdata, self.wfx_off);
            self.asm.mov_ri64(Reg::R9, 0);
            self.asm.mov_rsp_disp_r(32, Reg::R9);
            self.asm.mov_rsp_disp_r(40, Reg::R9);
            self.asm.call_iat(IAT_WAVE_OUT_OPEN);
            let l_no_sfx = self.asm.new_label();
            self.asm.test_rr(Reg::Rax, Reg::Rax);
            self.asm.jcc(Cond::Ne, l_no_sfx);

            for i in 0..NUM_SFX {
                let (off, len) = self.sfx_meta[i];
                let slot = self.g_sfx_hdrs + i * 6;
                self.asm.lea_rip(Reg::R10, FixupTarget::Data, slot);
                self.asm.lea_rip(Reg::Rax, FixupTarget::Rdata, off);
                self.asm.mov_mem_disp_r(Reg::R10, 0, Reg::Rax);
                self.asm.mov_ri64(Reg::Rax, len as i64);
                self.asm.mov_mem_disp_r32(Reg::R10, 8, Reg::Rax);
                self.asm.mov_ri64(Reg::Rax, 0);
                self.asm.mov_mem_disp_r32(Reg::R10, 24, Reg::Rax);
                self.asm.mov_ri64(Reg::Rax, 1);
                self.asm.mov_mem_disp_r32(Reg::R10, 28, Reg::Rax);

                self.asm.mov_r_data(Reg::Rcx, self.g_hwave_sfx);
                self.asm.lea_rip(Reg::Rdx, FixupTarget::Data, slot);
                self.asm.mov_ri64(Reg::R8, 48);
                self.asm.call_iat(IAT_WAVE_OUT_PREPARE_HEADER);
            }
            self.asm.bind(l_no_sfx);

            self.asm.mov_rr(Reg::Rsp, Reg::Rbp);
            self.asm.pop(Reg::Rbp);
            self.asm.ret();

            // ---- __gw_sfx_play(rcx = id 0..12) ----
            self.asm.bind(self.rt_sfx_play);
            self.asm.push(Reg::Rbp);
            self.asm.mov_rr(Reg::Rbp, Reg::Rsp);
            self.asm.sub_ri32(Reg::Rsp, 48); // [rbp-8] = hdr ptr
            let l_sp_ret = self.asm.new_label();
            self.asm.mov_r_data(Reg::Rax, self.g_hwave_sfx);
            self.asm.test_rr(Reg::Rax, Reg::Rax);
            self.asm.jcc(Cond::E, l_sp_ret);
            self.asm.mov_ri64(Reg::Rdx, 0);
            self.asm.cmp_rr(Reg::Rcx, Reg::Rdx);
            self.asm.jcc(Cond::L, l_sp_ret);
            self.asm.mov_ri64(Reg::Rdx, NUM_SFX as i64);
            self.asm.cmp_rr(Reg::Rcx, Reg::Rdx);
            self.asm.jcc(Cond::Ge, l_sp_ret);
            // hdr = &g_sfx_hdrs + id * 48
            self.asm.mov_ri64(Reg::Rdx, 48);
            self.asm.imul_rr(Reg::Rcx, Reg::Rdx);
            self.asm.lea_rip(Reg::Rdx, FixupTarget::Data, self.g_sfx_hdrs);
            self.asm.add_rr(Reg::Rdx, Reg::Rcx);
            self.asm.mov_rbp_r(-8, Reg::Rdx);
            // waveOutReset(hSfx) then waveOutWrite(hSfx, hdr, 48)
            self.asm.mov_rr(Reg::Rcx, Reg::Rax);
            self.asm.call_iat(IAT_WAVE_OUT_RESET);
            self.asm.mov_r_data(Reg::Rcx, self.g_hwave_sfx);
            self.asm.mov_r_rbp(Reg::Rdx, -8);
            self.asm.mov_ri64(Reg::R8, 48);
            self.asm.call_iat(IAT_WAVE_OUT_WRITE);
            self.asm.bind(l_sp_ret);
            self.asm.mov_rr(Reg::Rsp, Reg::Rbp);
            self.asm.pop(Reg::Rbp);
            self.asm.ret();

            // ---- __gw_bgm_toggle() -> 1 if playing, 0 if muted ----
            self.asm.bind(self.rt_bgm_toggle);
            self.asm.push(Reg::Rbp);
            self.asm.mov_rr(Reg::Rbp, Reg::Rsp);
            self.asm.sub_ri32(Reg::Rsp, 32);
            let l_bm_ret = self.asm.new_label();
            let l_bm_unmute = self.asm.new_label();
            self.asm.mov_r_data(Reg::Rcx, self.g_hwave_bgm);
            self.asm.test_rr(Reg::Rcx, Reg::Rcx);
            self.asm.jcc(Cond::E, l_bm_ret);
            self.asm.mov_r_data(Reg::Rax, self.g_bgm_muted);
            self.asm.test_rr(Reg::Rax, Reg::Rax);
            self.asm.jcc(Cond::Ne, l_bm_unmute);
            self.asm.mov_ri64(Reg::Rax, 1);
            self.asm.mov_data_r(self.g_bgm_muted, Reg::Rax);
            self.asm.call_iat(IAT_WAVE_OUT_PAUSE);
            self.asm.mov_ri64(Reg::Rax, 0);
            self.asm.jmp(l_bm_ret);
            self.asm.bind(l_bm_unmute);
            self.asm.mov_ri64(Reg::Rax, 0);
            self.asm.mov_data_r(self.g_bgm_muted, Reg::Rax);
            self.asm.call_iat(IAT_WAVE_OUT_RESTART);
            self.asm.mov_ri64(Reg::Rax, 1);
            self.asm.bind(l_bm_ret);
            self.asm.mov_rr(Reg::Rsp, Reg::Rbp);
            self.asm.pop(Reg::Rbp);
            self.asm.ret();
        }
    }

    fn alloc_local(&mut self, name: &str, ty: Ty) -> i32 {
        self.next_slot += 1;
        let off = -self.next_slot * 8;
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

    fn compile_function(&mut self, f: &Function) -> Result<(), String> {
        let lbl = self.fn_labels[&f.name];
        self.asm.bind(lbl);
        self.locals.clear();
        self.next_slot = 0;
        self.cur_ret_label = self.asm.new_label();

        let param_slots = f.params.len() as i32;
        let body_slots: i32 = f.body.iter().map(Self::count_locals_stmt).sum();
        let temp_slots: i32 = f.body.iter().map(Self::count_temps_stmt).sum::<i32>() + 16;
        let total_bytes = (param_slots + body_slots + temp_slots) * 8 + 128;
        self.cur_frame_size = (total_bytes + 15) & !15;

        self.asm.push(Reg::Rbp);
        self.asm.mov_rr(Reg::Rbp, Reg::Rsp);
        self.asm.sub_ri32(Reg::Rsp, self.cur_frame_size);

        for (idx, p) in f.params.iter().enumerate() {
            let off = self.alloc_local(&p.name, p.ty);
            if idx < 4 {
                self.asm.mov_rbp_r(off, ARG_REGS[idx]);
            } else {
                let caller_off = 48 + ((idx - 4) as i32) * 8;
                self.asm.mov_r_rbp(Reg::Rax, caller_off);
                self.asm.mov_rbp_r(off, Reg::Rax);
            }
        }

        for s in &f.body {
            self.compile_stmt(s)?;
        }

        self.asm.bind(self.cur_ret_label);
        self.asm.mov_rr(Reg::Rsp, Reg::Rbp);
        self.asm.pop(Reg::Rbp);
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
                self.asm.mov_rbp_r(off, Reg::Rax);
                Ok(())
            }
            Stmt::Assign { name, expr } => {
                self.compile_expr(expr)?;
                if let Some(loc) = self.locals.get(name).copied() {
                    self.asm.mov_rbp_r(loc.offset, Reg::Rax);
                } else if let Some(gl) = self.globals.get(name).copied() {
                    self.asm.mov_data_r(gl.index, Reg::Rax);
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
                self.asm.test_rr(Reg::Rax, Reg::Rax);
                self.asm.jcc(Cond::E, l_next);
                for st in then_body {
                    self.compile_stmt(st)?;
                }
                self.asm.jmp(l_end);
                for (ec, eb) in elifs {
                    self.asm.bind(l_next);
                    l_next = self.asm.new_label();
                    self.compile_expr(ec)?;
                    self.asm.test_rr(Reg::Rax, Reg::Rax);
                    self.asm.jcc(Cond::E, l_next);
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
                self.asm.test_rr(Reg::Rax, Reg::Rax);
                self.asm.jcc(Cond::E, l_end);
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
                self.asm.mov_rbp_r(var_off, Reg::Rax);
                self.compile_expr(end)?;
                let end_off = self.alloc_local(&format!("__end_{}", self.next_slot), Ty::I64);
                self.asm.mov_rbp_r(end_off, Reg::Rax);
                let l_top = self.asm.new_label();
                let l_step = self.asm.new_label();
                let l_end = self.asm.new_label();
                self.loops.push(LoopCtx {
                    break_label: l_end,
                    cont_label: l_step,
                });
                self.asm.bind(l_top);
                self.asm.mov_r_rbp(Reg::Rax, var_off);
                self.asm.mov_r_rbp(Reg::Rcx, end_off);
                self.asm.cmp_rr(Reg::Rax, Reg::Rcx);
                self.asm.jcc(if *inclusive { Cond::G } else { Cond::Ge }, l_end);
                for st in body {
                    self.compile_stmt(st)?;
                }
                self.asm.bind(l_step);
                self.asm.mov_r_rbp(Reg::Rax, var_off);
                self.asm.add_ri32(Reg::Rax, 1);
                self.asm.mov_rbp_r(var_off, Reg::Rax);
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
                self.asm.test_rr(Reg::Rax, Reg::Rax);
                self.asm.jcc(Cond::Ne, l_ok);
                self.asm.mov_ri64(Reg::Rcx, *line as i64);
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
                            self.asm.lea_rip(Reg::Rcx, FixupTarget::Rdata, off);
                            self.asm.mov_ri64(Reg::Rdx, len as i64);
                            self.asm.call_label(self.rt_print_str);
                        }
                        FStrPart::Expr(ex) => self.emit_print_expr(ex, false)?,
                    }
                }
            }
            Expr::Str(s) => {
                let (off, len) = self.intern_bytes(s.as_bytes());
                self.asm.lea_rip(Reg::Rcx, FixupTarget::Rdata, off);
                self.asm.mov_ri64(Reg::Rdx, len as i64);
                self.asm.call_label(self.rt_print_str);
            }
            _ => {
                let ty = self.expr_ty(e);
                self.compile_expr(e)?;
                self.asm.mov_rr(Reg::Rcx, Reg::Rax);
                match ty {
                    Ty::Bool => self.asm.call_label(self.rt_print_bool),
                    Ty::Str => self.asm.call_label(self.rt_print_cstr),
                    _ => self.asm.call_label(self.rt_print_i64),
                }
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
            self.asm.mov_rbp_r(t, Reg::Rax);
            offs.push(t);
        }
        Ok(offs)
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

    fn load_args(&mut self, offs: &[i32]) {
        for (i, t_off) in offs.iter().enumerate() {
            if i < 4 {
                self.asm.mov_r_rbp(ARG_REGS[i], *t_off);
            } else {
                self.asm.mov_r_rbp(Reg::Rax, *t_off);
                self.asm.mov_rsp_disp_r(32 + ((i - 4) as i32) * 8, Reg::Rax);
            }
        }
    }

    fn compile_expr(&mut self, e: &Expr) -> Result<(), String> {
        match e {
            Expr::Int(n) => {
                self.asm.mov_ri64(Reg::Rax, *n);
                Ok(())
            }
            Expr::Bool(b) => {
                self.asm.mov_ri64(Reg::Rax, if *b { 1 } else { 0 });
                Ok(())
            }
            Expr::Str(s) => {
                let (off, _) = self.intern_bytes(s.as_bytes());
                self.asm.lea_rip(Reg::Rax, FixupTarget::Rdata, off);
                Ok(())
            }
            Expr::FStr(parts) => {
                if let Some(FStrPart::Lit(s)) = parts.first() {
                    let (off, _) = self.intern_bytes(s.as_bytes());
                    self.asm.lea_rip(Reg::Rax, FixupTarget::Rdata, off);
                } else {
                    self.asm.mov_ri64(Reg::Rax, 0);
                }
                Ok(())
            }
            Expr::Var(name) => {
                if let Some(loc) = self.locals.get(name).copied() {
                    self.asm.mov_r_rbp(Reg::Rax, loc.offset);
                    Ok(())
                } else if let Some(gl) = self.globals.get(name).copied() {
                    self.asm.mov_r_data(Reg::Rax, gl.index);
                    Ok(())
                } else {
                    Err(format!("Undefined variable '{}'", name))
                }
            }
            Expr::Unary { op, expr } => {
                self.compile_expr(expr)?;
                match op {
                    UnOp::Neg => self.asm.neg_r(Reg::Rax),
                    UnOp::BitNot => self.asm.not_r(Reg::Rax),
                    UnOp::Not => {
                        self.asm.mov_ri64(Reg::Rcx, 0);
                        self.asm.cmp_rr(Reg::Rax, Reg::Rcx);
                        self.asm.setcc_rax(Cond::E);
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
                self.asm.test_rr(Reg::Rax, Reg::Rax);
                self.asm.jcc(Cond::E, l_else);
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
                    self.asm.test_rr(Reg::Rax, Reg::Rax);
                    self.asm.jcc(Cond::E, l_false);
                    self.compile_expr(rhs)?;
                    self.asm.test_rr(Reg::Rax, Reg::Rax);
                    self.asm.setcc_rax(Cond::Ne);
                    self.asm.jmp(l_end);
                    self.asm.bind(l_false);
                    self.asm.mov_ri64(Reg::Rax, 0);
                    self.asm.bind(l_end);
                    return Ok(());
                }
                if *op == BinOp::Or {
                    let l_true = self.asm.new_label();
                    let l_end = self.asm.new_label();
                    self.compile_expr(lhs)?;
                    self.asm.test_rr(Reg::Rax, Reg::Rax);
                    self.asm.jcc(Cond::Ne, l_true);
                    self.compile_expr(rhs)?;
                    self.asm.test_rr(Reg::Rax, Reg::Rax);
                    self.asm.setcc_rax(Cond::Ne);
                    self.asm.jmp(l_end);
                    self.asm.bind(l_true);
                    self.asm.mov_ri64(Reg::Rax, 1);
                    self.asm.bind(l_end);
                    return Ok(());
                }
                self.compile_expr(lhs)?;
                self.asm.push(Reg::Rax);
                self.asm.sub_ri32(Reg::Rsp, 8);
                self.compile_expr(rhs)?;
                self.asm.mov_rr(Reg::Rcx, Reg::Rax);
                self.asm.add_ri32(Reg::Rsp, 8);
                self.asm.pop(Reg::Rax);
                match op {
                    BinOp::Add => self.asm.add_rr(Reg::Rax, Reg::Rcx),
                    BinOp::Sub => self.asm.sub_rr(Reg::Rax, Reg::Rcx),
                    BinOp::Mul => self.asm.imul_rr(Reg::Rax, Reg::Rcx),
                    BinOp::Div => {
                        self.asm.cqo();
                        self.asm.idiv_r(Reg::Rcx);
                    }
                    BinOp::Rem => {
                        self.asm.cqo();
                        self.asm.idiv_r(Reg::Rcx);
                        self.asm.mov_rr(Reg::Rax, Reg::Rdx);
                    }
                    BinOp::BitAnd => self.asm.and_rr(Reg::Rax, Reg::Rcx),
                    BinOp::BitOr => self.asm.or_rr(Reg::Rax, Reg::Rcx),
                    BinOp::BitXor => self.asm.xor_rr(Reg::Rax, Reg::Rcx),
                    BinOp::Shl => self.asm.shl_cl(Reg::Rax),
                    BinOp::Shr => self.asm.sar_cl(Reg::Rax),
                    BinOp::UShr => self.asm.shr_cl(Reg::Rax),
                    BinOp::Eq => {
                        self.asm.cmp_rr(Reg::Rax, Reg::Rcx);
                        self.asm.setcc_rax(Cond::E);
                    }
                    BinOp::Neq => {
                        self.asm.cmp_rr(Reg::Rax, Reg::Rcx);
                        self.asm.setcc_rax(Cond::Ne);
                    }
                    BinOp::Lt => {
                        self.asm.cmp_rr(Reg::Rax, Reg::Rcx);
                        self.asm.setcc_rax(Cond::L);
                    }
                    BinOp::Le => {
                        self.asm.cmp_rr(Reg::Rax, Reg::Rcx);
                        self.asm.setcc_rax(Cond::Le);
                    }
                    BinOp::Gt => {
                        self.asm.cmp_rr(Reg::Rax, Reg::Rcx);
                        self.asm.setcc_rax(Cond::G);
                    }
                    BinOp::Ge => {
                        self.asm.cmp_rr(Reg::Rax, Reg::Rcx);
                        self.asm.setcc_rax(Cond::Ge);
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
                                self.asm.lea_rip(Reg::Rcx, FixupTarget::Rdata, off);
                                self.asm.mov_ri64(Reg::Rdx, len as i64);
                                self.asm.call_label(self.rt_print_str);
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
                            self.asm.mov_rr(Reg::Rcx, Reg::Rax);
                        } else {
                            self.asm.mov_ri64(Reg::Rcx, 0);
                        }
                        self.asm.call_iat(IAT_EXIT_PROCESS);
                        return Ok(());
                    }
                    "sleep" => {
                        if let Some(a) = args.first() {
                            self.compile_expr(a)?;
                            self.asm.mov_rr(Reg::Rcx, Reg::Rax);
                        } else {
                            self.asm.mov_ri64(Reg::Rcx, 0);
                        }
                        self.asm.call_iat(IAT_SLEEP);
                        return Ok(());
                    }
                    "ticks" => {
                        self.asm.call_iat(IAT_GET_TICK_COUNT64);
                        return Ok(());
                    }
                    "abs" if args.len() == 1 => {
                        let l_ok = self.asm.new_label();
                        self.compile_expr(&args[0])?;
                        self.asm.mov_ri64(Reg::Rcx, 0);
                        self.asm.cmp_rr(Reg::Rax, Reg::Rcx);
                        self.asm.jcc(Cond::Ge, l_ok);
                        self.asm.neg_r(Reg::Rax);
                        self.asm.bind(l_ok);
                        return Ok(());
                    }
                    // ---- Native Win32 GUI & Memory Built-ins ----
                    "win_open" if args.len() == 2 => {
                        let offs = self.eval_args_to_slots(args)?;
                        self.load_args(&offs);
                        self.asm.call_label(self.rt_win_open);
                        return Ok(());
                    }
                    "win_poll" if args.is_empty() => {
                        self.asm.call_label(self.rt_win_poll);
                        return Ok(());
                    }
                    "win_clear" if args.len() == 1 => {
                        self.compile_expr(&args[0])?;
                        self.asm.mov_rr(Reg::Rcx, Reg::Rax);
                        self.asm.call_label(self.rt_win_clear);
                        return Ok(());
                    }
                    "win_rect" if args.len() == 5 => {
                        let offs = self.eval_args_to_slots(args)?;
                        self.load_args(&offs);
                        self.asm.call_label(self.rt_win_rect);
                        return Ok(());
                    }
                    "win_present" if args.is_empty() => {
                        self.asm.call_label(self.rt_win_present);
                        return Ok(());
                    }
                    "win_key" if args.len() == 1 => {
                        self.compile_expr(&args[0])?;
                        self.asm.mov_rr(Reg::Rcx, Reg::Rax);
                        self.asm.call_label(self.rt_win_key);
                        return Ok(());
                    }
                    "win_mouse_x" if args.is_empty() => {
                        self.asm.mov_ri64(Reg::Rcx, 0);
                        self.asm.call_label(self.rt_win_mouse);
                        return Ok(());
                    }
                    "win_mouse_y" if args.is_empty() => {
                        self.asm.mov_ri64(Reg::Rcx, 1);
                        self.asm.call_label(self.rt_win_mouse);
                        return Ok(());
                    }
                    "win_mouse_down" if args.is_empty() => {
                        self.asm.mov_ri64(Reg::Rcx, 1); // VK_LBUTTON
                        self.asm.call_label(self.rt_win_key);
                        return Ok(());
                    }
                    "sfx_init" if args.is_empty() => {
                        if self.has_audio {
                            self.asm.call_label(self.rt_sfx_init);
                        }
                        return Ok(());
                    }
                    "sfx_play" if args.len() == 1 => {
                        self.compile_expr(&args[0])?;
                        if self.has_audio {
                            self.asm.mov_rr(Reg::Rcx, Reg::Rax);
                            self.asm.call_label(self.rt_sfx_play);
                        }
                        return Ok(());
                    }
                    "bgm_toggle" if args.is_empty() => {
                        if self.has_audio {
                            self.asm.call_label(self.rt_bgm_toggle);
                        } else {
                            self.asm.mov_ri64(Reg::Rax, 0);
                        }
                        return Ok(());
                    }
                    "mem_alloc" if args.len() == 1 => {
                        self.compile_expr(&args[0])?;
                        self.asm.shl_ri8(Reg::Rax, 3); // * 8 bytes
                        self.asm.mov_rr(Reg::Rdx, Reg::Rax);
                        self.asm.mov_ri64(Reg::Rcx, 0);
                        self.asm.mov_ri64(Reg::R8, 0x3000);
                        self.asm.mov_ri64(Reg::R9, 0x04);
                        self.asm.call_iat(IAT_VIRTUAL_ALLOC);
                        return Ok(());
                    }
                    "mem_get" if args.len() == 2 => {
                        let offs = self.eval_args_to_slots(args)?;
                        self.asm.mov_r_rbp(Reg::Rcx, offs[0]);
                        self.asm.mov_r_rbp(Reg::Rdx, offs[1]);
                        self.asm.mov_sib8_load(Reg::Rax, Reg::Rcx, Reg::Rdx);
                        return Ok(());
                    }
                    "mem_set" if args.len() == 3 => {
                        let offs = self.eval_args_to_slots(args)?;
                        self.asm.mov_r_rbp(Reg::Rcx, offs[0]);
                        self.asm.mov_r_rbp(Reg::Rdx, offs[1]);
                        self.asm.mov_r_rbp(Reg::R8, offs[2]);
                        self.asm.mov_sib8_store(Reg::Rcx, Reg::Rdx, Reg::R8);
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
                self.load_args(&offs);
                self.asm.call_label(target_lbl);
                Ok(())
            }
        }
    }
}
