# Library

What the app's Library shows: templates anyone can contribute, and the manifests of the
integrations.

| Folder | What | How it reaches users |
|---|---|---|
| `templates/` | Profile, setup and control templates, one JSON file each | Synced by the app within about an hour of a merge; also bundled into each release |
| `integrations/` | Name, needs and author of each integration (the code lives in `crates/`) | With an app update |
| `tools/` | The script CI uses to build the index and list commands | |

Every pull request here is reviewed by the maintainer before it is merged.

## Submit a template

1. In the app, build the profile, then **Profile settings → Save as template**. The file lands in
   `<config dir>/templates/<id>.json` (`~/.config/openmasterhub/` on Linux,
   `%APPDATA%\openmasterhub\` on Windows, `~/Library/Application Support/openmasterhub/` on
   macOS).
2. Copy it to `library/templates/<id>.json`. The file name must equal its `id`.
3. Fill in the header (below), remove every `image`, and set a real `category`.
4. Run `cd app && npm ci && npx vitest run src/lib/templates`.
5. Open a pull request with the
   [library template](https://github.com/hoxton314/openmasterhub/compare/main...main?template=library.md)
   and list every command the template runs.

## Format

```json
{
  "id": "krita",
  "kind": "profile",
  "name": "Krita",
  "about": "Brushes, layers, undo on the dial",
  "category": "Creative",
  "needs": ["keypad", "dial"],
  "author": { "name": "Jane Doe", "github": "jane-doe", "url": "https://jane.example" },
  "version": "1.0.0",
  "tags": ["painting"],
  "profile": { "name": "Krita", "apps": ["krita"], "page": [] }
}
```

| Field | Rule |
|---|---|
| `id` | 2 to 48 of `a-z`, `0-9`, `-`; unique; equals the file name |
| `kind` | `profile` (with `profile`), `setup` (with `setup`) or `control` (with `controls`) |
| `name`, `about`, `category` | Up to 40, 120 and 24 characters. Reuse a category the Library already has when one fits |
| `needs` | The modules it uses: `base`, `keypad`, `fader`, `knob`, `roller`, `dial` |
| `author.name` | Required. Shown as the credit on the card |
| `author.github` | Your GitHub login without `@`. A click on the credit opens this profile unless you set one of the two below |
| `author.url` | Optional `https://` link the credit opens instead (your site, a channel) |
| `author.handle` | Optional nickname instead of a link: `{ "service": "Discord", "name": "jane.doe" }`. A click copies it |
| `version` | `1.0.0`; raise it when you change the template |
| `tags` | Optional, up to 8 search words |
| `min_app` | Optional: the oldest app version that understands the template. Older apps skip it |

Every template and integration shows its credit in the same spot, and you choose what a click
does: `url` wins, then `handle`, then the GitHub profile.

The body is the same shape as the config (`docs/` and `examples/` describe it): a `profile` is one
`[[profile]]`, `controls` holds `dial`, `knob`, `fader` and `roller`, and a `setup` names profile
templates by `id`.

## Rules

- **Icons are fine:** `"icon": "mic"` names one of the built-in Lucide icons. Set `min_app`
  to a release that has them.
- **No images and no artwork.** Nothing from a game, and no font or icon set under a paid
  licence. Use labels and colours; game modes read artwork from the user's own install.
- **Commands are reviewed one by one.** A `cmd` action runs on the computer of everyone who adds
  the template, so the app shows them before a community template is added and CI lists them on
  the pull request. Keep them short and obvious: start a program, no downloads, no `sudo`, no
  pipes into a shell.
- **Your own work, under MIT.** By submitting you release the template under this repository's
  licence.
- Keys are the keypad's 5×3, indices 0 to 14. Templates up to 64 KB.
- App names in `apps` should cover Linux (window class), Windows (`Name*.exe`) and macOS (bundle
  id, such as `com.krita.krita`) when you know them.

`app/src/lib/templates/validate.ts` holds the exact checks.

## Submit an integration

An integration is code: a game mode in `crates/masterhub-games/src/games/`
(see [`docs/GAME_MODES.md`](../docs/GAME_MODES.md)) or a client of the live surface
([`docs/LIVE_SURFACE.md`](../docs/LIVE_SURFACE.md)). Add `integrations/<id>.json` next to it so
the Library can credit you:

```json
{
  "id": "my_game",
  "subtitle": "Game mode · reads your binds",
  "category": "Games",
  "needs": ["keypad", "dial"],
  "author": { "name": "Jane Doe", "github": "jane-doe" }
}
```

Open an issue first: integrations ship with a release and are maintained with the app.

## How syncing works

After a merge to `main`, the *Library* workflow packs `templates/` into `index.json` on the
`library-index` branch. The app reads that file from `raw.githubusercontent.com` at start and when
the Library opens (at most once an hour), checks every template again, and remembers the result
for offline use. A synced template replaces the bundled one with the same `id`. The switch
**Sync templates** in the Library turns this off; the app makes no other network request for it.
