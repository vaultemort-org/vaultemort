# Vaultemort

Rust library in `src/vaultemort/` and CLI in `src/vaultemort-cli/`. Supports native targets and `wasm32-unknown-unknown`. Run `cargo test --locked` and `cargo check --lib --target wasm32-unknown-unknown --locked` before handing off.

```
src/vaultemort/
├── main.rs                   # library root and public re-exports
├── usecases/<camelCase>/     # mod.rs, main.rs, validator.rs, tests/
├── repositories/<camelCase>/ # mod.rs, main.rs, tests/
└── utils/                    # error, identity, encryption, mesh, storage, vault
src/vaultemort-cli/           # CLI argument parsing, command dispatch, tests/
```

The examples below use a made-up `renameItem` use case and `item` repository. Replace the names. Keep the shape.

## Data and functions

- Prefer plain data objects and standalone functions over object-oriented design. Pass structs or records to functions instead of attaching application behavior to the data.
- Prefer `vault::status(&vault)` over `vault.status()`.
- Keep trait integrations (`Display`, `Debug`, `From`, `Default`) and associated functions that only construct a value (`Storage::file`, `NetworkConfig::new`) free of business logic.

## Rust style

- Write Rust like straightforward TypeScript: descriptive names, simple loops, early returns, and `?`.
- Folder modules (`usecases/*`, `repositories/*`, `utils/storage`) keep all imports in `mod.rs`. Child files start with `use super::*;`. Flat files (`utils/*.rs`) import at the top.
- Separate each stage with a blank line. Skip stages that do not apply.
- Leave a blank line after every `if` block, unless the next line closes the enclosing block.
- Leave a blank line above item-level compiler attributes (`#[cfg(...)]`, `#[allow(...)]`) when another line precedes them.
- Return `Ok(value)`, `Ok(Struct { ... })`, or `Ok(())` for no value.
- Return a struct literal directly inside `Ok`. Assign existing values only. Compute calls, conversions, and conditions first:

```rust
let total = item::count(&params.vault);

Ok(ItemsResponse {
    owner: params.owner,
    total,
})
```

- Bind a call result first, then return it. Keep a one-line binding next to `Ok`:

```rust
let status = vault::status(&params.vault);
Ok(status)
```

- Leave a blank line before `Ok` after a multiline binding:

```rust
let saved = vault::commit(
    params.vault,
    &params.sync,
)
.await?;

Ok(saved)
```

- Use `let ... else` for early exits and plain `for` loops instead of long iterator chains:

```rust
let Some(record) = record else {
    return Ok(None);
};

let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
for (group, id) in pairs {
    groups.entry(group).or_default().push(id);
}
```

- Put helpers at the bottom of a file below a `// support` comment. Support functions are private: no `pub`, `pub(crate)`, or `pub(super)`.
- Comment only non-obvious reasons, in one line above the item:

```rust
// A starting agent waits for an active broadcast and excludes new ones.
pub(crate) async fn claim(storage: &Storage, role: Role) -> Result<Option<Claim>> {
```

## Errors

- Use case entry points return `UsecaseResult` (`Result<T, UsecaseError>`). Internal helpers return `anyhow::Result<T>` or `Result<T, Rejection>`.
- A use case ends in exactly one of three outcomes:

| Outcome | Raised in | Error type |
| --- | --- | --- |
| Success | `main.rs` | none, `Ok(response)` |
| Params error | `validator.rs` (and repository `Rejection` checks) | `UsecaseError::InvalidParams(Rejection)` |
| Failure | `main.rs`, repositories, utils | `UsecaseError::Failure(anyhow::Error)` |

- `UsecaseError` converts `anyhow::Error` automatically: any `Rejection` becomes `InvalidParams`, and everything else becomes `Failure`.
- Keep rejection messages clear and specific in `utils/error.rs`.
- Tolerate expected absence instead of failing when absence is a valid state.

## Use cases

- One use case per `usecases/camelCase/` folder. Register its snake_case module in `usecases/mod.rs`.
- Define `UsecaseResult` and any response type in `mod.rs`. Re-export `RawParams`, `ParamError`/`UsecaseError`, and the entry point.
- A use case exports one public function: its entry point. Everything else stays private to the folder.
- In `main.rs`, use `pub async fn name_usecase(raw_params: RawParams) -> UsecaseResult` (or `pub fn` for synchronous use cases).
- Start with `let params = parse_params(raw_params).await?;` (or `let params = parse_params(raw_params)?;` for sync use cases) followed by a blank line.
- The validator already rejected every bad input and verified access. `main.rs` assumes valid params, repeats no checks, and returns only success or failure.
- Tell the story in order: parse params → read data → change data → return `Ok`.
- Move complex steps into named functions below `// support` in the same file.
- Never import or call another use case, including its types. Share code through repositories or utilities.

