# Themes (v1)

A theme is six colours. Both apps mix every other colour from those six in the same way, so a theme looks the same on the web and on the Mac, and a theme copied from one pastes into the other. This page pins the six, the mixes, the code a theme is copied as, how the choice is kept, and the fixtures both apps' tests share.

## 1. The six colours

In this order, each a 24-bit sRGB colour:

| # | Name       | In the interface |
| - | ---------- | ---------------- |
| 1 | `page`     | Background       |
| 2 | `ink`      | Text             |
| 3 | `muted`    | Secondary text   |
| 4 | `accent`   | Accent           |
| 5 | `ok`       | Success          |
| 6 | `danger`   | Danger           |

A theme is **light** when the page's WCAG relative luminance is above the ink's, and **dark** otherwise. That decides `hi` (§2), the people's colours, how deep shadows and the scrim behind dialogs are, and the system appearance (`color-scheme` on the web, Aqua or Dark Aqua on the Mac).

Contrast against the page, by the WCAG ratio: ink and muted need 4.5:1; accent, ok and danger need 3:1. Primary buttons set the page colour on the accent, so the accent's ratio covers their labels too. The custom theme dialog warns below these, and every preset passes.

## 2. Mixes

Every other colour is a mix of two others in sRGB: for each channel, `a × (1 − t) + b × t`, kept unrounded until drawn, which is what CSS's `color-mix(in srgb, a, b t%)` does. `hi` is white for a dark theme and black for a light one.

| Token          | From     | Toward  | t       | Used for |
| -------------- | -------- | ------- | ------- | -------- |
| `well`         | page     | muted   | 2.32%   | history's footer, the hatch |
| `wash`         | page     | muted   | 4%      | table rows under the pointer, the hatch |
| `pop`          | page     | muted   | 5.42%   | popovers |
| `raise`        | page     | muted   | 7.24%   | hovered rows and fields |
| `track`        | page     | muted   | 8.79%   | Focus's progress track |
| `press`        | page     | muted   | 10.34%  | the active tab, pressed controls, behind code |
| `menu`         | page     | muted   | 11.88%  | menus |
| `hover`        | page     | muted   | 12.41%  | rows in palettes and columns |
| `chrome`       | page     | muted   | 12.66%  | the window's hairlines |
| `sel`          | page     | muted   | 15.78%  | the selected row |
| `rule`         | page     | muted   | 18.87%  | rules |
| `ctl`          | page     | muted   | 21.97%  | control borders |
| `menu-line`    | page     | muted   | 25.07%  | menu borders and separators |
| `ctl-hover`    | page     | muted   | 34.63%  | control borders under the pointer |
| `sep`          | page     | muted   | 47.81%  | separators, link underlines |
| `faint`        | page     | muted   | 89.16%  | markdown markers, line numbers |
| `ink2`         | muted    | ink     | 42.18%  | secondary ink |
| `body`         | muted    | ink     | 60.67%  | the note's body text |
| `head`         | ink      | hi      | 33%     | headings, strong text |
| `accent-hover` | accent   | hi      | 15%     | a primary button under the pointer |

The amounts were fitted to the original Console palette: from its page `#0F1012`, ink `#ECEDEE` and muted `#8B9099`, they give back every one of its greys to within 1/255 a channel. A light theme gets the same steps in the other direction.

The accent's tint is the accent at 12% opacity, and the text selection is the accent at 24% (the web's at 28% outside the editor).

**People** wear one of seven colours, chosen by account ID in biko-core (`person_color`), and you wear the accent. A dark theme uses `#7C9CFF #FF7A9A #4FD1B5 #C792EA #F78C6C #C3E88D #89DDFF`. A light theme uses the same hues darker, at OKLCH lightness 0.52: `#4661BE #B13359 #017B67 #824FA1 #A94627 #567516 #137392`. On every preset each is at least 4.5:1 against the page (6.2:1 on the dark ones). So a person's colour is the same for everyone wearing the same theme.

**Code** in fenced blocks (on the web) colours strings, numbers, types and function names: `#C3E88D #F78C6C #89DDFF #82AAFF` for a dark theme, and `#506F0C #A24021 #056E8C #3C5FAD` for a light one. Keywords are `head`, comments `muted`, properties and operators `ink2`. `faint` isn't used on code's background, where it loses its contrast: backticks and fences are `muted` there.

