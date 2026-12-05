# Window / taskbar icon — measured verification

Round 2. Round 1 (`build-report.yaml`) added the `rune::set_app_icon` call and
cross-built the exe. This round answers "the icon is still not there".

## Linux: the icon was set all along; `xprop` lied

Before this round the app never called `set_app_icon`, so there was no icon.
After the call, the property read looked empty:

```
xprop -id $WIN _NET_WM_ICON
_NET_WM_ICON(CARDINAL) =
```

26 bytes of output, no data. **Wrong.** `xprop` truncates a property this large
and prints only the header. The same property read through `x11rb`
(`get_property(..., 0, u32::MAX/4)`) returns:

```
before: items=65538 format=32 bytes=262152 head=[256, 256, ...]
```

65,538 cardinals = 2 header words + 256 x 256 pixels.
`262152` bytes also proves `_NET_WM_ICON` at 256 px is a legal X11 request here
(x11rb negotiates BIG-REQUESTS; the old 262,140-byte core limit does not apply).

Proof of visibility, not of the property: `import -window root -crop
1280x60+0+1020` shows the bionichat taskbar button carrying the striped mark
(`/tmp/opencode/panel2.png`).

**Trap for next time:** never read `_NET_WM_ICON` with `xprop`. Use the probe at
`/tmp/opencode/iconprobe` (`x11rb`, reads the whole property) or resave with
`import` and look.

## The asset is dark on purpose

`assets/logo/bionichat-256.png` is 256x256 `PaletteAlpha`: corner
`rgba(0,0,0,0)`, centre `rgba(23,23,25,1)` — a near-black rounded tile with a
light striped mark, mean alpha 0.336. On a dark taskbar the tile disappears and
only the mark reads. That is the brand, not a bug; a square `#FFFFFF` fill would
be needed to make the tile visible on dark, and that is a design decision, not a
fix.

## Windows: the previous zip predated the icon call

Zip `1782ad0` (00:03) carried the `.rsrc` icon and the GUI subsystem but **no**
`set_app_icon`, so the window had no `WM_SETICON` and the taskbar fell back to
the window class: a generic icon.

Rebuilt zip `143fa20b` (01:14) contains the PNG bytes verbatim inside the exe
(`data.find(png) != -1`), so the call is compiled in:

| check | value |
|---|---|
| `bionichat.exe` subsystem | `00000002` (Windows GUI) |
| `core.exe` subsystem | `00000003` (Windows CUI) |
| `.rsrc` | 22,632 bytes (`favicon.ico`, 3 images) |
| CRT imports | 0 (`vcruntime`/`msvcp`/`ucrtbase` absent) |

winit applies both icons at creation (`platform_impl/windows/window.rs:1255-1256`
-> `WM_SETICON` `ICON_SMALL` + `ICON_BIG`), and Rune feeds it the 32 px and
256 px resizes of the same PNG.

**Not verified:** the Windows taskbar itself. No DWM here and the Wine GUI cannot
present a D3D12 surface. First real test is the user's PC.

## Delivery

`target/package/bionichat-windows-x64.zip`, 20 MB,
`sha256 143fa20b51fdaa21a61bdf483e41c7252e8e0c26ded8a2c828a14d67b8a1f9d3`.

The PC went unreachable during the transfer (`No route to host` on
192.168.100.3, timeout on 100.93.85.70), so the send is pending.
