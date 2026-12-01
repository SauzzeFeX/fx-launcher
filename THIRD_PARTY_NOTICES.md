# Third-party notices

FX Launcher includes software written by other people. This file lists it and the licences it comes under. FX Launcher's own code is under the [MIT licence](LICENSE).

## Intel PresentMon (bundled program)

The installer includes `presentmon.exe`, version 2.6.0, unmodified, downloaded from
<https://github.com/GameTechDev/PresentMon/releases/tag/v2.6.0> and checked against a pinned SHA-256 hash.
FX Launcher uses it for frame timing.
PresentMon lists its own third-party components in
<https://github.com/GameTechDev/PresentMon/blob/v2.6.0/THIRD_PARTY.txt>.

PresentMon is under the MIT licence:

```
Copyright (C) 2017-2024 Intel Corporation

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"),
to deal in the Software without restriction, including without limitation
the rights to use, copy, modify, merge, publish, distribute, sublicense,
and/or sell copies of the Software, and to permit persons to whom
the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included
in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS
OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.  IN NO EVENT SHALL
THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES
OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE,
ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE
OR OTHER DEALINGS IN THE SOFTWARE.
```

## Libraries built into the app

The app is built from open-source Rust crates and JavaScript packages. The exact versions are in
[`src-tauri/Cargo.lock`](src-tauri/Cargo.lock) and [`package-lock.json`](package-lock.json).
None of them is under the GPL, LGPL or AGPL. Each package's own licence text is included with its source.

**Rust crates**, by licence:

| Licence | Crates |
|---|---|
| MIT, Apache-2.0, or a choice of the two | most crates, including Tauri, wry, tokio, reqwest, rustls, serde, rusqlite and the `windows` crates |
| Apache-2.0 only | `tao`, `sync_wrapper` |
| MPL-2.0 | `cssparser`, `cssparser-macros`, `selectors`, `dtoa-short`, `option-ext` |
| Unicode-3.0 | the ICU4X crates (`icu_*`, `zerovec`, `yoke` and related), and part of `unicode-ident` |
| ISC, BSD-3-Clause, Zlib | a few, including `rustls-webpki`, `untrusted`, `subtle`, `brotli`, `foldhash` |
| `Apache-2.0 AND ISC` | `ring` |
| `ISC AND (Apache-2.0 OR ISC)`, and for `aws-lc-sys` also `Apache-2.0 AND MIT AND BSD-3-Clause` and related terms | `aws-lc-rs`, `aws-lc-sys` |
| Unlicense or MIT, CC0 or MIT-0 or Apache-2.0, Apache-2.0 or BSL-1.0 | a few small crates |

The MPL-2.0 crates are used unmodified. Their source code is available at:
- `cssparser`, `cssparser-macros`: <https://github.com/servo/rust-cssparser>
- `selectors`: <https://github.com/servo/stylo>
- `dtoa-short`: <https://github.com/upsuper/dtoa-short>
- `option-ext`: <https://github.com/soc/option-ext>

SQLite is compiled into the app through `rusqlite`. SQLite is in the public domain.

**JavaScript packages in the app window**, by licence:

| Licence | Packages |
|---|---|
| MIT | React, React DOM, scheduler, Motion (`motion`, `framer-motion`, `motion-dom`, `motion-utils`), zustand, and small helpers |
| MIT or Apache-2.0 | `@tauri-apps/api` and the Tauri dialog, process and updater plugins |
| ISC | `lucide-react` (the icons in the app) |
| 0BSD | `tslib` |

The app's styles are generated with Tailwind CSS (MIT).

## Not bundled

- **Fonts.** FX Launcher ships no font files. It uses the fonts already on your PC.
- **Microsoft Edge WebView2.** The app window runs on WebView2, which is part of Windows or is installed from Microsoft. It is under Microsoft's own terms.
- **Cover art.** No game artwork ships with FX Launcher. The app downloads covers to your PC when you use it. See the Legal section of the [README](README.md#legal).

## FX Launcher's own parts

The app icon, the logo, the README images and the WoW companion addon (`src-tauri/addon/FXLauncher`) were made for this project and are under its MIT licence.
