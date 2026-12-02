# WhiteSur icons

The macOS-style icons topbar's dock and rust-explorer show in place of Windows' own come from the
**WhiteSur icon theme** by Vince Liuice: https://github.com/vinceliuice/WhiteSur-icon-theme
(commit 73d8040, 2026-09-10).

They are licensed under the **GNU General Public License v3.0** (see `COPYING` in this folder), not under WinRust's
MIT / Apache-2.0 licence. They stay separate files: plugin-launcher installs them as they are, with this README and
`COPYING`, to `%ProgramData%\WinRust\icons`, and the programs read them from there at run time.

## What is here

The theme's SVGs, rendered to 128 x 128 PNGs (resvg), renamed for WinRust:

- `folders\<name>.png`: folder, documents, downloads, desktop, pictures, music, videos, home, trash
- `types\<extension>.png`: a file type's icon (pdf, zip, png, mp3, ...)
- `apps\<exe name>.png`: an app's icon in the dock, by its exe file name without `.exe`

Which theme icon becomes which file is in `scripts\whitesur-icons.py`.

## Your own icons

PNGs with the same names in `%APPDATA%\WinRust\icons` (same folders) win over these, for your PC only.
