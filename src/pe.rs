/// Pure-Rust Windows x86-64 PE32+ (.exe) executable builder with multi-DLL IAT support.
/// Zero external linker, zero CRT, zero MSVC/GCC required at compile time!

use crate::x64::{FixupTarget, RipFixup};
use crate::x86::{AbsFixup, AbsTarget};

const IMAGE_BASE: u64 = 0x0040_0000;
const IMAGE_BASE_32: u32 = 0x0040_0000;
const SECTION_ALIGN: u32 = 0x1000;
const FILE_ALIGN: u32 = 0x0200;

fn align_up(val: u32, align: u32) -> u32 {
    (val + align - 1) & !(align - 1)
}

pub struct PeBuildInput {
    pub text: Vec<u8>,
    pub rdata: Vec<u8>,
    pub data: Vec<u8>,
    pub entry_offset: u32,
    pub rip_fixups: Vec<RipFixup>,
    /// List of `(dll_name, [fn_names...])`. IAT indices are assigned sequentially across all DLLs.
    pub imports: Vec<(&'static str, Vec<&'static str>)>,
    /// 3 = Console (CUI), 2 = Windowed GUI
    pub subsystem: u16,
}

pub fn build_pe64(mut inp: PeBuildInput) -> Vec<u8> {
    let text_rva: u32 = 0x1000;
    let text_vsize = inp.text.len().max(1) as u32;
    let text_raw_sz = align_up(text_vsize, FILE_ALIGN);

    let rdata_rva = text_rva + align_up(text_vsize, SECTION_ALIGN);
    let rdata_vsize = inp.rdata.len().max(1) as u32;
    let rdata_raw_sz = align_up(rdata_vsize, FILE_ALIGN);

    let data_rva = rdata_rva + align_up(rdata_vsize, SECTION_ALIGN);
    let data_vsize = inp.data.len().max(8) as u32;
    let data_raw_sz = align_up(data_vsize, FILE_ALIGN);

    let idata_rva = data_rva + align_up(data_vsize, SECTION_ALIGN);
    let (idata, iat_entry_rvas, desc_bytes, iat_dir_rva, iat_dir_sz) =
        build_idata_multi(idata_rva, &inp.imports);
    let idata_vsize = idata.len() as u32;
    let idata_raw_sz = align_up(idata_vsize, FILE_ALIGN);

    let headers_raw_sz: u32 = 0x200;
    let text_raw_off = headers_raw_sz;
    let rdata_raw_off = text_raw_off + text_raw_sz;
    let data_raw_off = rdata_raw_off + rdata_raw_sz;
    let idata_raw_off = data_raw_off + data_raw_sz;
    let size_of_image = idata_rva + align_up(idata_vsize, SECTION_ALIGN);

    // Patch all RIP-relative fixups in .text now that final section RVAs are known
    for fx in &inp.rip_fixups {
        let target_rva = match fx.target_kind {
            FixupTarget::Rdata => rdata_rva + fx.target_index as u32,
            FixupTarget::Data => data_rva + (fx.target_index as u32) * 8,
            FixupTarget::Iat => iat_entry_rvas[fx.target_index],
        };
        let next_rip_rva = text_rva + (fx.patch_offset as u32) + 4;
        let disp = (target_rva as i64 - next_rip_rva as i64) as i32;
        inp.text[fx.patch_offset..fx.patch_offset + 4].copy_from_slice(&disp.to_le_bytes());
    }

    let mut out = vec![0u8; (idata_raw_off + idata_raw_sz) as usize];

    // 1. DOS Header
    out[0..2].copy_from_slice(b"MZ");
    let pe_off: u32 = 0x40;
    w_u32(&mut out, 0x3C, pe_off);

    // 2. PE Signature + COFF File Header
    let p = pe_off as usize;
    out[p..p + 4].copy_from_slice(b"PE\0\0");
    w_u16(&mut out, p + 4, 0x8664); // AMD64
    w_u16(&mut out, p + 6, 4); // 4 sections
    w_u16(&mut out, p + 20, 0x00F0); // Optional header 240B
    w_u16(&mut out, p + 22, 0x0022); // EXECUTABLE_IMAGE | LARGE_ADDRESS_AWARE

    // 3. Optional Header PE32+
    let oh = p + 24;
    w_u16(&mut out, oh, 0x020B);
    out[oh + 2] = 1;
    w_u32(&mut out, oh + 4, text_raw_sz);
    w_u32(&mut out, oh + 16, text_rva + inp.entry_offset);
    w_u32(&mut out, oh + 20, text_rva);
    w_u64(&mut out, oh + 24, IMAGE_BASE);
    w_u32(&mut out, oh + 32, SECTION_ALIGN);
    w_u32(&mut out, oh + 36, FILE_ALIGN);
    w_u16(&mut out, oh + 40, 6);
    w_u16(&mut out, oh + 48, 6);
    w_u32(&mut out, oh + 56, size_of_image);
    w_u32(&mut out, oh + 60, headers_raw_sz);
    w_u16(&mut out, oh + 68, inp.subsystem);
    w_u16(&mut out, oh + 70, 0x0160);
    w_u64(&mut out, oh + 72, 0x0020_0000); // 2 MiB stack reserve
    w_u64(&mut out, oh + 80, 0x0002_0000); // 128 KiB stack commit
    w_u64(&mut out, oh + 88, 0x0020_0000);
    w_u64(&mut out, oh + 96, 0x0002_0000);
    w_u32(&mut out, oh + 108, 16);

    // Data Directory [1]: Import Table
    w_u32(&mut out, oh + 112 + 8, idata_rva);
    w_u32(&mut out, oh + 112 + 12, desc_bytes);

    // Data Directory [12]: IAT
    w_u32(&mut out, oh + 112 + 12 * 8, iat_dir_rva);
    w_u32(&mut out, oh + 112 + 12 * 8 + 4, iat_dir_sz);

    // 4. Section Table
    let st = oh + 240;
    write_sec(&mut out, st, b".text\0\0\0", text_vsize, text_rva, text_raw_sz, text_raw_off, 0x6000_0020);
    write_sec(&mut out, st + 40, b".rdata\0\0", rdata_vsize, rdata_rva, rdata_raw_sz, rdata_raw_off, 0x4000_0040);
    write_sec(&mut out, st + 80, b".data\0\0\0", data_vsize, data_rva, data_raw_sz, data_raw_off, 0xC000_0040);
    write_sec(&mut out, st + 120, b".idata\0\0", idata_vsize, idata_rva, idata_raw_sz, idata_raw_off, 0xC000_0040);

    // 5. Payloads
    out[text_raw_off as usize..text_raw_off as usize + inp.text.len()].copy_from_slice(&inp.text);
    out[rdata_raw_off as usize..rdata_raw_off as usize + inp.rdata.len()].copy_from_slice(&inp.rdata);
    out[data_raw_off as usize..data_raw_off as usize + inp.data.len()].copy_from_slice(&inp.data);
    out[idata_raw_off as usize..idata_raw_off as usize + idata.len()].copy_from_slice(&idata);

    out
}

