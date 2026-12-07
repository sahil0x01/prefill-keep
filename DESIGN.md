# keep — design notes

## Product and job

keep is a self-hosted, private notebook for one person. The screen's one job is to make writing a note feel like pulling a card out of a drawer: quick to start, calm to scan, easy to put away. The interface should disappear behind the writing.

The visual direction follows the prefill sites: warm paper, one near-black ink, lowercase editorial type, generous margins, thin rules, and a monospaced apparatus for labels, counts and timestamps. It is a notebook, not a dashboard: no gradients-as-decoration, no app-store gloss, no card carousel.

## Tokens

Colors are defined once in `public/app.css`:

| Token | Light | Dark | Use |
| --- | --- | --- | --- |
| `--paper` | `#f4f1e9` | `#131311` | page background |
| `--paper-deep` | `#ece7da` | `#1a1a17` | sidebar |
| `--card` | `#fbf9f3` | `#1d1d19` | raised surfaces, dialogs |
| `--ink` | `#1b1a16` | `#ece8dc` | text, primary buttons |
| `--ink-soft` | `#3e3b33` | `#c8c3b6` | body copy on cards |
| `--muted` | `#777267` | `#9b968a` | metadata |
| `--line` | `#d9d3c4` | `#34342d` | hairlines |
| `--accent` | `#3f5238` | `#a9bd9d` | focus, quiet emphasis |
| `--danger` | `#943a2e` | `#e69b8e` | destructive actions |

Note backgrounds are a separate six-token set (`--note-paper`, `--note-sand`, `--note-sage`, `--note-blush`, `--note-sky`, `--note-lilac`), muted so that text always keeps AA contrast. Dark mode uses the same hue families at low lightness. Never put saturated color behind body text.

Type:

- Display and note titles: `--font-serif`, an editorial old-style stack (Iowan, Palatino, Georgia).
- Body and controls: `--font-sans`, the system UI stack.
- Labels, counts, keyboard hints, timestamps: `--font-mono`, uppercase at 8–10 px with 0.07–0.14em tracking.

Spacing follows a 4 px base. Page padding grows from 14 px on phones to a 66 px gutter on wide screens. The note grid uses `repeat(auto-fill, minmax(232px, 1fr))` with 14 px gaps so cards feel like slips of paper rather than tiles.

## Layout

- Auth: split screen. The left panel is ink-colored with an oversized lowercase display line and a watermark `p_`; the right panel is paper with a 420 px form column. Below 760 px the left panel disappears and a small brand row appears above the form.
- App: a 268 px sticky sidebar (brand, nav counts, labels, account) and a max-1220 px reading column. The page title is a large serif headline; search sits to its right and drops below the title under 880 px.
- Notes: top-aligned grid, varied card heights. A pinned note is marked with a filled pin, not a separate section. Hover lifts a card by 2 px and reveals its small action row; touch devices always show the actions.
- Composer: a native `<dialog>` with a paper surface, a serif title field, and a toolbar above the prose. Under 620 px it becomes a full-screen sheet.
- Empty states, error messages and the toast use hairlines and left rules, never heavy fills.

## Components and interaction

- Buttons are 2 px-radius rectangles with mono lower-case labels. Primary is ink on paper; secondary is a hairline. Destructive actions only gain the danger color on hover.
- Inputs are 1 px hairline fields on card/paper; focus is a 1 px ink border, no glow. Focus-visible gets a 2 px accent outline.
- The editor toolbar uses small mono glyphs; active marks invert to ink. Link insertion asks for a URL, accepts only `http(s)` and `mailto`, and images are uploaded before being inserted.
- Note labels are pill-shaped mono chips. Colors are round swatches, selected with a double ring, not a checkmark.
- Motion is limited to 130–180 ms opacity/translate transitions. Respect `prefers-reduced-motion`.
- Every dialog closes on backdrop click, has an explicit close button, and focuses the title on open. Escape uses the native dialog behavior.

## Copy voice

Lowercase, concise, human. Actions are verbs: "new note", "save note", "archive", "move to trash". Empty states invite rather than instruct: "nothing here yet." Errors explain what happened and what to try, without blaming the person. Metadata uses lowercase abbreviations and relative dates ("3m", "2h", "yesterday").

## Accessibility

- Target WCAG 2.2 AA contrast in both color schemes; never rely on color alone (pins also have `aria-pressed`, labels have names).
- All icon-only controls have `aria-label`; toolbar buttons expose `aria-pressed`.
- Keyboard: native form controls, native dialogs, a skip link, visible focus, `mod+enter` saves the composer.
- Images have alt text from the filename; decorative marks are `aria-hidden`.
- Animations are minimal and disabled under `prefers-reduced-motion`.
