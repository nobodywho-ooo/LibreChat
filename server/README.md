# LibreChat server (Rust)

Rewrite of the LibreChat backend. The React client talks to it through the
same `/api` contract defined in `packages/data-provider`; routes not ported yet
answer `501 {"code":"not_implemented"}`.

## Layout

    platform/   Db, Tx, Committed<T>, ApiError, config, telemetry
    shared/     types several modules need (ids, Actor); no business logic
    modules/    one folder per bounded context: domain/, application/, infrastructure/
    app/        composition root; bins: api, worker, migrate
    migrations/ plain SQL for every module, applied by `migrate`

Dependency rules: domain → shared. application → its domain + shared.
infrastructure → its application + domain, shared, platform. app → infrastructure crates.

## Conventions

- Handlers open `db.read()` / `db.write()`, build repositories on the
  transaction, call the use case and return `tx.commit(value)`. Dropping a
  transaction rolls it back.
- One repository port per aggregate, constructed on a `Tx`. `db.read()` opens it
  READ ONLY, so Postgres rejects writes made through it.
- Every table has `created_at`, `updated_at`, `version` and attaches the
  `touch_row()` trigger from the first migration:

      CREATE TRIGGER <table>_touch BEFORE UPDATE ON <table>
          FOR EACH ROW EXECUTE FUNCTION touch_row();

- Migration files are named `<timestamp>_<module>_<change>.sql`.

## Running locally

    docker compose -f server/compose.yml up -d   # Postgres, Kratos, Mailpit
    cd server && cp .env.example .env
    cargo run --bin migrate
    cargo run --bin api                          # http://127.0.0.1:3180

Point the Vite dev server at it:

    BACKEND_PORT=3180 npm run frontend:dev

| Service  | URL                          |
| -------- | ---------------------------- |
| api      | http://127.0.0.1:3180        |
| Kratos   | http://localhost:4433 (public), :4434 (admin) |
| Mailpit  | http://localhost:8025        |
| Postgres | postgres://librechat:librechat@localhost:5432/librechat |

## Checks

    cargo fmt --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace                       # needs DATABASE_URL; #[sqlx::test] makes a DB per test
    cargo sqlx prepare --workspace -- --all-targets   # after changing a query!/query_as!; commit .sqlx/
