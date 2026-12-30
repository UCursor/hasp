# blood-core

Standalone Blood v0.0.24.0 library package containing pure deterministic core math primitives with `@export` C-ABI signatures (`rgb_pack`, `blend_channel`, `clamp_i32`, `rel_lum_q1000`, `axis_lock_dx`, `axis_lock_dy`) and 5 Blood unit tests.

## Local Windows GNU Verification (Blood 0.0.24 #2f887fb2)

- `blood check`: **passed** (`ok: check`, exit 0).
- `blood build --target x86_64-pc-windows-gnu`: **unsupported** (`error: unrecognized target 'x86_64-pc-windows-gnu'`).
- `blood build --emit staticlib --target windows-x64`: **unsupported** (`error: --staticlib is supported for arm64 Apple and Linux ELF targets only; 'x86_64-pc-windows-msvc' is not supported`).
- `blood test` and `blood build --emit cdylib --target windows-x64`: **blocked on this machine** because MSVC/Windows SDK libraries (`kernel32.lib`, `msvcrt.lib`, `ucrt.lib`, `vcruntime.lib`, etc.) are not installed.

## Building on Supported Targets

On macOS ARM64 or Linux x86_64/ARM64 (or Windows with Visual Studio Build Tools installed):

```sh
blood check
blood test
blood build blood_core.rgb_pack --release --emit staticlib --emit-header blood_core.h --rt-prefix hasp_blood --opt z --lto full
```
