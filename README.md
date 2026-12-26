# `grape-win` — Компилятор GrapeLang (`.manda`) → Windows `.exe` (`x86-64` & `x86-32`)

[![Target Language: GrapeLang](https://img.shields.io/badge/Target-GrapeLang-722F37?style=for-the-badge&logoColor=white)](https://github.com/GrapeS-T/GrapeLang)
[![Compiler Language: Rust](https://img.shields.io/badge/Compiler-Rust-DEA584?style=for-the-badge&logo=rust&logoColor=black)](https://www.rust-lang.org/)
[![Platform: Windows x64 / x86](https://img.shields.io/badge/Platform-Windows%20x64%20%7C%20x86-0078D6?style=for-the-badge&logo=windows&logoColor=white)](https://github.com/NeoKirilX/grape-win/releases/latest)
[![License: MIT](https://img.shields.io/badge/License-MIT-green?style=for-the-badge)](LICENSE)

Самостоятельный компилятор на **чистом Rust** (0 внешних крейтов, 0 линкеров, 0 GCC/MSVC/LLVM на этапе сборки `.manda`):
**парсит [GrapeLang (`GL-26`, `.manda`)](https://github.com/GrapeS-T/GrapeLang) и напрямую генерит нативный Windows машинный код** без CRT с multi-DLL таблицей импорта (`KERNEL32.dll`, `USER32.dll`, `GDI32.dll`) для консольных и Win32 GUI framebuffer приложений.

## Версии компилятора (релиз)

| Файл | На чём запускается | Что компилирует |
| --- | --- | --- |
| **`grape-win-x64.exe`** | Windows **64-bit** | **x86-64** (`PE32+`, по умолчанию) и **x86-32** (`PE32`, `--arch x86`) |
| **`grape-win-x86.exe`** | Windows **32-bit** и **64-bit** (WOW64) | **x86-32** (`PE32`, по умолчанию) |

## Языки
- **Сам компилятор:** **Rust** (`src/*.rs`, edition 2021, 0 зависимостей).
- **Компилируемый язык:** [**GrapeLang (`GL-26`, `.manda`)**](https://github.com/GrapeS-T/GrapeLang) — цвет **Wine (`#722F37`)**.
- **Примеры:** `examples/*.manda`.

## Возможности
- **Два бэкенда без внешних линкеров**:
  - **`x64` (`PE32+`, AMD64)** — Win64 ABI (`RCX/RDX/R8/R9` + стек + 32B shadow space + 16B alignment), 64-битные слоты (`i64`/ptr), `GetTickCount64`.
  - **`x86` (`PE32`, i686)** — `cdecl` для пользовательских функций, `stdcall` для Win32 API и `WNDPROC`, 32-битные слоты (`i32`/ptr), `GetTickCount`, совместимо с 32-битной Windows (включая старые версии) и 64-битной через WOW64.
- **Типы**: `i64` / `i32`, `bool`, `String` (null-terminated UTF-8 ptr), `void`.
- **`object` / `class` неймспейсы**: `static val`, `val`, `fn`.
- **Управляющие конструкции**: `if / elif / else`, `while`, `for i in a..b` / `a..=b`, `break`, `continue`, `return`, `pass`, `assert`.
- **Выражения**: арифметика, битовые (`& | ^ ~ << >> >>>`), логические short-circuit (`&& || !`), тернарник (`c ? a : b`), `f"..."` интерполяция, compound-присваивания (`+= -= *= /= %= ...`).
- **Встроенный zero-CRT рантайм**: консоль (`print`, `println`, `printInline`, `exit`, `sleep`, `ticks`, `abs`), память (`mem_alloc`, `mem_get`, `mem_set`) и Win32 GUI framebuffer с флагом `--gui` (`win_open`, `win_poll`, `win_clear`, `win_rect`, `win_present`, `win_key`, `win_mouse_x`, `win_mouse_y`, `win_mouse_down`).

## Команды

### Запуск готовых сборок
```powershell
# 64-битная версия компилятора (по умолчанию собирает x64, с --arch x86 — 32-бит):
.\grape-win-x64.exe build examples\hello.manda -o hello-x64.exe --verbose
.\grape-win-x64.exe build examples\hello.manda -o hello-x86.exe --arch x86 --verbose
.\grape-win-x64.exe run examples\fibonacci.manda --arch x64
.\grape-win-x64.exe run examples\fizzbuzz.manda --arch x86

# 32-битная версия компилятора (работает и на 32-бит, и на 64-бит Windows; собирает x86):
.\grape-win-x86.exe build examples\hello.manda -o hello-x86.exe --verbose
.\grape-win-x86.exe run examples\fibonacci.manda
.\grape-win-x86.exe check examples\hello.manda
```

Алиасы для `--arch` / `--target`:
- `x64`, `x86_64`, `x86-64`, `amd64`, `win64`, `64`
- `x86`, `x86_32`, `x86-32`, `i686`, `i386`, `win32`, `32`

### Сборка из исходников
```powershell
# x64 версия (умеет компилировать x64 и x86):
cargo build --release --target x86_64-pc-windows-gnu

# x86 версия (умеет компилировать x86; нужен 32-битный MinGW/LLVM-MinGW линкер):
cargo build --release --target i686-pc-windows-gnullvm
```

## Лицензия
Проект распространяется под лицензией [**MIT**](LICENSE) — можно свободно брать, изменять и использовать (в том числе в коммерческих проектах) при условии сохранения уведомления об авторстве (`Copyright (c) 2026 NeoKirilX`).
