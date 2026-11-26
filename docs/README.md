# Documentation map

Where documents live, which of them are normative, and where new ones belong.
Read this before adding a Markdown file to the repository.

## At the repository root

| File | Audience | Purpose |
|---|---|---|
| `README.md` | Users, contributors | Install, build, release, automation scripts |
| `GUIDE.md` | End users (中文) | Feature walkthrough, device setup, Rhai script reference |
| `CONTEXT.md` | Agents, contributors | Normative domain vocabulary |

**This is the complete root set — do not add new `.md` files at the repository root.**
The three files cross-link each other with root-relative paths; moving them breaks
those links.

## Under `docs/`

| Path | Status | Purpose |
|---|---|---|
| [`README.md`](README.md) | Living | This map, plus the rule for where new docs go |
| [`ipc-surface.md`](ipc-surface.md) | **Normative, frozen** | Authoritative catalogue of all 44 Tauri commands |
| [`api-key-spec.md`](api-key-spec.md) | **Normative** | User API key contract: DTOs, error mapping, HTTP validation, concurrency |
| [`e2e.md`](e2e.md) | Living | Running, extending and diagnosing the WebdriverIO + tauri-driver suite |
| [`adr/`](adr/README.md) | Living | Numbered architecture decision records |
| [`archive/`](archive/) | Historical | Point-in-time design notes and reviews; **not normative** |
| `presentation/` | Assets | `metabook-intro.html` and the screenshot used by `README.md` |

Two paths are load-bearing and must not be moved or renamed:

- `docs/ipc-surface.md` is read by `src-tauri/tests/command_surface.rs` and
  referenced by name in `src-tauri/src/error.rs`, `src/services/tauriClient.ts`
  and `.github/pull_request_template.md`. Any diff to it is reviewed as a
  breaking change (the IPC freeze, [ADR-005](adr/ADR-005-app-error-with-ipc-freeze.md)).
- `docs/e2e.md` is linked from `README.md`.

## Which document to update

| When you change… | Update |
|---|---|
| A Tauri command (add / remove / rename / reshape payload) | `docs/ipc-surface.md` + `src/services/tauriClient.ts` + contract tests, in one coordinated commit |
| API key DTO, error kind or validation semantics | `docs/api-key-spec.md` + `docs/ipc-surface.md` + [ADR-011](adr/ADR-011-user-api-key.md) |
| A Rhai binding is added / removed / renamed / given a new signature | `GUIDE.md` "内置函数参考" table + examples in the same commit; the `every_registered_fn_is_documented_in_guide` test fails until the table covers every `register_fn` name |
| A domain term, or a concept gets renamed | `CONTEXT.md`; add an ADR if a boundary changes |
| A new seam/port, a deferred item, or any "why did we do it this way?" | A new numbered ADR in `docs/adr/` **and** its row in `docs/adr/README.md` |
| E2E fixtures, PageObjects, CI failure triage | `docs/e2e.md`; rationale stays in ADR-010 |
| Install / build / release / user-facing behaviour | `README.md` in the same commit; feature walkthrough in `GUIDE.md` |

## Adding a document

1. **Living documentation** goes under `docs/` (or `docs/adr/` for decisions).
   Add a row to the table above.
2. **One-off agent output** — review reports, design drafts, delivery logs —
   goes under `docs/archive/` with a `YYYY-MM-DD-` prefix. Every archived file
   starts with a banner stating that it is historical, not normative, and
   linking to the current specification. Prefer distilling the conclusion into
   the relevant normative doc and not committing the report at all.
3. Never create a new Markdown file at the repository root.

Historical documents in `docs/archive/` describe the state of the code *at the
time they were written*. Paths inside them are relative to the repository root;
do not treat them as a source of truth for current behaviour.
