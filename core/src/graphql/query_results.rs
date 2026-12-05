#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueryResults<T, R> {
    pub total: i64,
    pub first_key: T,
    pub last_key: T,
    pub results: Vec<R>,
}

pub fn check_page_args(
    first: Option<i32>,
    last: Option<i32>,
    offset: Option<i32>,
) -> async_graphql::Result<()> {
    let fetch = first.or(last).filter(|n| *n < 0);
    if let Some(value) = fetch {
        return Err(async_graphql::Error::new(format!(
            "Invalid value \"{value}\" for parameter \"result FETCH\""
        )));
    }
    if let Some(value) = offset.filter(|n| first.is_some() && *n < 0) {
        return Err(async_graphql::Error::new(format!(
            "Invalid value \"{value}\" for parameter \"result OFFSET\""
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::check_page_args;

    #[test]
    fn negative_page_args_are_rejected_like_h2() {
        assert!(check_page_args(None, None, None).is_ok());
        assert!(check_page_args(Some(0), None, Some(0)).is_ok());
        assert!(check_page_args(None, None, Some(-1)).is_ok());
        let fetch = check_page_args(Some(-1), None, None).map_err(|e| e.message);
        assert_eq!(
            fetch,
            Err("Invalid value \"-1\" for parameter \"result FETCH\"".to_string())
        );
        assert!(check_page_args(None, Some(-2), None).is_err());
        let offset = check_page_args(Some(1), None, Some(-3)).map_err(|e| e.message);
        assert_eq!(
            offset,
            Err("Invalid value \"-3\" for parameter \"result OFFSET\"".to_string())
        );
    }
}
