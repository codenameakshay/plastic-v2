# Import a native Premiere project

```sh
plastic project import-premiere edit.prproj --sequence "Main Edit" --out ./imported.plastic
```

Use a native `.prproj` file, usually gzip-compressed XML. If the file
has more than one top-level sequence, select a sequence by name or
id. If you omit `--out`, Plastic uses the source filename in the
project library. Plastic does not replace an existing project.
The importer rejects files or expanded XML over 64 MiB, XML with a
document type declaration, and XML with more than one million nodes.

The import includes cuts, source trims, separate audio, supported fades,
static crop, and static motion and opacity. Linked audio with different
cuts keeps its own item and trim. Plastic tries the saved absolute media
path first. If that path is missing, Plastic tries paths relative to
the `.prproj`. The new project references media in place. Premiere and
the reference editor do not run.

Review the returned `issues` array. It lists missing media and unsupported
items, including nested sequences and generators. It also lists
approximations such as retiming, two-sided transitions, and animated crop.

MCP: `import_premiere` takes `file` and optional `sequence` and `out`.

