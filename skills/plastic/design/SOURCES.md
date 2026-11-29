# Sources for the bundled design skills

Plastic installs these files under its own `skills/plastic/design/` directory. Each row names the upstream GitHub repository and commit. The upstream license and any listed notice sit beside `SKILL.md` under their original filenames.

| Skill | Repository | Path | Commit | Fetched | License file | License | Notice |
| --- | --- | --- | --- | --- | --- | --- | --- |
| make-interfaces-feel-better | jakubkrehel/make-interfaces-feel-better | skills/make-interfaces-feel-better | 6d9f2f1df10e8ce2ae1708598a73b0506fb98794 | 2026-11-24 | LICENSE | MIT | - |
| emil-design-eng | emilkowalski/skills | skills/emil-design-eng | 64eb3deb9a5fbfa041faf783e0bc3fd635872e9c | 2026-11-24 | LICENSE | MIT | - |
| animate | emilkowalski/skills | skills/animate | 64eb3deb9a5fbfa041faf783e0bc3fd635872e9c | 2026-11-24 | LICENSE | MIT | - |
| review-animations | emilkowalski/skills | skills/review-animations | 64eb3deb9a5fbfa041faf783e0bc3fd635872e9c | 2026-11-24 | LICENSE | MIT | - |
| better-writing | jakubkrehel/skills | skills/better-writing | 672ae44ace6aaed65b86cbb1e2fd6fbea0e79578 | 2026-11-24 | LICENSE | MIT | - |
| better-colors | jakubkrehel/skills | skills/better-colors | 672ae44ace6aaed65b86cbb1e2fd6fbea0e79578 | 2026-11-24 | LICENSE | MIT | - |
| better-typography | jakubkrehel/skills | skills/better-typography | 672ae44ace6aaed65b86cbb1e2fd6fbea0e79578 | 2026-11-24 | LICENSE | MIT | - |
| better-ui | jakubkrehel/skills | skills/better-ui | 672ae44ace6aaed65b86cbb1e2fd6fbea0e79578 | 2026-11-24 | LICENSE | MIT | - |
| better-layout | jakubkrehel/skills | skills/better-layout | 672ae44ace6aaed65b86cbb1e2fd6fbea0e79578 | 2026-11-24 | LICENSE | MIT | - |
| impeccable | pbakaus/impeccable | .agents/skills/impeccable | b49177d32788f2dc585c42831d845dacf1ebed2c | 2026-11-24 | LICENSE | Apache-2.0 | NOTICE.md |
| frontend-design | anthropics/skills | skills/frontend-design | e4bb5d960d87126ff3b3a8af1a104b7db67560ba | 2026-11-24 | skills/frontend-design/LICENSE.txt | Apache-2.0 | - |
| dataviz | QwenLM/qwen-code | packages/core/src/skills/bundled/dataviz | cefe53688b0c17aa304fa478e0ec4f9b46f3dc53 | 2026-11-24 | LICENSE | Apache-2.0 | - |

Anthropic has no repository-wide license file at this pin. The bundle contains the license shipped with `frontend-design`. The `dataviz` copy comes from Qwen Code ([PR #6198](https://github.com/QwenLM/qwen-code/pull/6198)), not from Claude Code.

To re-fetch the pins, run `bash parity/tools/refresh-design-skills.sh .local/design-refresh` from the repository root. The command requires a new destination. Compare the extracted directories before updating the bundle and its installer file list.

## Motion faces

| Face | Official pinned archive | Archive member | Bundled asset | License |
| --- | --- | --- | --- | --- |
| Inter Variable | [rsms/inter v4.1](https://github.com/rsms/inter/releases/tag/v4.1) | `web/InterVariable.woff2` | `assets/fonts/InterVariable.woff2` | SIL OFL 1.1, `assets/fonts/Inter-LICENSE.txt` |
| JetBrains Mono Regular | [JetBrains/JetBrainsMono v2.304](https://github.com/JetBrains/JetBrainsMono/releases/tag/v2.304) | `fonts/webfonts/JetBrainsMono-Regular.woff2` | `tools/code-render/motion/code/editorial-font.mjs` (unmodified bytes, base64 encoded) | SIL OFL 1.1, `tools/code-render/motion/code/EDITORIAL-FONT-LICENSE.txt` |

Legacy `CodeBlock` keeps the Latin font from the locked `@fontsource/jetbrains-mono` 5.3.0 package, with its original `FONT-LICENSE.txt` (SIL OFL 1.1).

The browser renders both faces offline. The font test pins the upstream SHA-256
of both font files and both license files. The Inter files already matched the
release byte for byte. The mono replaces the Fontsource subset with the official
release file; its license differs from upstream only in trailing whitespace.
