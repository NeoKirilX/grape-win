/// Clean zero-dependency x86-32 (i686) machine code emitter with label & abs32 fixups.

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Reg32 {
    Eax = 0,
    Ecx = 1,
    Edx = 2,
    Ebx = 3,
    Esp = 4,
    Ebp = 5,
    Esi = 6,
    Edi = 7,
}

#[derive(Clone, Copy, Debug)]
pub enum Cond32 {
    E = 0x4,  // ==
    Ne = 0x5, // !=
    L = 0xC,  // <
    Ge = 0xD, // >=
    Le = 0xE, // <=
    G = 0xF,  // >
}

#[derive(Clone, Copy, Debug)]
pub enum AbsTarget {
    Rdata,
    Data,
    Iat,
    Text,
}

#[derive(Clone, Debug)]
pub struct AbsFixup {
    pub patch_offset: usize,
    pub target_kind: AbsTarget,
    pub target_index: usize,
}

struct RelFixup32 {
    patch_offset: usize,
    label: usize,
}

struct LabelAbsFixup {
    patch_offset: usize,
    label: usize,
}

pub struct Asm32 {
    pub code: Vec<u8>,
    labels: Vec<Option<usize>>,
    rel_fixups: Vec<RelFixup32>,
    label_abs_fixups: Vec<LabelAbsFixup>,
    pub abs_fixups: Vec<AbsFixup>,
}