## 3. Theme codes

A theme copies and pastes as 25 letters and digits, such as Tokyo's `2aReGwxUJBfUhxSM5ewBZoM5g`.

To write one:

1. Take the six colours in order as 18 bytes, most significant first: the number **n**, below 2¹⁴⁴.
2. Take **c**: FNV-1a (32-bit, offset basis `0x811C9DC5`, prime `0x01000193`) over those 18 bytes in the same order, modulo 28.
3. Write **n × 28 + c** in base 62, with the digits `0–9`, `A–Z` then `a–z`, most significant first, padded with `0` to 25 digits.

62²⁵ is 28.9 times 2¹⁴⁴, which is why there is room for c. It catches about 27 in 28 mistyped codes. It also spreads the first letter over the whole alphabet, rather than leaving it at `0`, `1` or `2`.

To read one, a client takes the first run of exactly 25 letters and digits that isn't part of a longer run, and reads it back: v in base 62, n = v div 28, c = v mod 28. It accepts the code when n is below 2¹⁴⁴ and c is the check of n. Failing that, it takes the first six hex colours in the text, each with or without `#`, between anything at all (commas, spaces, new lines). So a list such as `#0F1012,#ECEDEE,#8B9099,#F5B544,#3DD68C,#FF7B72` pastes too.

## 4. Choosing one

The choice is kept in the account's settings document as two preferences, so every device wears the same theme:

- `theme`: a preset's ID, or `custom`.
- `theme.custom`: the custom theme's code. It's kept while a preset is chosen, so switching back finds it.

A client that doesn't know the ID (a preset from a newer version) shows the default and leaves the setting as it is. A change from another device arrives with the settings, and the window eases into it.

Each device also keeps the last colours it showed (the web in `localStorage`, `biko.theme`; the Mac in `UserDefaults`, `theme`), to paint the sign-in screen before the settings can be read.

## 5. Presets

Ten, named for places in Japan, in the order the theme menu shows them, two rows of five: the three light ones, then the seven dark. The first is the default.

| ID          | Name      | Colours |
| ----------- | --------- | ------- |
| `matsuyama` | Matsuyama | `#FFF7EA #2C1C10 #7B6553 #D25B05 #3B7D2B #B4264E` |
| `nara`      | Nara      | `#EEF0E3 #1E2418 #646F57 #8B5A2B #2F7A3A #B33A2D` |
| `arita`     | Arita     | `#F5F7FB #111A35 #5C6886 #2142B5 #1A7D4D #C0352A` |
| `tokyo`     | Tokyo     | `#0B0B17 #EEEDFB #8E8BB0 #FF3EA5 #2EE6C5 #FF6A4D` |
| `kurashiki` | Kurashiki | `#141D44 #EEEAE0 #8E97BC #F5A33F #6ED7A9 #FF7D88` |
| `kagoshima` | Kagoshima | `#171413 #F2ECE8 #A0958F #FF6B2E #7FD69A #FF4D8D` |
| `okinawa`   | Okinawa   | `#04222A #E2F5F3 #7CA5A6 #FF8466 #59E0B5 #FF5E7E` |
| `osaka`     | Osaka     | `#1A0F21 #F6EDF4 #A291A8 #FF9139 #A7E56E #FF557F` |
| `uji`       | Uji       | `#0E140D #EEF1E3 #939B83 #B8D85C #5CD3C0 #FF7C61` |
| `kamakura`  | Kamakura  | `#15132C #ECEAF8 #9592B8 #A3AEFF #73DDB0 #FF7FA0` |

The web keeps them in `web/src/ui/theme.ts` and the Mac in `apple/Sources/BikoKit/Theme.swift`.

## 6. Fixtures

`spec/fixtures/themes.json` holds, for each preset, its colours, code, light or dark, every mix of §2 rounded to whole channels, and its people, plus the codes of a few other sets of colours. `bun run themes` in `web/` writes it from the web's presets and stylesheet. The web's tests (`web/tests/theme.test.ts`) check it still matches them, and the Mac's (`apple/Tests/BikoKitTests/ThemeTests.swift`) check the Mac against it. A change to the presets, the mixes or the code fails one side until the fixture and both apps agree.