fn build_idata_multi(
    base_rva: u32,
    imports: &[(&str, Vec<&str>)],
) -> (Vec<u8>, Vec<u32>, u32, u32, u32) {
    let ndlls = imports.len();
    let desc_sz = (ndlls + 1) * 20;
    let total_thunks: usize = imports.iter().map(|(_, fns)| fns.len() + 1).sum();
    let ilt_start = desc_sz;
    let iat_start = ilt_start + total_thunks * 8;
    let str_start = iat_start + total_thunks * 8;

    let mut strs = Vec::new();
    let mut dll_rvas = Vec::with_capacity(ndlls);
    let mut fn_rvas: Vec<Vec<u32>> = Vec::with_capacity(ndlls);

    for (dll_name, fns) in imports {
        let rva = base_rva + (str_start + strs.len()) as u32;
        dll_rvas.push(rva);
        strs.extend_from_slice(dll_name.as_bytes());
        strs.push(0);
        if strs.len() % 2 != 0 {
            strs.push(0);
        }
        let mut fr = Vec::with_capacity(fns.len());
        for fname in fns {
            let hrva = base_rva + (str_start + strs.len()) as u32;
            fr.push(hrva);
            strs.extend_from_slice(&0u16.to_le_bytes()); // Hint
            strs.extend_from_slice(fname.as_bytes());
            strs.push(0);
            if strs.len() % 2 != 0 {
                strs.push(0);
            }
        }
        fn_rvas.push(fr);
    }

    let mut buf = vec![0u8; str_start + strs.len()];
    let mut flat_iat_rvas = Vec::new();
    let mut thunk_cursor = 0usize;

    for i in 0..ndlls {
        let doff = i * 20;
        let ilt_off = ilt_start + thunk_cursor * 8;
        let iat_off = iat_start + thunk_cursor * 8;
        w_u32(&mut buf, doff, base_rva + ilt_off as u32); // OriginalFirstThunk
        w_u32(&mut buf, doff + 12, dll_rvas[i]); // Name
        w_u32(&mut buf, doff + 16, base_rva + iat_off as u32); // FirstThunk

        for (j, &hrva) in fn_rvas[i].iter().enumerate() {
            w_u64(&mut buf, ilt_off + j * 8, hrva as u64);
            w_u64(&mut buf, iat_off + j * 8, hrva as u64);
            flat_iat_rvas.push(base_rva + (iat_off + j * 8) as u32);
        }
        thunk_cursor += fn_rvas[i].len() + 1; // null terminator thunk
    }

    buf[str_start..str_start + strs.len()].copy_from_slice(&strs);

    (
        buf,
        flat_iat_rvas,
        desc_sz as u32,
        base_rva + iat_start as u32,
        (total_thunks * 8) as u32,
    )
}

