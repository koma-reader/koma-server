use std::fmt::Write;

use super::order_by::SortOrder;

#[derive(Clone, Copy, Debug)]
pub struct FirstRowPerPartition<'a> {
    pub select_columns: &'a str,
    pub table_from: &'a str,
    pub ranked_on: Option<&'a str>,
    pub keys_from: &'a str,
    pub keys_where: Option<&'a str>,
    pub key_expr: &'a str,
    pub partition_by: &'a str,
    pub id_column: &'a str,
    pub order_by: &'a [(&'a str, SortOrder)],
    pub where_clause: Option<&'a str>,
}

impl FirstRowPerPartition<'_> {
    #[must_use]
    pub fn to_sql(&self) -> String {
        let ranked = self.ranked_on.unwrap_or(self.table_from);
        let mut sql = format!(
            "SELECT {} FROM (SELECT (SELECT {} FROM {} WHERE {} = {}",
            self.select_columns, self.id_column, ranked, self.partition_by, self.key_expr
        );
        if let Some(where_clause) = self.where_clause {
            let _ = write!(sql, " AND ({where_clause})");
        }
        sql.push_str(" ORDER BY ");
        for (column, direction) in self.order_by {
            let _ = write!(sql, "{column} {}, ", direction.as_sql());
        }
        let _ = write!(
            sql,
            "{} ASC LIMIT 1) AS first_id FROM {}",
            self.id_column, self.keys_from
        );
        if let Some(keys_where) = self.keys_where {
            let _ = write!(sql, " WHERE {keys_where}");
        }
        let _ = write!(
            sql,
            ") AS first_rows INNER JOIN {} ON first_rows.first_id = {}",
            self.table_from, self.id_column
        );
        sql
    }
}
