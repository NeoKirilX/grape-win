# `grape-native` — Компилятор GrapeLang (`.manda`) → Native `.exe` (`x86-64` & `x86-32`)

[![Target Language: GrapeLang](https://img.shields.io/badge/Target-GrapeLang-722F37?style=for-the-badge&logoColor=white)](https://github.com/GrapeS-T/GrapeLang)
[![Compiler Language: Rust](https://img.shields.io/badge/Compiler-Rust-DEA584?style=for-the-badge&logo=rust&logoColor=black)](https://www.rust-lang.org/)
[![Platforms: Windows & Linux](https://img.shields.io/badge/Host-Windows%20%7C%20Linux%20%7C%20AppImage-0078D6?style=for-the-badge&logo=linux&logoColor=white)](https://github.com/NeoKirilX/grape-native/releases/latest)
[![License: MIT](https://img.shields.io/badge/License-MIT-green?style=for-the-badge)](LICENSE)

Самостоятельный кроссплатформенный компилятор на **чистом Rust** (0 внешних крейтов, 0 линкеров, 0 GCC/MSVC/LLVM на этапе сборки `.manda`): работает на **Windows и Linux (`x64` / `x86` / `ARM64` + `.AppImage`)**, **парсит [GrapeLang (`GL-26`, `.manda`)](https://github.com/GrapeS-T/GrapeLang) и напрямую генерит нативный машинный код Windows PE32+ / PE32 (`.exe`)** без CRT с multi-DLL таблицей импорта (`KERNEL32.dll`, `USER32.dll`, `GDI32.dll`) для консольных и Win32 GUI framebuffer приложений.

*(Ранее репозиторий назывался `grape-win` — старые ссылки GitHub редиректит сюда автоматически.)*

## Версии компилятора (релиз)

| Файл | ОС / Архитектура (хост) | Целевой формат |
| --- | --- | --- |
| **`grape-win-x64.exe`** | Windows **x86-64** | **x86-64** (`PE32+`, по умолчанию) и **x86-32** (`PE32`, `--arch x86`) |
| **`grape-win-x86.exe`** | Windows **x86-32** и **x64** (WOW64) | **x86-32** (`PE32`, по умолчанию) |
| **`grape-win-arm64.exe`** | Windows **ARM64** (`aarch64`) | **x86-64** (`PE32+`) и **x86-32** (`PE32`, `--arch x86`) |
| **`grape-win-linux-x64`** | Linux **x86-64** (static musl) | **x86-64** (`PE32+`) и **x86-32** (`PE32`, `--arch x86`) |
| **`grape-win-linux-arm64`** | Linux **ARM64** (static musl) | **x86-64** (`PE32+`) и **x86-32** (`PE32`, `--arch x86`) |
| **`grape-win-x86_64.AppImage`** | Linux **x86-64** AppImage | **x86-64** (`PE32+`) и **x86-32** (`PE32`, `--arch x86`) |
| **`grape-win-aarch64.AppImage`** | Linux **ARM64** AppImage | **x86-64** (`PE32+`) и **x86-32** (`PE32`, `--arch x86`) |

Сборка Windows- и Linux-версий (включая `.AppImage`) автоматизирована через GitHub Actions: [`.github/workflows/release.yml`](.github/workflows/release.yml).

## Языки
- **Сам компилятор:** **Rust** (`src/*.rs`, edition 2021, 0 зависимостей).
- **Компилируемый язык:** [**GrapeLang (`GL-26`, `.manda`)**](https://github.com/GrapeS-T/GrapeLang) — цвет **Wine (`#722F37`)**.
- **Примеры:** `examples/*.manda`.

## Возможности
- **Два бэкенда без внешних линкеров**:
  - **`x64` (`PE32+`, AMD64)** — Win64 ABI (`RCX/RDX/R8/R9` + стек + 32B shadow space + 16B alignment), 64-битные слоты (`i64`/ptr), `GetTickCount64`.
  - **`x86` (`PE32`, i686)** — `cdecl` для пользовательских функций, `stdcall` для Win32 API и `WNDPROC`, 32-битные слоты (`i32`/ptr), `GetTickCount`, совместимо с 32-битной и 64-битной (WOW64) Windows.
- **Типы**: `i64` / `i32`, `bool`, `String` (null-terminated UTF-8 ptr), `void`.
- **`object` / `class` неймспейсы**: `static val`, `val`, `fn`.
- **Управляющие конструкции**: `if / elif / else`, `while`, `for i in a..b` / `a..=b`, `break`, `continue`, `return`, `pass`, `assert`.
- **Выражения**: арифметика, битовые (`& | ^ ~ << >> >>>`), логические short-circuit (`&& || !`), тернарник (`c ? a : b`), `f"..."` интерполяция, compound-присваивания (`+= -= *= /= %= ...`).
- **Встроенный zero-CRT рантайм**: консоль (`print`, `println`, `printInline`, `exit`, `sleep`, `ticks`, `abs`), память (`mem_alloc`, `mem_get`, `mem_set`) и Win32 GUI framebuffer с флагом `--gui` (`win_open`, `win_poll`, `win_clear`, `win_rect`, `win_present`, `win_key`, `win_mouse_x`, `win_mouse_y`, `win_mouse_down`).

## Команды

### Windows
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

### Linux (static binary / AppImage)
```bash
chmod +x grape-win-linux-x64 grape-win-x86_64.AppImage

# Static musl бинарник:
./grape-win-linux-x64 build examples/hello.manda -o hello-x64.exe --verbose
./grape-win-linux-x64 build examples/hello.manda -o hello-x86.exe --arch x86 --verbose
./grape-win-linux-x64 check examples/hello.manda

# AppImage:
./grape-win-x86_64.AppImage build examples/hello.manda -o hello-x64.exe --verbose
./grape-win-x86_64.AppImage build examples/hello.manda -o hello-x86.exe --arch x86 --verbose
```

Алиасы для `--arch` / `--target`:
- `x64`, `x86_64`, `x86-64`, `amd64`, `win64`, `64`
- `x86`, `x86_32`, `x86-32`, `i686`, `i386`, `win32`, `32`

## Сборка из исходников
```bash
# Windows x64 / x86 / ARM64:
cargo build --release --target x86_64-pc-windows-gnu
cargo build --release --target i686-pc-windows-gnullvm
cargo build --release --target aarch64-pc-windows-gnullvm

# Linux static musl (x86_64 / aarch64):
cargo build --release --target x86_64-unknown-linux-musl
cargo build --release --target aarch64-unknown-linux-musl
```

## Лицензия
Проект распространяется под лицензией [**MIT**](LICENSE) — можно свободно брать, изменять и использовать (в том числе в коммерческих проектах) при условии сохранения уведомления об авторстве (`Copyright (c) 2026 NeoKirilX`).
