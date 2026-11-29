# Timeline TSX library integration

`plastic_core::tsx` owns source parsing, printing and pure candidate reconciliation.
`eval_tree(repo_root, file, stdin)` is the explicit trusted-code escape hatch. The
sidecar resolves esbuild from `tools/code-render/node_modules`; no npm install or
new Rust dependency is needed here.

## CLI wiring

1. `plastic source print <project> --tsx`: load the project and its existing
   revision token, then write `tsx::print(&project, &rev)` to stdout.
2. `source check|apply <project> <file.tsx|-> [--eval] [--prefer file|editor]`:
   read UTF-8 text, extract `// plastic:rev <rev>` from the original source, and
   load that revision from the existing history mechanism. Pass that project as
   `base`; absent revision means `None`, not a guessed historical snapshot.
   A supplied but unavailable revision should fail in the CLI.
3. Without `--eval`, use `tsx::parse(&text)`. With `--eval`, call
   `tsx::eval_tree(repo_root, Some(file), None)` or, for `-`,
   `tsx::eval_tree(repo_root, None, Some(&text))`. Eval is **not a sandbox**;
   it transpiles and executes the generator with the user's authority.
4. Call `tsx::apply(base.as_ref(), &current, &tree, source_directory, prefer_file)`;
   `prefer_file` defaults to true, and `--prefer editor` sets it false. The source
   directory is the TSX file's parent (the project directory for stdin or the
   project's own source file), so `./` and `../` resolve predictably.
5. `check` displays diagnostics, conflicts, operation strings, `pending`, and
   `ingest` as `would ingest`, then discards the candidate. It must not save or
   copy anything. Syntax and apply errors downcast to `tsx::SourceError` for
   structured diagnostics. Evaluator failures include stderr in their error.
6. For `apply`, ingest/probe the returned paths through the CLI's existing media
   pipeline, replacing the candidate's temporary records **by their existing
   ids** (match records by canonical absolute `Media.path`). The library never
   copies media. If ingestion fails, do not save the candidate. Verify
   `candidate.problems().is_empty()` again, guard the current revision against a
   concurrent editor save, and save through the normal history/atomic-save path.
7. Regenerate the source using the newly saved revision. `Applied.ops` contains
   reporting strings, not edit-engine instructions: save `Applied.project` as
   one transaction; do not replay these strings as operations.

No API in this module writes a project or its source bundle. `apply` borrows the
original projects and returns a new project only after complete validation.

## Compatibility boundaries

- The header follows the reference editor's vocabulary and media table but cannot print
  proxy status, per-media frame rate, cast or original file byte sizes, which
  plastic's model does not store. It lists media dimensions and durations.
  Implicit `in`/`out` and other absent optional values may stay omitted.
- The root `markers` attribute is an exact model-valued array: marker times are
  stored as flick counts, not seconds. Omitting the attribute preserves the
  pinned base markers; `markers={[]}` explicitly removes them. Marker object
  fields must match the model (`id`, `at`, `name`) exactly.
- Source times are seconds converted to the nearest flick, not the reference editor's
  millisecond import rounding. This keeps non-millisecond plastic times exact.
  Irreversible values, baked LUT samples, mattes, reserved or dotted unsupported
  keys, and other model-only fields are stored as a sparse `plastic={{...}}`
  item patch. Common attributes remain editable outside that patch.
- New media paths get temporary typed records (canvas dimensions; provisional
  duration/audio metadata). The caller must probe and replace them at ingestion.
  Unfilled media elements also need synthetic media records because plastic
  requires every media-bearing item to reference a typed media entry.
- Code source, size and asset media ids are supported, including template
  `__PROPS__` substitution. Template size-comment inference, video-asset offset
  and loop behavior, shader-template catalog defaults and composition-specific
  controls are not implemented by this module. These require the caller's
  composition preparation workflow. Code/shader lint and render validation are
  also caller responsibilities; `Project::problems` validates model invariants,
  not a graphics program's correctness.
- A new clip's transform defaults to identity. The reference editor's auto-fill and
  auto-reframe behavior is not synthesized. `autoReframe`, captionComposition and
  other unknown item attributes remain in `Item.unsupported` rather than being
  silently rendered with different semantics.
- `layout` tracks cannot be represented by `TrackKind` and are rejected.
  Track visibility, mute, lock and solo flags are represented and merged
  independently. Unknown root and track attributes are rejected because the
  model has no slot for them; item-level unknown attributes are preserved.
- External `.cube` files are read into the model's baked LUT data, never copied
  into the project. `colorGrade.match` is rejected with a diagnostic for the
  caller's separate grading workflow; this module does not perform media analysis.
- Eval output has the same element schema (`type`, `props`, `children`), but
  generated elements receive line 1 because the JSX factory has no source map.
  It supports intrinsic elements and arrays, not React components or fragments.
  Syntax errors retain esbuild's original source location in stderr.
  Attribute values must survive JSON literally: undefined, non-finite numbers,
  unsafe integers, functions, symbols, cyclic objects and non-plain objects are
  rejected instead of silently dropping or converting their values.
- Timeline marker edits and item edits/deletions are three-way and keyed by id;
  competing edits report conflicts, and `--prefer` selects the winner. Track
  metadata fields (including lock and solo) merge independently. Item order for additions follows
  the file; untouched current items retain their order. Track metadata and
  stacking order are reconciled too.
  Editor-only tracks retain their stacking slots when a file adds a track;
  competing track metadata/order edits honor the same preference as item edits.
  Media names and stems resolve against the pinned revision first, so newly
  introduced editor media do not make an unchanged stale reference ambiguous.
  Use explicit item ids when retrying an edited source against the same stale
  revision: anonymous additions receive fresh ids on every apply. Reprinting
  after a successful apply supplies the assigned ids.

## Reproducible verification

```sh
export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
cargo test -p plastic-core --release tsx -- --include-ignored
cargo clippy -p plastic-core --all-targets --release -- -D warnings
node --test tools/tsx-eval/eval.test.mjs
```

Run these from the repository root. Fixture tests only read the bundle
and `mah4.plastic`; all scratch test files live in unique temporary directories.
