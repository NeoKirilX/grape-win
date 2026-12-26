/// Clean zero-dependency x86-64 machine code emitter with label & RIP-relative fixups.

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Reg {
    Rax = 0,
    Rcx = 1,
    Rdx = 2,
    Rbx = 3,
    Rsp = 4,
    Rbp = 5,
    Rsi = 6,
    Rdi = 7,
    R8 = 8,
    R9 = 9,
    R10 = 10,
    R11 = 11,
    R12 = 12,
    R13 = 13,
    R14 = 14,
    R15 = 15,
}

#[derive(Clone, Copy, Debug)]
pub enum Cond {
    E = 0x4,  // ==
    Ne = 0x5, // !=
    L = 0xC,  // <
    Ge = 0xD, // >=
    Le = 0xE, // <=
    G = 0xF,  // >
}

#[derive(Clone, Debug)]
pub struct RipFixup {
    pub patch_offset: usize, // offset of disp32 inside .text
    pub target_kind: FixupTarget,
    pub target_index: usize,
}

#[derive(Clone, Copy, Debug)]
pub enum FixupTarget {
    Rdata,
    Data,
    Iat,
}

struct RelFixup {
    patch_offset: usize,
    label: usize,
}

pub struct Asm {
    pub code: Vec<u8>,
    labels: Vec<Option<usize>>,
    rel_fixups: Vec<RelFixup>,
    pub rip_fixups: Vec<RipFixup>,
}

impl Asm {
    pub fn new() -> Self {
        Self {
            code: Vec::new(),
            labels: Vec::new(),
            rel_fixups: Vec::new(),
            rip_fixups: Vec::new(),
        }
    }

    pub fn pos(&self) -> usize {
        self.code.len()
    }

    pub fn new_label(&mut self) -> usize {
        let id = self.labels.len();
        self.labels.push(None);
        id
    }

    pub fn bind(&mut self, label: usize) {
        self.labels[label] = Some(self.code.len());
    }

    pub fn resolve_labels(&mut self) -> Result<(), String> {
        for fx in &self.rel_fixups {
            let target = self.labels[fx.label]
                .ok_or_else(|| format!("Unbound label #{}", fx.label))?;
            let next_rip = fx.patch_offset + 4;
            let disp = (target as isize - next_rip as isize) as i32;
            self.code[fx.patch_offset..fx.patch_offset + 4].copy_from_slice(&disp.to_le_bytes());
        }
        Ok(())
    }

    fn emit(&mut self, b: u8) {
        self.code.push(b);
    }

    fn emit_slice(&mut self, s: &[u8]) {
        self.code.extend_from_slice(s);
    }

    fn emit_i32(&mut self, v: i32) {
        self.emit_slice(&v.to_le_bytes());
    }

    fn emit_u64(&mut self, v: u64) {
        self.emit_slice(&v.to_le_bytes());
    }

    fn rex(&mut self, w: bool, reg: Reg, index: u8, rm: Reg) {
        let mut b = 0x40u8;
        if w {
            b |= 0x08;
        }
        if (reg as u8) >= 8 {
            b |= 0x04;
        }
        if index >= 8 {
            b |= 0x02;
        }
        if (rm as u8) >= 8 {
            b |= 0x01;
        }
        if b != 0x40 {
            self.emit(b);
        }
    }

    fn modrm(md: u8, reg: u8, rm: u8) -> u8 {
        ((md & 3) << 6) | ((reg & 7) << 3) | (rm & 7)
    }

    // ---- Basic Moves & Stack ----
    pub fn push(&mut self, r: Reg) {
        if (r as u8) >= 8 {
            self.emit(0x41);
        }
        self.emit(0x50 + (r as u8 & 7));
    }

    pub fn pop(&mut self, r: Reg) {
        if (r as u8) >= 8 {
            self.emit(0x41);
        }
        self.emit(0x58 + (r as u8 & 7));
    }

    pub fn mov_rr(&mut self, dst: Reg, src: Reg) {
        self.rex(true, src, 0, dst);
        self.emit(0x89);
        self.emit(Self::modrm(3, src as u8, dst as u8));
    }

    pub fn mov_ri64(&mut self, dst: Reg, imm: i64) {
        if imm >= 0 && imm <= i32::MAX as i64 {
            // Zero-extending 32-bit move (compact & fast)
            self.rex(false, Reg::Rax, 0, dst);
            self.emit(0xB8 + (dst as u8 & 7));
            self.emit_i32(imm as i32);
        } else {
            self.rex(true, Reg::Rax, 0, dst);
            self.emit(0xB8 + (dst as u8 & 7));
            self.emit_u64(imm as u64);
        }
    }

