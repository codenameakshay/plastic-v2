# Editor fonts

Geist (Regular 400, SemiBold 600) and Geist Mono (Regular 400) are bundled
under the [SIL Open Font License 1.1](OFL.txt). The files and license are
from Vercel's official [v1.9.2 release archive](https://github.com/vercel/geist-font/releases/download/v1.9.2/geist-font-v1.9.2.zip),
whose tag points to [`ef2597cfc42f4797676df105517ccc0a1cfa6569`](https://github.com/vercel/geist-font/commit/ef2597cfc42f4797676df105517ccc0a1cfa6569).
The three fonts match the upstream archive byte for byte. The bundled
license differs only by the removal of one trailing space. No font was
extracted from the reference editor for redistribution.

| Archive member (under `geist-font/`) | Bundled SHA-256 |
| --- | --- |
| `Geist/ttf/Geist-Regular.ttf` | `2c460a7a71063e53491f343d44b382267bc0cf496e31db64865f962af3152e68` |
| `Geist/ttf/Geist-SemiBold.ttf` | `01923aa148e5202ae70a2e11b2ab4dc41b80bcc374aedccc913d47bb2f591c06` |
| `GeistMono/ttf/GeistMono-Regular.ttf` | `686914333e77a620c85b35481064788deb33fc25f69901bdbf296c1bbc26a7fe` |
| `OFL.txt` | `055f91395bbf674dc6e1ef4a06ca5bd43d6080eb34dfb53be0831aa950457722` |

The sans falls back to the macOS system UI face; the mono falls back to
Menlo. Delight and Denton are not bundled.
