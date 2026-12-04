#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueryResults<T, R> {
    pub total: i64,
    pub first_key: T,
    pub last_key: T,
    pub results: Vec<R>,
}
