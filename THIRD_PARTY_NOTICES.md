# Third-Party Notices

`toolbx+` incorporates and adapts portions of MIT-licensed code from:

## mrpicker

- Source: https://github.com/MrNizzy/mrpicker
- License: MIT License

```text
MIT License

Copyright (c) 2026 MrNizzy

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Motion & UI Pattern Inspirations

Spring physics, sliding tab pills, rolling numeric readouts, squircle geometry,
and physics toast behaviors in `src/anim.rs` and `src/settings_window.rs` are
clean-room pure-Rust ports of interaction patterns from the `rustyfiles` live
design spec (`look.json`) and MIT/open-source UI motion conventions (Motion
Primitives, SmoothUI, Origin UI / COSS, NumberFlow, Sonner, Magic UI). No
JavaScript runtime or WebView is bundled.