pub struct Pe32BuildInput {
    pub text: Vec<u8>,
    pub rdata: Vec<u8>,
    pub data: Vec<u8>,
    pub entry_offset: u32,
    pub abs_fixups: Vec<AbsFixup>,
    /// List of `(dll_name, [fn_names...])`. IAT indices are assigned sequentially across all DLLs.
    pub imports: Vec<(&'static str, Vec<&'static str>)>,
    /// 3 = Console (CUI), 2 = Windowed GUI
    pub subsystem: u16,
}

pub fn build_pe32(mut inp: Pe32BuildInput) -> Vec<u8> {
    let text_rva: u32 = 0x1000;
    let text_vsize = inp.text.len().max(1) as u32;
    let text_raw_sz = align_up(text_vsize, FILE_ALIGN);

    let rdata_rva = text_rva + align_up(text_vsize, SECTION_ALIGN);
    let rdata_vsize = inp.rdata.len().max(1) as u32;
    let rdata_raw_sz = align_up(rdata_vsize, FILE_ALIGN);

    let data_rva = rdata_rva + align_up(rdata_vsize, SECTION_ALIGN);
    let data_vsize = inp.data.len().max(4) as u32;
    let data_raw_sz = align_up(data_vsize, FILE_ALIGN);

    let idata_rva = data_rva + align_up(data_vsize, SECTION_ALIGN);
    let (idata, iat_entry_rvas, desc_bytes, iat_dir_rva, iat_dir_sz) =
        build_idata_multi32(idata_rva, &inp.imports);
    let idata_vsize = idata.len() as u32;
    let idata_raw_sz = align_up(idata_vsize, FILE_ALIGN);

    let headers_raw_sz: u32 = 0x200;
    let text_raw_off = headers_raw_sz;
    let rdata_raw_off = text_raw_off + text_raw_sz;
    let data_raw_off = rdata_raw_off + rdata_raw_sz;
    let idata_raw_off = data_raw_off + data_raw_sz;
    let size_of_image = idata_rva + align_up(idata_vsize, SECTION_ALIGN);

    // Patch all absolute 32-bit VA fixups in .text now that final section RVAs are known
    for fx in &inp.abs_fixups {
        let target_rva = match fx.target_kind {
            AbsTarget::Rdata => rdata_rva + fx.target_index as u32,
            AbsTarget::Data => data_rva + (fx.target_index as u32) * 4,
            AbsTarget::Iat => iat_entry_rvas[fx.target_index],
            AbsTarget::Text => text_rva + fx.target_index as u32,
        };
        let va = IMAGE_BASE_32 + target_rva;
        inp.text[fx.patch_offset..fx.patch_offset + 4].copy_from_slice(&va.to_le_bytes());
    }

    let mut out = vec![0u8; (idata_raw_off + idata_raw_sz) as usize];

    // 1. DOS Header
    out[0..2].copy_from_slice(b"MZ");
    let pe_off: u32 = 0x40;
    w_u32(&mut out, 0x3C, pe_off);

    // 2. PE Signature + COFF File Header (i386)
    let p = pe_off as usize;
    out[p..p + 4].copy_from_slice(b"PE\0\0");
    w_u16(&mut out, p + 4, 0x014C); // IMAGE_FILE_MACHINE_I386
    w_u16(&mut out, p + 6, 4); // 4 sections
    w_u16(&mut out, p + 20, 0x00E0); // Optional header 224B (PE32)
    w_u16(&mut out, p + 22, 0x0102); // EXECUTABLE_IMAGE | 32BIT_MACHINE

    // 3. Optional Header PE32
    let oh = p + 24;
    w_u16(&mut out, oh, 0x010B); // PE32 magic
    out[oh + 2] = 1;
    w_u32(&mut out, oh + 4, text_raw_sz);
    w_u32(&mut out, oh + 16, text_rva + inp.entry_offset);
    w_u32(&mut out, oh + 20, text_rva); // BaseOfCode
    w_u32(&mut out, oh + 24, rdata_rva); // BaseOfData
    w_u32(&mut out, oh + 28, IMAGE_BASE_32); // ImageBase
    w_u32(&mut out, oh + 32, SECTION_ALIGN);
    w_u32(&mut out, oh + 36, FILE_ALIGN);
    w_u16(&mut out, oh + 40, 5); // MajorOSVersion (XP+)
    w_u16(&mut out, oh + 42, 1); // MinorOSVersion
    w_u16(&mut out, oh + 48, 5); // MajorSubsystemVersion
    w_u16(&mut out, oh + 50, 1); // MinorSubsystemVersion
    w_u32(&mut out, oh + 56, size_of_image);
    w_u32(&mut out, oh + 60, headers_raw_sz);
    w_u16(&mut out, oh + 68, inp.subsystem);
    // NX_COMPAT only (no DYNAMIC_BASE since we emit abs32 without a .reloc section)
    w_u16(&mut out, oh + 70, 0x0100);
    w_u32(&mut out, oh + 72, 0x0020_0000); // 2 MiB stack reserve
    w_u32(&mut out, oh + 76, 0x0002_0000); // 128 KiB stack commit
    w_u32(&mut out, oh + 80, 0x0010_0000); // 1 MiB heap reserve
    w_u32(&mut out, oh + 84, 0x0001_0000); // 64 KiB heap commit
    w_u32(&mut out, oh + 92, 16); // NumberOfRvaAndSizes

    // Data Directory [1]: Import Table
    w_u32(&mut out, oh + 96 + 8, idata_rva);
    w_u32(&mut out, oh + 96 + 12, desc_bytes);

    // Data Directory [12]: IAT
    w_u32(&mut out, oh + 96 + 12 * 8, iat_dir_rva);
    w_u32(&mut out, oh + 96 + 12 * 8 + 4, iat_dir_sz);

    // 4. Section Table
    let st = oh + 224;
    write_sec(&mut out, st, b".text\0\0\0", text_vsize, text_rva, text_raw_sz, text_raw_off, 0x6000_0020);
    write_sec(&mut out, st + 40, b".rdata\0\0", rdata_vsize, rdata_rva, rdata_raw_sz, rdata_raw_off, 0x4000_0040);
    write_sec(&mut out, st + 80, b".data\0\0\0", data_vsize, data_rva, data_raw_sz, data_raw_off, 0xC000_0040);
    write_sec(&mut out, st + 120, b".idata\0\0", idata_vsize, idata_rva, idata_raw_sz, idata_raw_off, 0xC000_0040);

    // 5. Payloads
    out[text_raw_off as usize..text_raw_off as usize + inp.text.len()].copy_from_slice(&inp.text);
    out[rdata_raw_off as usize..rdata_raw_off as usize + inp.rdata.len()].copy_from_slice(&inp.rdata);
    out[data_raw_off as usize..data_raw_off as usize + inp.data.len()].copy_from_slice(&inp.data);
    out[idata_raw_off as usize..idata_raw_off as usize + idata.len()].copy_from_slice(&idata);

    out
}

