# Schriften

## `font8x8.png` (ID `fonts/font8x8`)

8 × 8 Pixel, 16 × 6 Zeichen, U+0020 bis U+007F (U+007F leer), weiß, Deckung im Alphakanal. Laden mit `knorke_text::Font::from_grid(.., 16, 6, ' ')`.

- Herkunft: https://github.com/dhepper/font8x8, Revision `8e279d2d864e79128e96188a6b9526cfa3fbfef9`, Datei `font8x8_basic.h`
- Autor: Daniel Hepper, nach Marcel Sondaar und den IBM-VGA-Schriften
- Lizenz: Public Domain (laut README und Dateikopf)
- Umgewandelt am 2026-11-28 mit einem Einmal-Skript (Bit 0 = linkes Pixel einer Zeile).

## `atkinson_hyperlegible.ttf` (ID `fonts/atkinson_hyperlegible`)

TrueType, unverändert. Laden mit `Folder::bytes(id, "ttf")` und `knorke_text::Font::from_ttf` (Feature `ttf`).

- Herkunft: https://github.com/google/fonts, Revision `5026800714d07231937d92eb4cceabf06e05d74e`, Pfad `ofl/atkinsonhyperlegible/AtkinsonHyperlegible-Regular.ttf`
- Copyright 2020 Braille Institute of America, Inc.
- Lizenz: SIL Open Font License 1.1, Text in `atkinson_hyperlegible-OFL.txt` (muss mit der Schrift weitergegeben werden)
