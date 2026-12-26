# `grape-win` — Компилятор GrapeLang (`.manda`) → Windows x86-64 `.exe`

[![Target Language: GrapeLang](https://img.shields.io/badge/Target-GrapeLang-722F37?style=for-the-badge&logoColor=white)](https://github.com/GrapeS-T/GrapeLang)
[![Compiler Language: Rust](https://img.shields.io/badge/Compiler-Rust-DEA584?style=for-the-badge&logo=rust&logoColor=black)](https://www.rust-lang.org/)
[![Platform: Windows x64](https://img.shields.io/badge/Platform-Windows%20x86--64-0078D6?style=for-the-badge&logo=windows&logoColor=white)](https://github.com/NeoKirilX/grape-win/releases/latest)
[![License: MIT](https://img.shields.io/badge/License-MIT-green?style=for-the-badge)](LICENSE)

Самостоятельный компилятор на **чистом Rust** (0 внешних крейтов, 0 линкеров, 0 GCC/MSVC/LLVM на этапе сборки `.manda`):
**парсит [GrapeLang (`GL-26`, `.manda`)](https://github.com/GrapeS-T/GrapeLang) и напрямую генерит нативный Windows PE32+ (`.exe`) x86-64 машинный код** без CRT с multi-DLL таблицей импорта (`KERNEL32.dll`, `USER32.dll`, `GDI32.dll`) для консольных и Win32 GUI framebuffer приложений.

## Языки
- **Сам компилятор:** **Rust** (`src/*.rs`, edition 2021, 0 зависимостей).
- **Компилируемый язык:** [**GrapeLang (`GL-26`, `.manda`)**](https://github.com/GrapeS-T/GrapeLang) — цвет **Wine (`#722F37`)**.
- **Примеры:** `examples/*.manda`.

## Возможности
- **Функции и рекурсия** (`fn name(a: i64, s: String) -> Ret:`), Win64 ABI (`RCX/RDX/R8/R9` + стек + 32B shadow space + 16B alignment).
- **Типы**: `i64` / `i32`, `bool`, `String` (null-terminated UTF-8 ptr), `void`.
- **`object` / `class` неймспейсы**: `static val`, `val`, `fn`.
- **Управляющие конструкции**: `if / elif / else`, `while`, `for i in a..b` / `a..=b`, `break`, `continue`, `return`, `pass`, `assert`.
- **Выражения**: арифметика, битовые (`& | ^ ~ << >> >>>`), логические short-circuit (`&& || !`), тернарник (`c ? a : b`), `f"..."` интерполяция, compound-присваивания (`+= -= *= /= %= ...`).
- **Встроенный zero-CRT рантайм**: консоль (`print`, `println`, `printInline`, `exit`, `sleep`, `ticks`, `abs`), память (`mem_alloc`, `mem_get`, `mem_set`) и Win32 GUI framebuffer с флагом `--gui` (`win_open`, `win_poll`, `win_clear`, `win_rect`, `win_present`, `win_key`, `win_mouse_x`, `win_mouse_y`, `win_mouse_down`).

## Команды
```powershell
cargo build --release
.\target\release\grape-win.exe build examples\hello.manda -o hello.exe --verbose
.\target\release\grape-win.exe run examples\fibonacci.manda
.\target\release\grape-win.exe run examples\fizzbuzz.manda
.\target\release\grape-win.exe check examples\hello.manda
```

## Лицензия
Проект распространяется под лицензией [**MIT**](LICENSE) — можно свободно брать, изменять и использовать (в том числе в коммерческих проектах) при условии сохранения уведомления об авторстве (`Copyright (c) 2026 NeoKirilX`).
