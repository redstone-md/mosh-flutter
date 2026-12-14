# README visuals

## Logo

`mosh-mark.svg` is the Mosh mesh-node M: the geometry of the landing page's
`public/favicon.svg` in the colors of the app's dark palette, a
`primaryContainer` saffron tile (`#F2B34C`) with the mesh in
`onPrimaryContainer` (`#2A1B04`). The fixed saffron background keeps it
legible in GitHub's light and dark themes.

The app titlebar draws the same mesh in code (`MoshMark`), on a tile in the
palette's `primaryContainer` with the controls' corner and the mesh in
`onPrimaryContainer`: saffron with a dark mesh in the light and the dark
theme. The app icons are generated from this file, so they match it.

`assets/branding/mosh-mark.png` is a transparent 1024px export of this SVG and
the master of the app icons. The outside corners have zero alpha, with no white
matte.

Run `dart run scripts/generate_app_icons.dart` after exporting a new master.
The script uses the existing `image` dependency to generate the Windows ICO,
macOS and iOS asset catalogs, and Android launcher images. Windows and macOS
keep transparent corners; iOS uses a solid saffron background for the system's
icon mask. The macOS icon has padding matching the existing app-icon layout.
Linux loads the bundled PNG when creating its window. No new dependency is
required.

The Windows runner assigns the embedded icon to both the large and small window
icons before showing the window. The installer lane runs a native regression
that compares window-icon pixels with the embedded mark, including after window
recreation. The test executable stays outside the installer bundle.

## Desktop screenshot

`chat-desktop.png` renders the real `MoshApp` at 1440 × 900 logical pixels,
captured at 1.5× resolution. The bundled Onest weights and the icon fonts are
loaded through the existing preview helper.

The names, messages, attachments, delivery indicators and connection states
are fictional. `ScriptableGateway`, `ScriptableBridge` and the existing shell
harness supply the data. No Rust runtime, live network or personal data is used.

Regenerate from the repository root:

```sh
flutter test scripts/capture_readme.dart --dart-define=SETUP_PREVIEW=true
```

Inspect the PNG before committing it. The capture script is outside `test/`
so normal test runs do not rewrite documentation images.

## First-run screenshot

`first-run.png` renders the real first-run gate and name step at 1280 × 720.
The display name Alex is sample data. `FirstRunHarness` replaces disk and
native services using the existing preview helpers; no network is used.

To update this screenshot without recapturing the chat:

```sh
flutter test scripts/capture_readme.dart --dart-define=SETUP_PREVIEW=true --plain-name 'capture first-run'
```

The existing helper captures to `build/readme-first-run.png`; the script
copies that image into this directory.

## Mesh illustration

`mesh-conversations.png` was generated with the built-in `imagegen` tool on
2026-10-03. It is decorative artwork, not a diagram of runtime topology or
evidence of a security property. On 2026-12-14 its hue was rotated from the
former lime to the saffron of the current palette; nothing else changed. The
prompt below is the original one and still names the lime palette.

Prompt:

```text
Use case: stylized-concept. Asset type: a wide editorial banner illustration for the GitHub README of Mosh, a desktop-first peer-to-peer messenger. Generate a polished restrained 3D illustration at approximately 1792 by 640 pixels, very wide composition. Scene: matte charcoal background #0B0C0D. Subject: two beautifully crafted smoked-glass conversation bubbles, connected across a sparse peer-to-peer mesh of four small luminous nodes and fine curved paths. One bubble is dark translucent graphite, one has a softly lit lime edge. The arrangement conveys conversations traveling between devices. Fine silver edges, subtle glass refraction, carefully controlled lime green #B7D84A illumination, a few softly glowing packet dots traveling along the paths. Composition: centered horizontal composition, subject contained in the middle two thirds, generous clean dark margins, low camera angle with gentle depth, calm studio lighting, sharp elegant materials, understated and legible at small sizes. Match the existing Mosh charcoal and lime UI palette. No text, letters, logos, watermark, interface screenshot, computer screen, generic shield, padlock, cyberpunk decoration, purple, blue neon, busy particles, or exaggerated bloom. This is supporting artwork; the real product screenshot is separate.
```

## Linked-device illustration

`linked-devices.png` was generated with the built-in `imagegen` tool on
2026-10-03. `mesh-conversations.png` was the material, lighting and palette
reference. The laptop and phone are conceptual artwork; their screens do not
represent app UI. Its hue was rotated to saffron together with
`mesh-conversations.png`; the prompt below is the original one.

Prompt:

```text
Use case: stylized-concept. Asset type: a matching wide illustration for a GitHub README feature panel. Input image 1 is a MATERIAL, LIGHTING AND COLOR reference only; create a new scene, not an edit of those chat bubbles. Match its polished smoked glass, matte near-black #0B0C0D background, fine silver edges and restrained lime #B7D84A illumination. Primary request: show a desktop laptop and a smartphone connected as one user's linked messaging devices. Both devices are carefully made translucent graphite glass with blank dark screens containing only a small simple lime outlined conversation bubble, no text and no interface. A delicate short curved lime filament joins them, with a single small luminous packet between the devices. The laptop is on the left, the phone is on the right, both fully visible, gently angled toward each other, clean three-quarter product view. Wide horizontal composition approximately 1792 by 640 pixels, generous dark margins, subject in the central two thirds, calm studio reflections, same ground plane and subtle depth as the reference, beautifully controlled highlights. Make a visually coherent companion to the reference, elegant and quiet. No QR codes, padlocks, shields, decorative satellites, busy mesh, text, letters, logos, watermark, purple, blue neon, or exaggerated bloom. Supporting conceptual artwork, not a screenshot and not a network/security diagram.
```
