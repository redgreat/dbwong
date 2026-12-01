pub mod postgres;
pub mod probes;

pub mod mysql;
pub type SqlResult = (
    Vec<String>,
    Vec<String>,
    Vec<Vec<Option<String>>>,
    bool,
    Option<u64>,
);
pub mod sql_server;
pub mod xlsx;
