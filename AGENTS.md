# Backend (Rust, `server/`)

## Stack

tokio · axum + tower-http · sqlx (Postgres; `query!`/`query_as!`, `.sqlx` offline cache) ·
sea-query + sea-query-binder (only for dynamic list filters/sorting) · sqlx migrate (plain SQL) ·
serde + garde · thiserror (anyhow only in infrastructure and binaries) · underway (Postgres-backed
jobs + cron) · uuid v7 · chrono · tracing · Ory Kratos (auth only; no Hydra/Keto/Oathkeeper).

## Layout

    server/
      src/               composition root: router, AppState; bins: api, worker, migrate
      modules/<name>/
        domain/          entities, value objects, errors, policies: no sqlx/axum/tokio
        application/     services/<name>.rs, one per service; ports.rs (repository and
                         external-system traits)
        infrastructure/  repositories/<aggregate>_repository.rs, endpoints.rs (axum routes),
                         session.rs (user-management only), job handlers
      shared/
        domain/          types several modules need (ids, Actor, Role); no business logic
        application/     Db, Tx, Committed, DbError; axum only behind the `http` feature, which
                         shared/infrastructure enables so handlers can return `Committed<T>`
        infrastructure/  ApiError, Config, telemetry, job runner glue, Kratos client/proxy,
                         CurrentActor
      migrations/        plain SQL for all modules: <timestamp>_<module>_<change>.sql

Every layer depends only on lower layers of its own module and on the same or lower layer of
`shared`, enforced by Cargo: domain → shared/domain. application → its domain, shared/domain,
shared/application. infrastructure → its application and domain, all of shared. The root crate →
module infrastructure crates and shared. No module depends on another module's crates.

The root `Cargo.toml` is the composition root's package and the workspace. It never names module
crates in the workspace: `members` globs `shared/*` and `modules/*/*`, module crates depend on
siblings by relative path (`../domain`), and the root package has one dependency line per module
(its infrastructure crate).

## Domain

- Entities and aggregates are shared within their module, never across modules. Split a module
  when its domain grows too big.
- Entities hold domain fields only. `created_at`, `updated_at` and `version` are maintained by
  Postgres and stay in the database; `version` joins an entity only once it is edited across
  requests (forms).
- Entity methods may mutate `&mut self`, do no I/O, and leave the entity unchanged on error
  (check first, then mutate).
- When a follow-up action depends on the entity's state, the method returns an outcome enum saying
  so (e.g. `CancelOutcome::RefundNeeded { amount }`). Otherwise it returns nothing.
- Defaults that are domain rules live in the domain (e.g. `User::new` assigns the role), not in
  parameters every caller passes.
- Policies are pure authorization functions, e.g. `can_cancel(actor: &Actor, order: &Order) -> bool`.
- `Actor` is who performs the action: the signed-in user (our user id + role) or the system actor
  for jobs.

## Application

- Use cases are grouped into services, one file per service in `application/src/services/`
  (`user_management.rs`). A service is a struct holding its ports as fields, generic over them:
  `UserManagement<U: Users> { users: U }`. Each use case is a method on it with its own thiserror
  enum in the same file.
- Infrastructure names the concrete type (`type Service = UserManagement<PgUsers>`) and exports
  `service()` to build it; the root builds it once into `AppState`, and handlers take it with
  `State<Service>`. Ports are direct fields; once a service has about three, bundle them in one
  `Ports` trait with associated types so the service keeps a single type parameter.
- A use case method takes `&self`, `tx: &mut Tx` and its own inputs, and nothing else it can
  derive. It reads the actor from `tx.actor()`, checks policies, then: load → call entity
  methods → save → enqueue follow-up jobs. It never opens or commits a transaction.
- Follow-up jobs fixed for the use case are enqueued directly; state-dependent ones come from the
  entity's outcome.
- Ports are traits in `application/src/ports.rs`: one repository per aggregate, plus external
  systems (LLM providers, identity admin, storage, email) and the job queue. Repository methods
  take the caller's `&mut Tx` and return `DbError`; their futures are `+ Send`.
- Application code never calls `tx.conn()` and has no sqlx dependency.

## Infrastructure

- Repositories live in `infrastructure/src/repositories/<aggregate>_repository.rs`: unit structs
  implementing the port (`PgUsers: Users`), using `tx.conn()` with `query_as!`. There are no
  in-memory database fakes.
- Never `format!` into SQL; dynamic values via `push_bind`; dynamic identifiers only from enums.
- Handlers and job handlers open `db.read(actor)` or `db.write(actor)`, call the use case on the
  module's service, and return `tx.commit(value)` → `Committed<T>`, the only way to return
  success. `db.read` is `READ ONLY`; Postgres rejects writes through it.
- Map use-case errors to `ApiError` with an exhaustive `match`. Return `NotFound` for resources the
  actor may not access. Error bodies carry only a stable `code`.

## Concurrency

- Loads inside write use cases use `SELECT … FOR UPDATE`, so concurrent writes to the same row wait
  for each other. Reads elsewhere do not lock.
- Entities edited across requests carry `version`: `UPDATE … WHERE id = $1 AND version = $n
  RETURNING version`; no row → `Conflict` (409). The client sends back the version it loaded.
- Every table has `created_at`, `updated_at`, `version`. Each table's migration attaches the
  `touch_row()` `BEFORE UPDATE` trigger, which increments `version` and sets `updated_at`; the app
  never sets them itself.
- Single-statement updates (`SET stock = stock - $1 WHERE … AND stock >= $1`) need no extra locking.

## Side effects

- Jobs are enqueued in the same transaction as the write (outbox). External calls happen only in
  job handlers, never with a transaction open.
- Cross-module writes only via jobs. Cross-module reads only via the owning module's exported query
  functions.
- Job payloads carry IDs + `on_behalf_of`; handlers are idempotent.

## Auth

- Kratos runs headless with YAML config and owns credentials and identity traits (email, name) in
  its own database on our Postgres. Our app renders the auth pages against Kratos flow APIs.
  Do not copy Kratos-owned data into our tables; read it from the session.
- Clients reach Kratos only through the `/api/identity/*` proxy, which forwards an allowlist
  (`shared/infrastructure/src/kratos/proxy.rs`). Accounts are invite-only: registration is never
  forwarded.
- Handlers take `CurrentActor { actor, traits }`. It resolves the session (cookie, `X-Session-Token`
  or `Authorization: Bearer`) via Kratos `whoami`, then calls `Authenticator::resolve_actor`.
  `AppState` implements it with user-management's `session::resolve_actor`, which maps the identity
  to our user in a read transaction and provisions it in a write transaction on first sign-in.
  Shared code never depends on a module; the root wires them together.
- Single organisation per deployment; no multi-tenancy.

## Code style

- Code describes itself. No doc comments on functions: names and signatures carry the meaning,
  and a function that needs explaining gets renamed or split. Comment only behavior the code
  cannot show, inline where it happens; do not explain repositories, constructors or tests.
- Keep `server/README.md` short: setup and commands, not a description of every feature.

## Tests

- Use cases: `#[sqlx::test]` against real Postgres with the real repositories, one file per
  service in `infrastructure/tests/`. Domain: plain unit tests. HTTP (`tests/endpoints.rs`): the
  router in-process, with a stub server for Kratos.
- No repository tests and no tests for trivial wiring.

## Checks

Run in `server/`:

    cargo fmt --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace
    cargo sqlx prepare --workspace --check -- --all-targets   # re-run prepare after query or migration changes

Deploy order: migrations (ours + Kratos), then api, worker, Kratos.
