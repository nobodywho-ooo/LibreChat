//! What every module's application layer needs: the transaction a use case
//! runs in, and the error its repository ports return.

mod db;

pub use db::{Committed, Db, DbError, Tx};