    /// mov dst, [rbp + disp]
    pub fn mov_r_rbp(&mut self, dst: Reg, disp: i32) {
        self.rex(true, dst, 0, Reg::Rbp);
        self.emit(0x8B);
        self.emit(Self::modrm(2, dst as u8, 5));
        self.emit_i32(disp);
    }

    /// mov [rbp + disp], src
    pub fn mov_rbp_r(&mut self, disp: i32, src: Reg) {
        self.rex(true, src, 0, Reg::Rbp);
        self.emit(0x89);
        self.emit(Self::modrm(2, src as u8, 5));
        self.emit_i32(disp);
    }

    /// lea dst, [rip + fixup]
    pub fn lea_rip(&mut self, dst: Reg, kind: FixupTarget, index: usize) {
        self.rex(true, dst, 0, Reg::Rax);
        self.emit(0x8D);
        self.emit(Self::modrm(0, dst as u8, 5));
        let patch_offset = self.code.len();
        self.emit_i32(0);
        self.rip_fixups.push(RipFixup {
            patch_offset,
            target_kind: kind,
            target_index: index,
        });
    }

    /// mov dst, [rip + data_fixup]
    pub fn mov_r_data(&mut self, dst: Reg, index: usize) {
        self.rex(true, dst, 0, Reg::Rax);
        self.emit(0x8B);
        self.emit(Self::modrm(0, dst as u8, 5));
        let patch_offset = self.code.len();
        self.emit_i32(0);
        self.rip_fixups.push(RipFixup {
            patch_offset,
            target_kind: FixupTarget::Data,
            target_index: index,
        });
    }

    /// mov [rip + data_fixup], src
    pub fn mov_data_r(&mut self, index: usize, src: Reg) {
        self.rex(true, src, 0, Reg::Rax);
        self.emit(0x89);
        self.emit(Self::modrm(0, src as u8, 5));
        let patch_offset = self.code.len();
        self.emit_i32(0);
        self.rip_fixups.push(RipFixup {
            patch_offset,
            target_kind: FixupTarget::Data,
            target_index: index,
        });
    }

    /// mov [rsp + disp], src (for 5th+ Win64 args)
    pub fn mov_rsp_disp_r(&mut self, disp: i32, src: Reg) {
        self.rex(true, src, 0, Reg::Rsp);
        self.emit(0x89);
        self.emit(Self::modrm(2, src as u8, 4));
        self.emit(0x24); // SIB for [rsp + disp32]
        self.emit_i32(disp);
    }

    /// mov byte ptr [r], al
    pub fn mov_mem_byte_al(&mut self, ptr: Reg) {
        self.rex(false, Reg::Rax, 0, ptr);
        self.emit(0x88);
        self.emit(Self::modrm(0, 0, ptr as u8));
        if (ptr as u8 & 7) == 4 {
            // RSP / R12 requires SIB byte 0x24 for [reg] addressing!
            self.emit(0x24);
        }
    }

    // ---- Arithmetic & Bitwise ----
    pub fn add_rr(&mut self, dst: Reg, src: Reg) {
        self.rex(true, src, 0, dst);
        self.emit(0x01);
        self.emit(Self::modrm(3, src as u8, dst as u8));
    }

    pub fn add_ri32(&mut self, dst: Reg, imm: i32) {
        self.rex(true, Reg::Rax, 0, dst);
        self.emit(0x81);
        self.emit(Self::modrm(3, 0, dst as u8));
        self.emit_i32(imm);
    }

    pub fn sub_rr(&mut self, dst: Reg, src: Reg) {
        self.rex(true, src, 0, dst);
        self.emit(0x29);
        self.emit(Self::modrm(3, src as u8, dst as u8));
    }

    pub fn sub_ri32(&mut self, dst: Reg, imm: i32) {
        self.rex(true, Reg::Rax, 0, dst);
        self.emit(0x81);
        self.emit(Self::modrm(3, 5, dst as u8));
        self.emit_i32(imm);
    }

    pub fn imul_rr(&mut self, dst: Reg, src: Reg) {
        self.rex(true, dst, 0, src);
        self.emit_slice(&[0x0F, 0xAF]);
        self.emit(Self::modrm(3, dst as u8, src as u8));
    }

    pub fn cqo(&mut self) {
        self.emit_slice(&[0x48, 0x99]);
    }

    pub fn idiv_r(&mut self, divisor: Reg) {
        self.rex(true, Reg::Rax, 0, divisor);
        self.emit(0xF7);
        self.emit(Self::modrm(3, 7, divisor as u8));
    }

    pub fn and_rr(&mut self, dst: Reg, src: Reg) {
        self.rex(true, src, 0, dst);
        self.emit(0x21);
        self.emit(Self::modrm(3, src as u8, dst as u8));
    }

