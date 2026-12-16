//! What every module's application layer needs: the transaction a use case
//! runs in, the error its repository ports return, and pages of lists.

mod db;
mod page;

pub use db::{Committed, Db, DbError, Tx};
pub use page::{Page, PageCursor, PageRequest};
