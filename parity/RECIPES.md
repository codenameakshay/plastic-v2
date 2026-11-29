# Recipe inventory

The reference editor has a server-backed recipe catalogue and can install
a recipe into a local project. These are separate from the examples
under the CLI's technique docs.

- The renderer requests `/api/v1/recipes` and
  `/api/v1/recipes/search`; the account search has a separate path.
  See `dist/renderer/assets/index-DrE0td15.js:1362421`,
  `:1159695`, and `:1159662`. No request was made during this audit.
- The renderer calls `recipes:install`. Main calls
  `projects.installRecipe` at `dist/main.js:2895475`, and the library
  worker implements `installRecipe` at `dist/library-worker.js:1522307`.
  The worker's project context points an agent to `recipe/RECIPE.md`
  at `dist/library-worker.js:1430872`.
- The ASAR does not contain the literal `read_recipe` or
  `write_recipe` registrations. They are in the packaged CLI,
  `app:cli.mjs:645357` and `:646081`, and absent from the MCP
  crawl. Reads can return recipe text or an image. Writes target
  user-generated recipe outputs and cannot replace the package's
  own files or inputs. Both tools have separate MCP obligations.
  The ASAR has recipe tour assets, not recipe project packages.
  The installed app's `Contents/Resources/director/` contains the
  `claude` executable; it has no recipe directory or manifest.
- Of 11 installed project bundles in the reference editor project library (`LIBRARY_DIR` in `tools/format-ids.mjs`),
  one contained an installed recipe: **Match-Cut SFX Edit**. Its local
  `recipe/` held a manifest, instructions, structure, inputs, a guide,
  shaders and a JSX template. Only the manifest name and its evidence
  pointer are in the ledger. No source project or recipe files were copied.
- The packaged color-grading guide has 13 named recipes and the 3D
  templates guide has five named scene examples. The ledger distinguishes
  these under `recipe.grade.*` and `recipe.scene.*` from installed recipe
  packages. It makes no claim about the unqueried server catalogue.

All locally identified recipes appear in `obligations/recipes.json`.
Director and the owner-excluded hosted features remain out of scope.

Plastic's private `recipes/` catalog contains all 19 locally identified
recipes. It adapts the Match-Cut brief and keeps its timing and starter
files. It requires local action clips, a soundtrack, and a sound map;
it does not copy prior user input, project media, or the guide image.
The grade recipes supply starting values and target measurements, and
the five scene recipes supply TSX starters. See the recipe command
documentation for the future Chat menu hook.