impl Asm32 {
    pub fn new() -> Self {
        Self {
            code: Vec::new(),
            labels: Vec::new(),
            rel_fixups: Vec::new(),
            label_abs_fixups: Vec::new(),
            abs_fixups: Vec::new(),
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
            let next_eip = fx.patch_offset + 4;
            let disp = (target as isize - next_eip as isize) as i32;
            self.code[fx.patch_offset..fx.patch_offset + 4].copy_from_slice(&disp.to_le_bytes());
        }
        for fx in &self.label_abs_fixups {
            let target = self.labels[fx.label]
                .ok_or_else(|| format!("Unbound label #{}", fx.label))?;
            self.abs_fixups.push(AbsFixup {
                patch_offset: fx.patch_offset,
                target_kind: AbsTarget::Text,
                target_index: target,
            });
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

    fn emit_u16(&mut self, v: u16) {
        self.emit_slice(&v.to_le_bytes());
    }

    fn modrm(md: u8, reg: u8, rm: u8) -> u8 {
        ((md & 3) << 6) | ((reg & 7) << 3) | (rm & 7)
    }

    // ---- Basic Moves & Stack ----
    pub fn push(&mut self, r: Reg32) {
        self.emit(0x50 + r as u8);
    }

    pub fn pop(&mut self, r: Reg32) {
        self.emit(0x58 + r as u8);
    }

    pub fn push_imm(&mut self, imm: i32) {
        self.emit(0x68);
        self.emit_i32(imm);
    }

    pub fn push_abs(&mut self, kind: AbsTarget, index: usize) {
        self.emit(0x68);
        let patch_offset = self.code.len();
        self.emit_i32(0);
        self.abs_fixups.push(AbsFixup {
            patch_offset,
            target_kind: kind,
            target_index: index,
        });
    }

    pub fn push_data(&mut self, index: usize) {
        self.emit_slice(&[0xFF, 0x35]);
        let patch_offset = self.code.len();
        self.emit_i32(0);
        self.abs_fixups.push(AbsFixup {
            patch_offset,
            target_kind: AbsTarget::Data,
            target_index: index,
        });
    }

    pub fn push_ebp(&mut self, disp: i32) {
        self.emit_slice(&[0xFF, 0xB5]);
        self.emit_i32(disp);
    }

    pub fn mov_rr(&mut self, dst: Reg32, src: Reg32) {
        self.emit(0x89);
        self.emit(Self::modrm(3, src as u8, dst as u8));
    }

    pub fn mov_ri32(&mut self, dst: Reg32, imm: i32) {
        self.emit(0xB8 + dst as u8);
        self.emit_i32(imm);
    }

    pub fn mov_r_abs(&mut self, dst: Reg32, kind: AbsTarget, index: usize) {
        self.emit(0xB8 + dst as u8);
        let patch_offset = self.code.len();
        self.emit_i32(0);
        self.abs_fixups.push(AbsFixup {
            patch_offset,
            target_kind: kind,
            target_index: index,
        });
    }

    pub fn mov_r_label(&mut self, dst: Reg32, label: usize) {
        self.emit(0xB8 + dst as u8);
        let patch_offset = self.code.len();
        self.emit_i32(0);
        self.label_abs_fixups.push(LabelAbsFixup {
            patch_offset,
            label,
        });
    }

    /// mov dst, [ebp + disp32]
    pub fn mov_r_ebp(&mut self, dst: Reg32, disp: i32) {
        self.emit(0x8B);
        self.emit(Self::modrm(2, dst as u8, 5));
        self.emit_i32(disp);
    }

    /// mov [ebp + disp32], src
    pub fn mov_ebp_r(&mut self, disp: i32, src: Reg32) {
        self.emit(0x89);
        self.emit(Self::modrm(2, src as u8, 5));
        self.emit_i32(disp);
    }

    /// lea dst, [ebp + disp32]
    pub fn lea_ebp(&mut self, dst: Reg32, disp: i32) {
        self.emit(0x8D);
        self.emit(Self::modrm(2, dst as u8, 5));
        self.emit_i32(disp);
    }

    /// mov dst, [data_abs32]
    pub fn mov_r_data(&mut self, dst: Reg32, index: usize) {
        self.emit(0x8B);
        self.emit(Self::modrm(0, dst as u8, 5));
        let patch_offset = self.code.len();
        self.emit_i32(0);
        self.abs_fixups.push(AbsFixup {
            patch_offset,
            target_kind: AbsTarget::Data,
            target_index: index,
        });
    }

    /// mov [data_abs32], src
    pub fn mov_data_r(&mut self, index: usize, src: Reg32) {
        self.emit(0x89);
        self.emit(Self::modrm(0, src as u8, 5));
        let patch_offset = self.code.len();
        self.emit_i32(0);
        self.abs_fixups.push(AbsFixup {
            patch_offset,
            target_kind: AbsTarget::Data,
            target_index: index,
        });
    }

    /// mov byte ptr [ptr], al
    pub fn mov_mem_byte_al(&mut self, ptr: Reg32) {
        self.emit(0x88);
        self.emit(Self::modrm(0, 0, ptr as u8));
        if ptr == Reg32::Esp {
            self.emit(0x24);
        }
    }

    /// mov dword ptr [dst], src
    pub fn mov_mem_r32(&mut self, dst: Reg32, src: Reg32) {
        self.emit(0x89);
        self.emit(Self::modrm(0, src as u8, dst as u8));
        if dst == Reg32::Esp {
            self.emit(0x24);
        }
    }

    /// mov dst, dword ptr [src + disp32]
    pub fn mov_r_mem_disp(&mut self, dst: Reg32, src: Reg32, disp: i32) {
        self.emit(0x8B);
        self.emit(Self::modrm(2, dst as u8, src as u8));
        if src == Reg32::Esp {
            self.emit(0x24);
        }
        self.emit_i32(disp);
    }

    /// mov [base + idx*4], val
    pub fn mov_sib4_store(&mut self, base: Reg32, idx: Reg32, val: Reg32) {
        self.emit(0x89);
        let md = if base == Reg32::Ebp { 1 } else { 0 };
        self.emit(Self::modrm(md, val as u8, 4));
        self.emit((2 << 6) | ((idx as u8) << 3) | (base as u8));
        if base == Reg32::Ebp {
            self.emit(0);
        }
    }

    /// mov dst, [base + idx*4]
    pub fn mov_sib4_load(&mut self, dst: Reg32, base: Reg32, idx: Reg32) {
        self.emit(0x8B);
        let md = if base == Reg32::Ebp { 1 } else { 0 };
        self.emit(Self::modrm(md, dst as u8, 4));
        self.emit((2 << 6) | ((idx as u8) << 3) | (base as u8));
        if base == Reg32::Ebp {
            self.emit(0);
        }
    }

    // ---- Arithmetic & Bitwise ----
    pub fn add_rr(&mut self, dst: Reg32, src: Reg32) {
        self.emit(0x01);
        self.emit(Self::modrm(3, src as u8, dst as u8));
    }

    pub fn add_ri32(&mut self, dst: Reg32, imm: i32) {
        self.emit(0x81);
        self.emit(Self::modrm(3, 0, dst as u8));
        self.emit_i32(imm);
    }

    pub fn sub_rr(&mut self, dst: Reg32, src: Reg32) {
        self.emit(0x29);
        self.emit(Self::modrm(3, src as u8, dst as u8));
    }

    pub fn sub_ri32(&mut self, dst: Reg32, imm: i32) {
        self.emit(0x81);
        self.emit(Self::modrm(3, 5, dst as u8));
        self.emit_i32(imm);
    }

    pub fn imul_rr(&mut self, dst: Reg32, src: Reg32) {
        self.emit_slice(&[0x0F, 0xAF]);
        self.emit(Self::modrm(3, dst as u8, src as u8));
    }

    pub fn cdq(&mut self) {
        self.emit(0x99);
    }

    pub fn idiv_r(&mut self, divisor: Reg32) {
        self.emit(0xF7);
        self.emit(Self::modrm(3, 7, divisor as u8));
    }

    pub fn div_r(&mut self, divisor: Reg32) {
        self.emit(0xF7);
        self.emit(Self::modrm(3, 6, divisor as u8));
    }

    pub fn and_rr(&mut self, dst: Reg32, src: Reg32) {
        self.emit(0x21);
        self.emit(Self::modrm(3, src as u8, dst as u8));
    }

    pub fn or_rr(&mut self, dst: Reg32, src: Reg32) {
        self.emit(0x09);
        self.emit(Self::modrm(3, src as u8, dst as u8));
    }

    pub fn xor_rr(&mut self, dst: Reg32, src: Reg32) {
        self.emit(0x31);
        self.emit(Self::modrm(3, src as u8, dst as u8));
    }

    pub fn neg_r(&mut self, dst: Reg32) {
        self.emit(0xF7);
        self.emit(Self::modrm(3, 3, dst as u8));
    }

    pub fn not_r(&mut self, dst: Reg32) {
        self.emit(0xF7);
        self.emit(Self::modrm(3, 2, dst as u8));
    }

    pub fn shl_cl(&mut self, dst: Reg32) {
        self.emit(0xD3);
        self.emit(Self::modrm(3, 4, dst as u8));
    }

    pub fn sar_cl(&mut self, dst: Reg32) {
        self.emit(0xD3);
        self.emit(Self::modrm(3, 7, dst as u8));
    }

    pub fn shr_cl(&mut self, dst: Reg32) {
        self.emit(0xD3);
        self.emit(Self::modrm(3, 5, dst as u8));
    }

    pub fn shl_ri8(&mut self, dst: Reg32, imm: u8) {
        self.emit(0xC1);
        self.emit(Self::modrm(3, 4, dst as u8));
        self.emit(imm);
    }

    pub fn shr_ri8(&mut self, dst: Reg32, imm: u8) {
        self.emit(0xC1);
        self.emit(Self::modrm(3, 5, dst as u8));
        self.emit(imm);
    }

    pub fn dec_r(&mut self, r: Reg32) {
        self.emit(0x48 + r as u8);
    }

    pub fn inc_r(&mut self, r: Reg32) {
        self.emit(0x40 + r as u8);
    }

    // ---- Comparisons & Control Flow ----
    pub fn cmp_rr(&mut self, a: Reg32, b: Reg32) {
        self.emit(0x39);
        self.emit(Self::modrm(3, b as u8, a as u8));
    }

    pub fn test_rr(&mut self, a: Reg32, b: Reg32) {
        self.emit(0x85);
        self.emit(Self::modrm(3, b as u8, a as u8));
    }

    pub fn setcc_eax(&mut self, cond: Cond32) {
        self.emit_slice(&[0x0F, 0x90 + cond as u8, 0xC0]); // setcc al
        self.emit_slice(&[0x0F, 0xB6, 0xC0]); // movzx eax, al
    }

    pub fn jmp(&mut self, label: usize) {
        self.emit(0xE9);
        let patch_offset = self.code.len();
        self.emit_i32(0);
        self.rel_fixups.push(RelFixup32 { patch_offset, label });
    }

    pub fn jcc(&mut self, cond: Cond32, label: usize) {
        self.emit_slice(&[0x0F, 0x80 + cond as u8]);
        let patch_offset = self.code.len();
        self.emit_i32(0);
        self.rel_fixups.push(RelFixup32 { patch_offset, label });
    }

    pub fn call_label(&mut self, label: usize) {
        self.emit(0xE8);
        let patch_offset = self.code.len();
        self.emit_i32(0);
        self.rel_fixups.push(RelFixup32 { patch_offset, label });
    }

    /// call dword ptr [iat_abs32]
    pub fn call_iat(&mut self, iat_index: usize) {
        self.emit_slice(&[0xFF, 0x15]);
        let patch_offset = self.code.len();
        self.emit_i32(0);
        self.abs_fixups.push(AbsFixup {
            patch_offset,
            target_kind: AbsTarget::Iat,
            target_index: iat_index,
        });
    }

    /// jmp dword ptr [iat_abs32]
    pub fn jmp_iat(&mut self, iat_index: usize) {
        self.emit_slice(&[0xFF, 0x25]);
        let patch_offset = self.code.len();
        self.emit_i32(0);
        self.abs_fixups.push(AbsFixup {
            patch_offset,
            target_kind: AbsTarget::Iat,
            target_index: iat_index,
        });
    }

    pub fn ret(&mut self) {
        self.emit(0xC3);
    }

    /// ret imm16 (stdcall callee stack cleanup)
    pub fn ret_imm(&mut self, bytes: u16) {
        self.emit(0xC2);
        self.emit_u16(bytes);
    }

    /// rep stosd (fills ECX dwords at EDI with EAX)
    pub fn rep_stosd(&mut self) {
        self.emit_slice(&[0xF3, 0xAB]);
    }
}
