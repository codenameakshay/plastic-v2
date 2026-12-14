# Fonts from Google Fonts

```sh
plastic fonts search --category handwriting --limit 8 --sheet hand.png --text "phir khat likh ke hi kehna"
plastic fonts search poppins
plastic fonts install Poppins --styles 600,700
plastic fonts install "Playfair Display" --styles 400italic,700italic
```

Plastic draws with the fonts on this Mac. `fonts` finds more on Google Fonts, which are open-source (most use the SIL Open Font License), and installs them for you. No account or key is needed.

## Find a font

`search` matches part of a family name, without regard to case. Without a name, it lists the most popular fonts. `--category` is `sans-serif`, `serif`, `display`, `handwriting` or `monospace`. `--limit` is 20 unless you set it. Each result gives the family, its category, and its styles.

`--sheet` writes one PNG: a row for each result in result order, with the family name small on the left and the sample large, black on white. The sample is the family name unless you set `--text`. Use the line you will really draw, so you see how its letters look. Look at the sheet before you pick. Over MCP, `search_fonts` returns the sheet as an image.

Pick by the look you want, not the name. A bold rounded sans like Poppins is `sans-serif`. Loose brush handwriting is `handwriting`. A heavy italic serif is `serif` in an italic style.

## Install it

`install` downloads the styles you list into `~/Library/Fonts` as `plastic-<Family>-<style>.ttf`. A style is a weight, with `italic` after it for italics: `400`, `700`, `400italic`. Without `--styles`, it installs every style the family has. Run it again and it skips files that are already there. The report gives the paths and the exact `css_font_family` name. Over MCP, use `install_font`.

Then use the name in a code graphic or a `<text>` item:

```tsx
<span style={{ fontFamily: "Poppins, Inter, sans-serif", fontWeight: 700 }}>Hello</span>
```

```tsx
<text start={0} end={2} textContent="Hello" fontFamily="Poppins" fontWeight={700} />
```

Install each weight you use. `fontWeight: 700` needs the `700` style. In a code graphic, keep Inter after the font (as above), because the lint does not allow a stack that starts with a generic family.

## When the font shows up

- Code graphics draw with a font as soon as it is installed, also in an editor window that is already open. Name the family exactly as the report's `css_font_family`. Frames drawn before the install are drawn again.
- Native `<text>` items in an editor window that was already open keep the fonts it saw when it started. Quit and reopen it for those. New `plastic` commands see the font at once.

Install the font first, then write the graphic.