fn build_idata_multi32(
    base_rva: u32,
    imports: &[(&str, Vec<&str>)],
) -> (Vec<u8>, Vec<u32>, u32, u32, u32) {
    let ndlls = imports.len();
    let desc_sz = (ndlls + 1) * 20;
    let total_thunks: usize = imports.iter().map(|(_, fns)| fns.len() + 1).sum();
    let ilt_start = desc_sz;
    let iat_start = ilt_start + total_thunks * 4;
    let str_start = iat_start + total_thunks * 4;

    let mut strs = Vec::new();
    let mut dll_rvas = Vec::with_capacity(ndlls);
    let mut fn_rvas: Vec<Vec<u32>> = Vec::with_capacity(ndlls);

    for (dll_name, fns) in imports {
        let rva = base_rva + (str_start + strs.len()) as u32;
        dll_rvas.push(rva);
        strs.extend_from_slice(dll_name.as_bytes());
        strs.push(0);
        if strs.len() % 2 != 0 {
            strs.push(0);
        }
        let mut fr = Vec::with_capacity(fns.len());
        for fname in fns {
            let hrva = base_rva + (str_start + strs.len()) as u32;
            fr.push(hrva);
            strs.extend_from_slice(&0u16.to_le_bytes()); // Hint
            strs.extend_from_slice(fname.as_bytes());
            strs.push(0);
            if strs.len() % 2 != 0 {
                strs.push(0);
            }
        }
        fn_rvas.push(fr);
    }

    let mut buf = vec![0u8; str_start + strs.len()];
    let mut flat_iat_rvas = Vec::new();
    let mut thunk_cursor = 0usize;

    for i in 0..ndlls {
        let doff = i * 20;
        let ilt_off = ilt_start + thunk_cursor * 4;
        let iat_off = iat_start + thunk_cursor * 4;
        w_u32(&mut buf, doff, base_rva + ilt_off as u32); // OriginalFirstThunk
        w_u32(&mut buf, doff + 12, dll_rvas[i]); // Name
        w_u32(&mut buf, doff + 16, base_rva + iat_off as u32); // FirstThunk

        for (j, &hrva) in fn_rvas[i].iter().enumerate() {
            w_u32(&mut buf, ilt_off + j * 4, hrva);
            w_u32(&mut buf, iat_off + j * 4, hrva);
            flat_iat_rvas.push(base_rva + (iat_off + j * 4) as u32);
        }
        thunk_cursor += fn_rvas[i].len() + 1;
    }

    buf[str_start..str_start + strs.len()].copy_from_slice(&strs);

    (
        buf,
        flat_iat_rvas,
        desc_sz as u32,
        base_rva + iat_start as u32,
        (total_thunks * 4) as u32,
    )
}

#[allow(clippy::too_many_arguments)]
fn write_sec(
    out: &mut [u8],
    off: usize,
    name: &[u8; 8],
    vsize: u32,
    rva: u32,
    raw_sz: u32,
    raw_off: u32,
    chars: u32,
) {
    out[off..off + 8].copy_from_slice(name);
    w_u32(out, off + 8, vsize);
    w_u32(out, off + 12, rva);
    w_u32(out, off + 16, raw_sz);
    w_u32(out, off + 20, raw_off);
    w_u32(out, off + 36, chars);
}

fn w_u16(b: &mut [u8], off: usize, v: u16) {
    b[off..off + 2].copy_from_slice(&v.to_le_bytes());
}

fn w_u32(b: &mut [u8], off: usize, v: u32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

fn w_u64(b: &mut [u8], off: usize, v: u64) {
    b[off..off + 8].copy_from_slice(&v.to_le_bytes());
}
