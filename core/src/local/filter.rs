#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderBy {
    Popular { ascending: bool },
    Latest { ascending: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterList {
    pub filters: Vec<OrderBy>,
}

impl FilterList {
    #[must_use]
    pub fn new(filters: Vec<OrderBy>) -> Self {
        Self { filters }
    }

    #[must_use]
    pub fn popular() -> Self {
        Self::new(vec![OrderBy::Popular { ascending: true }])
    }

    #[must_use]
    pub fn latest() -> Self {
        Self::new(vec![OrderBy::Latest { ascending: false }])
    }

    #[must_use]
    pub fn default_filters() -> Self {
        Self::popular()
    }
}

impl Default for FilterList {
    fn default() -> Self {
        Self::default_filters()
    }
}
