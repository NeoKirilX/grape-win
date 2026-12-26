# `grape-win` вЂ” РљРѕРјРїРёР»СЏС‚РѕСЂ GrapeLang (`.manda`) в†’ Windows `.exe` (`x86-64` & `x86-32`)

[![Target Language: GrapeLang](https://img.shields.io/badge/Target-GrapeLang-722F37?style=for-the-badge&logoColor=white)](https://github.com/GrapeS-T/GrapeLang)
[![Compiler Language: Rust](https://img.shields.io/badge/Compiler-Rust-DEA584?style=for-the-badge&logo=rust&logoColor=black)](https://www.rust-lang.org/)
[![Platform: Windows x64 / x86](https://img.shields.io/badge/Platform-Windows%20x64%20%7C%20x86-0078D6?style=for-the-badge&logo=windows&logoColor=white)](https://github.com/NeoKirilX/grape-win/releases/latest)
[![License: MIT](https://img.shields.io/badge/License-MIT-green?style=for-the-badge)](LICENSE)

РЎР°РјРѕСЃС‚РѕСЏС‚РµР»СЊРЅС‹Р№ РєРѕРјРїРёР»СЏС‚РѕСЂ РЅР° **С‡РёСЃС‚РѕРј Rust** (0 РІРЅРµС€РЅРёС… РєСЂРµР№С‚РѕРІ, 0 Р»РёРЅРєРµСЂРѕРІ, 0 GCC/MSVC/LLVM РЅР° СЌС‚Р°РїРµ СЃР±РѕСЂРєРё `.manda`):
**РїР°СЂСЃРёС‚ [GrapeLang (`GL-26`, `.manda`)](https://github.com/GrapeS-T/GrapeLang) Рё РЅР°РїСЂСЏРјСѓСЋ РіРµРЅРµСЂРёС‚ РЅР°С‚РёРІРЅС‹Р№ Windows РјР°С€РёРЅРЅС‹Р№ РєРѕРґ** Р±РµР· CRT СЃ multi-DLL С‚Р°Р±Р»РёС†РµР№ РёРјРїРѕСЂС‚Р° (`KERNEL32.dll`, `USER32.dll`, `GDI32.dll`) РґР»СЏ РєРѕРЅСЃРѕР»СЊРЅС‹С… Рё Win32 GUI framebuffer РїСЂРёР»РѕР¶РµРЅРёР№.

## Р’РµСЂСЃРёРё РєРѕРјРїРёР»СЏС‚РѕСЂР° (СЂРµР»РёР·)

| Р¤Р°Р№Р» | РќР° С‡С‘Рј Р·Р°РїСѓСЃРєР°РµС‚СЃСЏ | Р§С‚Рѕ РєРѕРјРїРёР»РёСЂСѓРµС‚ |
| --- | --- | --- |
| **`grape-win-x64.exe`** | Windows **64-bit** (`x86_64`) | **x86-64** (`PE32+`, РїРѕ СѓРјРѕР»С‡Р°РЅРёСЋ) Рё **x86-32** (`PE32`, `--arch x86`) |
| **`grape-win-x86.exe`** | Windows **32-bit** Рё **64-bit** (WOW64) | **x86-32** (`PE32`, РїРѕ СѓРјРѕР»С‡Р°РЅРёСЋ) |
| **`grape-win-arm64.exe`** | Windows **ARM64** (`aarch64`) | **x86-64** (`PE32+`) Рё **x86-32** (`PE32`) |
| **`grape-win-linux-x64`** | Linux **x86-64** (static musl) | **x86-64** (`PE32+`) Рё **x86-32** (`PE32`) |
| **`grape-win-linux-arm64`** | Linux **ARM64** (static musl) | **x86-64** (`PE32+`) Рё **x86-32** (`PE32`) |

Р”Р»СЏ СѓРїР°РєРѕРІРєРё **Linux `.AppImage`** (`x86_64` Рё `aarch64`) РґРѕР±Р°РІР»РµРЅ GitHub Actions workflow [`.github/workflows/release.yml`](.github/workflows/release.yml) (Р·Р°РїСѓСЃРєР°РµС‚СЃСЏ Р°РІС‚РѕРјР°С‚РёС‡РµСЃРєРё РїРѕ С‚РµРіСѓ `v*` РёР»Рё РІСЂСѓС‡РЅСѓСЋ С‡РµСЂРµР· `workflow_dispatch`).

## РЇР·С‹РєРё
- **РЎР°Рј РєРѕРјРїРёР»СЏС‚РѕСЂ:** **Rust** (`src/*.rs`, edition 2021, 0 Р·Р°РІРёСЃРёРјРѕСЃС‚РµР№).
- **РљРѕРјРїРёР»РёСЂСѓРµРјС‹Р№ СЏР·С‹Рє:** [**GrapeLang (`GL-26`, `.manda`)**](https://github.com/GrapeS-T/GrapeLang) вЂ” С†РІРµС‚ **Wine (`#722F37`)**.
- **РџСЂРёРјРµСЂС‹:** `examples/*.manda`.

## Р’РѕР·РјРѕР¶РЅРѕСЃС‚Рё
- **Р”РІР° Р±СЌРєРµРЅРґР° Р±РµР· РІРЅРµС€РЅРёС… Р»РёРЅРєРµСЂРѕРІ**:
  - **`x64` (`PE32+`, AMD64)** вЂ” Win64 ABI (`RCX/RDX/R8/R9` + СЃС‚РµРє + 32B shadow space + 16B alignment), 64-Р±РёС‚РЅС‹Рµ СЃР»РѕС‚С‹ (`i64`/ptr), `GetTickCount64`.
  - **`x86` (`PE32`, i686)** вЂ” `cdecl` РґР»СЏ РїРѕР»СЊР·РѕРІР°С‚РµР»СЊСЃРєРёС… С„СѓРЅРєС†РёР№, `stdcall` РґР»СЏ Win32 API Рё `WNDPROC`, 32-Р±РёС‚РЅС‹Рµ СЃР»РѕС‚С‹ (`i32`/ptr), `GetTickCount`, СЃРѕРІРјРµСЃС‚РёРјРѕ СЃ 32-Р±РёС‚РЅРѕР№ Windows (РІРєР»СЋС‡Р°СЏ СЃС‚Р°СЂС‹Рµ РІРµСЂСЃРёРё) Рё 64-Р±РёС‚РЅРѕР№ С‡РµСЂРµР· WOW64.
- **РўРёРїС‹**: `i64` / `i32`, `bool`, `String` (null-terminated UTF-8 ptr), `void`.
- **`object` / `class` РЅРµР№РјСЃРїРµР№СЃС‹**: `static val`, `val`, `fn`.
- **РЈРїСЂР°РІР»СЏСЋС‰РёРµ РєРѕРЅСЃС‚СЂСѓРєС†РёРё**: `if / elif / else`, `while`, `for i in a..b` / `a..=b`, `break`, `continue`, `return`, `pass`, `assert`.
- **Р’С‹СЂР°Р¶РµРЅРёСЏ**: Р°СЂРёС„РјРµС‚РёРєР°, Р±РёС‚РѕРІС‹Рµ (`& | ^ ~ << >> >>>`), Р»РѕРіРёС‡РµСЃРєРёРµ short-circuit (`&& || !`), С‚РµСЂРЅР°СЂРЅРёРє (`c ? a : b`), `f"..."` РёРЅС‚РµСЂРїРѕР»СЏС†РёСЏ, compound-РїСЂРёСЃРІР°РёРІР°РЅРёСЏ (`+= -= *= /= %= ...`).
- **Р’СЃС‚СЂРѕРµРЅРЅС‹Р№ zero-CRT СЂР°РЅС‚Р°Р№Рј**: РєРѕРЅСЃРѕР»СЊ (`print`, `println`, `printInline`, `exit`, `sleep`, `ticks`, `abs`), РїР°РјСЏС‚СЊ (`mem_alloc`, `mem_get`, `mem_set`) Рё Win32 GUI framebuffer СЃ С„Р»Р°РіРѕРј `--gui` (`win_open`, `win_poll`, `win_clear`, `win_rect`, `win_present`, `win_key`, `win_mouse_x`, `win_mouse_y`, `win_mouse_down`).

## РљРѕРјР°РЅРґС‹

### Р—Р°РїСѓСЃРє РіРѕС‚РѕРІС‹С… СЃР±РѕСЂРѕРє
```powershell
# 64-Р±РёС‚РЅР°СЏ РІРµСЂСЃРёСЏ РєРѕРјРїРёР»СЏС‚РѕСЂР° (РїРѕ СѓРјРѕР»С‡Р°РЅРёСЋ СЃРѕР±РёСЂР°РµС‚ x64, СЃ --arch x86 вЂ” 32-Р±РёС‚):
.\grape-win-x64.exe build examples\hello.manda -o hello-x64.exe --verbose
.\grape-win-x64.exe build examples\hello.manda -o hello-x86.exe --arch x86 --verbose
.\grape-win-x64.exe run examples\fibonacci.manda --arch x64
.\grape-win-x64.exe run examples\fizzbuzz.manda --arch x86

# 32-Р±РёС‚РЅР°СЏ РІРµСЂСЃРёСЏ РєРѕРјРїРёР»СЏС‚РѕСЂР° (СЂР°Р±РѕС‚Р°РµС‚ Рё РЅР° 32-Р±РёС‚, Рё РЅР° 64-Р±РёС‚ Windows; СЃРѕР±РёСЂР°РµС‚ x86):
.\grape-win-x86.exe build examples\hello.manda -o hello-x86.exe --verbose
.\grape-win-x86.exe run examples\fibonacci.manda
.\grape-win-x86.exe check examples\hello.manda
```

РђР»РёР°СЃС‹ РґР»СЏ `--arch` / `--target`:
- `x64`, `x86_64`, `x86-64`, `amd64`, `win64`, `64`
- `x86`, `x86_32`, `x86-32`, `i686`, `i386`, `win32`, `32`

### РЎР±РѕСЂРєР° РёР· РёСЃС…РѕРґРЅРёРєРѕРІ
```powershell
# x64 РІРµСЂСЃРёСЏ (СѓРјРµРµС‚ РєРѕРјРїРёР»РёСЂРѕРІР°С‚СЊ x64 Рё x86):
cargo build --release --target x86_64-pc-windows-gnu

# x86 РІРµСЂСЃРёСЏ (СѓРјРµРµС‚ РєРѕРјРїРёР»РёСЂРѕРІР°С‚СЊ x86; РЅСѓР¶РµРЅ 32-Р±РёС‚РЅС‹Р№ MinGW/LLVM-MinGW Р»РёРЅРєРµСЂ):
cargo build --release --target i686-pc-windows-gnullvm
```

## Р›РёС†РµРЅР·РёСЏ
РџСЂРѕРµРєС‚ СЂР°СЃРїСЂРѕСЃС‚СЂР°РЅСЏРµС‚СЃСЏ РїРѕРґ Р»РёС†РµРЅР·РёРµР№ [**MIT**](LICENSE) вЂ” РјРѕР¶РЅРѕ СЃРІРѕР±РѕРґРЅРѕ Р±СЂР°С‚СЊ, РёР·РјРµРЅСЏС‚СЊ Рё РёСЃРїРѕР»СЊР·РѕРІР°С‚СЊ (РІ С‚РѕРј С‡РёСЃР»Рµ РІ РєРѕРјРјРµСЂС‡РµСЃРєРёС… РїСЂРѕРµРєС‚Р°С…) РїСЂРё СѓСЃР»РѕРІРёРё СЃРѕС…СЂР°РЅРµРЅРёСЏ СѓРІРµРґРѕРјР»РµРЅРёСЏ РѕР± Р°РІС‚РѕСЂСЃС‚РІРµ (`Copyright (c) 2026 NeoKirilX`).