    pub fn or_rr(&mut self, dst: Reg, src: Reg) {
        self.rex(true, src, 0, dst);
        self.emit(0x09);
        self.emit(Self::modrm(3, src as u8, dst as u8));
    }

    pub fn xor_rr(&mut self, dst: Reg, src: Reg) {
        self.rex(true, src, 0, dst);
        self.emit(0x31);
        self.emit(Self::modrm(3, src as u8, dst as u8));
    }

    pub fn neg_r(&mut self, dst: Reg) {
        self.rex(true, Reg::Rax, 0, dst);
        self.emit(0xF7);
        self.emit(Self::modrm(3, 3, dst as u8));
    }

    pub fn not_r(&mut self, dst: Reg) {
        self.rex(true, Reg::Rax, 0, dst);
        self.emit(0xF7);
        self.emit(Self::modrm(3, 2, dst as u8));
    }

    /// shl dst, cl
    pub fn shl_cl(&mut self, dst: Reg) {
        self.rex(true, Reg::Rax, 0, dst);
        self.emit(0xD3);
        self.emit(Self::modrm(3, 4, dst as u8));
    }

    /// sar dst, cl
    pub fn sar_cl(&mut self, dst: Reg) {
        self.rex(true, Reg::Rax, 0, dst);
        self.emit(0xD3);
        self.emit(Self::modrm(3, 7, dst as u8));
    }

    /// shr dst, cl
    pub fn shr_cl(&mut self, dst: Reg) {
        self.rex(true, Reg::Rax, 0, dst);
        self.emit(0xD3);
        self.emit(Self::modrm(3, 5, dst as u8));
    }

    // ---- Comparisons & Control Flow ----
    pub fn cmp_rr(&mut self, a: Reg, b: Reg) {
        self.rex(true, b, 0, a);
        self.emit(0x39);
        self.emit(Self::modrm(3, b as u8, a as u8));
    }

    pub fn test_rr(&mut self, a: Reg, b: Reg) {
        self.rex(true, b, 0, a);
        self.emit(0x85);
        self.emit(Self::modrm(3, b as u8, a as u8));
    }

    pub fn setcc_rax(&mut self, cond: Cond) {
        self.emit_slice(&[0x0F, 0x90 + cond as u8, 0xC0]); // setcc al
        self.emit_slice(&[0x48, 0x0F, 0xB6, 0xC0]); // movzx rax, al
    }

    pub fn jmp(&mut self, label: usize) {
        self.emit(0xE9);
        let patch_offset = self.code.len();
        self.emit_i32(0);
        self.rel_fixups.push(RelFixup { patch_offset, label });
    }

    pub fn jcc(&mut self, cond: Cond, label: usize) {
        self.emit_slice(&[0x0F, 0x80 + cond as u8]);
        let patch_offset = self.code.len();
        self.emit_i32(0);
        self.rel_fixups.push(RelFixup { patch_offset, label });
    }

    pub fn call_label(&mut self, label: usize) {
        self.emit(0xE8);
        let patch_offset = self.code.len();
        self.emit_i32(0);
        self.rel_fixups.push(RelFixup { patch_offset, label });
    }

    /// call qword ptr [rip + iat_fixup]
    pub fn call_iat(&mut self, iat_index: usize) {
        self.emit_slice(&[0xFF, 0x15]);
        let patch_offset = self.code.len();
        self.emit_i32(0);
        self.rip_fixups.push(RipFixup {
            patch_offset,
            target_kind: FixupTarget::Iat,
            target_index: iat_index,
        });
    }

    pub fn ret(&mut self) {
        self.emit(0xC3);
    }

    pub fn dec_r(&mut self, r: Reg) {
        self.rex(true, Reg::Rax, 0, r);
        self.emit(0xFF);
        self.emit(Self::modrm(3, 1, r as u8));
    }

    pub fn inc_r(&mut self, r: Reg) {
        self.rex(true, Reg::Rax, 0, r);
        self.emit(0xFF);
        self.emit(Self::modrm(3, 0, r as u8));
    }

    /// lea dst, [rbp + disp32]
    pub fn lea_rbp(&mut self, dst: Reg, disp: i32) {
        self.rex(true, dst, 0, Reg::Rbp);
        self.emit(0x8D);
        self.emit(Self::modrm(2, dst as u8, 5));
        self.emit_i32(disp);
    }

    /// mov [dst + disp32], src (64-bit)
    #[allow(dead_code)]
    pub fn mov_mem_disp_r(&mut self, dst: Reg, disp: i32, src: Reg) {
        self.rex(true, src, 0, dst);
        self.emit(0x89);
        self.emit(Self::modrm(2, src as u8, dst as u8));
        if (dst as u8 & 7) == 4 {
            self.emit(0x24);
        }
        self.emit_i32(disp);
    }