`usecases/mod.rs`:

```rust
#[path = "renameItem/mod.rs"]
pub mod rename_item;
```

`usecases/renameItem/mod.rs`:

```rust
mod main;
mod validator;

use crate::repositories::{
    member,
    vault::{self, Vault},
};
use crate::{Storage, SyncOptions};
use anyhow::Result;
use validator::parse_params;

pub use crate::utils::error::{Rejection as ParamError, UsecaseError};
pub type UsecaseResult = crate::utils::error::UsecaseResult<String>;
pub use main::rename_item_usecase;
pub use validator::RawParams;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    mod usecase;
    mod validator;
}
```

`usecases/renameItem/main.rs`:

```rust
use super::*;

pub async fn rename_item_usecase(raw_params: RawParams) -> UsecaseResult {
    let params = parse_params(raw_params).await?;

    let json = vault::raw_json(&params.vault)?;
    Ok(json)
}
```

## Validators

- Define `RawParams`, `Params`, and `parse_params` in `validator.rs`.
- Always return a `Params` struct from `parse_params` (even when it holds a single field such as `vault: Vault`).
- Check all inputs and access requirements here. Reject invalid requests with `ParamError` (`Rejection`).
- Check only and do not normalize data. Validators may sync and open the replica (`vault::open_synced` / `vault::open_for_update`) to verify topic and admin access, passing the opened `Vault` to `main.rs` in `Params`.
- `RawParams` is `pub`. `Params` and `parse_params` are `pub(super)`.
- Check credentials and cheap request fields before opening storage or syncing over the mesh; verify topic and admin access before returning `Params`.
- Keep `validator.rs` in fixed order: `use super::*;` → local allowlist constants (if any) → `RawParams` → `Params` → `parse_params` → `// support`.
- Use `pub(super) async fn parse_params(raw_params: RawParams)` for async use cases so `main.rs` always starts with `let params = parse_params(raw_params).await?;`.
- Move shared field checks into `utils/` and use-case-specific multi-step checks into private `validate_*` helpers below `// support`.
- Prefer plain structs and `if` checks over tagged enums and single-arm `match` expressions.

`usecases/renameItem/validator.rs`:

```rust
use super::*;

pub struct RawParams {
    pub token: Option<String>,
    pub storage: Storage,
    pub sync: SyncOptions,
}

pub(super) struct Params {
    pub vault: Vault,
}

pub(super) async fn parse_params(raw_params: RawParams) -> Result<Params> {
    let member = member::get(raw_params.token.as_deref())?;

    let vault = vault::open_synced(&raw_params.storage, member, &raw_params.sync).await?;

    Ok(Params { vault })
}
```

## Repositories

- Use a singular camelCase folder per repository (e.g. `repositories/vault/`, `repositories/metadata/`). Register its snake_case module in `repositories/mod.rs`. Use `#[path = "camelCase/mod.rs"]` only when the folder name differs from the module name.
- Keep only module declarations, imports, repository-owned types, public re-exports, and test registration in `mod.rs` — no constants, values, or business functions. Put constants in `main.rs` or a dedicated private file. Put test-only imports inside its `#[cfg(test)] mod tests` block.
- Implement operations in `main.rs` (or focused private submodules for large repositories such as `mesh`). Keep private helpers below `// support` in that file.
- Use cases may import repository functions and types. Repositories must not depend on use cases or their types.
- Hide storage, crypto, and mesh details behind data-oriented functions.
- Read data → change data → return `Ok`. Use the same spacing and return rules as use cases.
- Take borrowed inputs (`&Vault`, `&Storage`, `&str`) when ownership is not required. Return plain structs or `Option` for missing data.

## Tests

- Keep tests in each component's `tests/` folder. Cover every success, rejection, and failure path.
- Split use case tests into `usecase.rs` and `validator.rs`. Mirror other module names under `tests/`.
- Group scenarios in `when_...` modules. Name tests `it_...` and reuse `test_support` fixtures.
- Put repository scenarios in `repositories/<camelCase>/tests/<public_function>.rs`. Start each file with `use super::*;` and group scenarios under `when_...`.
- Exercise private helpers through public functions. Do not expose helpers or register special test modules to test them directly.
- Arrange → act → assert, each separated by a blank line.
- Assert results and side effects.
