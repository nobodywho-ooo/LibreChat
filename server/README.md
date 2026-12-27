# LibreChat server (Rust)

Rewrite of the LibreChat backend. The React client talks to it through the
same `/api` contract defined in `packages/data-provider`; routes not ported yet
answer `501 {"code":"not_implemented"}`.

## Layout

    src/        composition root; bins: api, worker, migrate
    shared/     domain/, application/, infrastructure/ used by every module
    modules/    one folder per bounded context: domain/, application/, infrastructure/
    migrations/ plain SQL for every module, applied by `migrate`

## Conventions

- Handlers open `db.read()` / `db.write()`, call the use case with the
  Postgres repositories and return `tx.commit(value)`. Dropping a transaction
  rolls it back. `db.read()` is READ ONLY.
- Every table has `created_at`, `updated_at`, `version` and attaches the
  `touch_row()` trigger from the first migration:

      CREATE TRIGGER <table>_touch BEFORE UPDATE ON <table>
          FOR EACH ROW EXECUTE FUNCTION touch_row();

- Migration files are named `<timestamp>_<module>_<change>.sql`.

## Running locally

    docker compose -f server/compose.yml up -d   # Postgres, Kratos, Mailpit, Temporal, sandbox egress proxy
    cd server && cp .env.example .env
    cargo run --bin migrate
    cargo run --bin api                          # http://127.0.0.1:3180
    cargo run --bin worker                       # jobs; set SANDBOX_SOCKET for project sandboxes
    docker build -t librechat-sandbox sandbox    # the image project sandboxes run; tests `doc` while building

Project files are host directories under `WORKSPACES_DIR`, bind-mounted into
each project's container, where the agent runs as uid 1000. Ownership protects
what members upload, so in production that uid must map to a host user other
than the one the api runs as, and the api needs `CAP_DAC_OVERRIDE` and
`CAP_FOWNER` to manage the agent's files. The directory should sit on a
filesystem mounted `nosuid,nodev`, with `fs.protected_hardlinks` enabled.

Sandboxes sit on the internal `librechat-sandbox` network and reach the
internet only through `sandbox-proxy` (`docker/sandbox-proxy/squid.conf`),
which forwards HTTP and HTTPS to public addresses and refuses local and
private ones. The image points HTTP clients at the proxy.

With `TEMPORAL_ADDRESS` set, the api runs chat turns as Temporal workflows and
hosts their worker itself, so a turn survives an api restart; without it, turns
run in memory as before. `HARNESSES_FILE` lists the harnesses the agent can start
as workflows of their own (`docs/harnesses.md`).

Point the Vite dev server at it:

    BACKEND_PORT=3180 npm run frontend:dev

| Service  | URL                          |
| -------- | ---------------------------- |
| api      | http://127.0.0.1:3180        |
| Kratos   | http://localhost:4433 (public), :4434 (admin) |
| Mailpit  | http://localhost:8025        |
| Temporal | localhost:7233, UI http://localhost:8233 |
| Postgres | postgres://librechat:librechat@localhost:5432/librechat |

## Checks

    cargo fmt --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace                       # needs DATABASE_URL; #[sqlx::test] makes a DB per test
    cargo sqlx prepare --workspace -- --all-targets   # after changing a query!/query_as!; commit .sqlx/