    /// mov [dst + disp32], src32 (32-bit)
    #[allow(dead_code)]
    pub fn mov_mem_disp_r32(&mut self, dst: Reg, disp: i32, src: Reg) {
        self.rex(false, src, 0, dst);
        self.emit(0x89);
        self.emit(Self::modrm(2, src as u8, dst as u8));
        if (dst as u8 & 7) == 4 {
            self.emit(0x24);
        }
        self.emit_i32(disp);
    }

    /// mov dst, [src + disp32] (64-bit)
    #[allow(dead_code)]
    pub fn mov_r_mem_disp(&mut self, dst: Reg, src: Reg, disp: i32) {
        self.rex(true, dst, 0, src);
        self.emit(0x8B);
        self.emit(Self::modrm(2, dst as u8, src as u8));
        if (src as u8 & 7) == 4 {
            self.emit(0x24);
        }
        self.emit_i32(disp);
    }

    /// movsxd dst, dword ptr [src + disp32]
    pub fn movsxd_r_mem_disp(&mut self, dst: Reg, src: Reg, disp: i32) {
        self.rex(true, dst, 0, src);
        self.emit(0x63);
        self.emit(Self::modrm(2, dst as u8, src as u8));
        if (src as u8 & 7) == 4 {
            self.emit(0x24);
        }
        self.emit_i32(disp);
    }

    /// mov dword ptr [dst], src32
    pub fn mov_mem_r32(&mut self, dst: Reg, src: Reg) {
        self.rex(false, src, 0, dst);
        self.emit(0x89);
        self.emit(Self::modrm(0, src as u8, dst as u8));
        if (dst as u8 & 7) == 4 {
            self.emit(0x24);
        }
    }

    /// mov [base + idx*8], val
    pub fn mov_sib8_store(&mut self, base: Reg, idx: Reg, val: Reg) {
        self.rex(true, val, idx as u8, base);
        self.emit(0x89);
        let base_lo = base as u8 & 7;
        let md = if base_lo == 5 { 1 } else { 0 };
        self.emit(Self::modrm(md, val as u8, 4));
        self.emit((3 << 6) | ((idx as u8 & 7) << 3) | base_lo);
        if base_lo == 5 {
            self.emit(0);
        }
    }

    /// mov dst, [base + idx*8]
    pub fn mov_sib8_load(&mut self, dst: Reg, base: Reg, idx: Reg) {
        self.rex(true, dst, idx as u8, base);
        self.emit(0x8B);
        let base_lo = base as u8 & 7;
        let md = if base_lo == 5 { 1 } else { 0 };
        self.emit(Self::modrm(md, dst as u8, 4));
        self.emit((3 << 6) | ((idx as u8 & 7) << 3) | base_lo);
        if base_lo == 5 {
            self.emit(0);
        }
    }

    /// lea dst, [rip + label] (resolved in resolve_labels!)
    pub fn lea_label(&mut self, dst: Reg, label: usize) {
        self.rex(true, dst, 0, Reg::Rax);
        self.emit(0x8D);
        self.emit(Self::modrm(0, dst as u8, 5));
        let patch_offset = self.code.len();
        self.emit_i32(0);
        self.rel_fixups.push(RelFixup { patch_offset, label });
    }

    /// jmp qword ptr [rip + iat_fixup]
    pub fn jmp_iat(&mut self, iat_index: usize) {
        self.emit_slice(&[0xFF, 0x25]);
        let patch_offset = self.code.len();
        self.emit_i32(0);
        self.rip_fixups.push(RipFixup {
            patch_offset,
            target_kind: FixupTarget::Iat,
            target_index: iat_index,
        });
    }

    /// shl r, imm8
    pub fn shl_ri8(&mut self, dst: Reg, imm: u8) {
        self.rex(true, Reg::Rax, 0, dst);
        self.emit(0xC1);
        self.emit(Self::modrm(3, 4, dst as u8));
        self.emit(imm);
    }

    /// sar r, imm8
    #[allow(dead_code)]
    pub fn sar_ri8(&mut self, dst: Reg, imm: u8) {
        self.rex(true, Reg::Rax, 0, dst);
        self.emit(0xC1);
        self.emit(Self::modrm(3, 7, dst as u8));
        self.emit(imm);
    }

    /// shr r, imm8
    pub fn shr_ri8(&mut self, dst: Reg, imm: u8) {
        self.rex(true, Reg::Rax, 0, dst);
        self.emit(0xC1);
        self.emit(Self::modrm(3, 5, dst as u8));
        self.emit(imm);
    }

    /// rep stosd (fills RCX dwords at RDI with EAX)
    pub fn rep_stosd(&mut self) {
        self.emit_slice(&[0xF3, 0xAB]);
    }
}
