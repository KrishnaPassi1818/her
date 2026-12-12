//! Read-only SQLite query tool (`R-P4-07`).

use aanya_sandbox_core::{SafePath, WorkspaceRoot};
use aanya_tools::{Tool, ToolCtx, ToolError, ToolOutput};
use aanya_types::{Tier, ToolAnnotations, ToolSpec};
use futures::future::BoxFuture;
use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;
use std::sync::Arc;

pub struct SqlQueryTool {
    root: Arc<WorkspaceRoot>,
    spec: ToolSpec,
}

#[derive(Deserialize)]
struct SqlArgs {
    db_path: String,
    sql: String,
    #[serde(default = "default_limit")]
    limit: usize,
}

const fn default_limit() -> usize {
    100
}

impl SqlQueryTool {
    pub fn new(root: Arc<WorkspaceRoot>) -> Self {
        Self {
            root,
            spec: ToolSpec {
                name: "db.sql_query".to_owned(),
                alias: "db_sql_query".to_owned(),
                description: "Execute a read-only SQL SELECT query against a workspace SQLite DB"
                    .to_owned(),
                short_description: None,
                input_schema: serde_json::json!({
                    "type": "object",
                    "properties": {
                        "db_path": { "type": "string" },
                        "sql": { "type": "string" },
                        "limit": { "type": "integer", "minimum": 1 }
                    },
                    "required": ["db_path", "sql"]
                }),
                annotations: ToolAnnotations {
                    read_only_hint: Some(true),
                    destructive_hint: Some(false),
                    idempotent_hint: Some(true),
                    open_world_hint: Some(false),
                },
                category: "db".to_owned(),
                tool_group: None,
                tainted_output: None,
                tier: Tier::ReadOnly,
                timeout_ms: 15_000,
            },
        }
    }
}

impl Tool for SqlQueryTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let args: SqlArgs =
                serde_json::from_value(input).map_err(|e| ToolError::Validation(e.to_string()))?;
            let sp = SafePath::parse_in_root(self.root.root_path(), &args.db_path)
                .map_err(|e| ToolError::Validation(e.to_string()))?;
            let full = self.root.root_path().join(sp.as_path());
            let conn = Connection::open_with_flags(&full, OpenFlags::SQLITE_OPEN_READ_ONLY)
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            conn.execute_batch("PRAGMA query_only = ON;")
                .map_err(|e| ToolError::Execution(e.to_string()))?;

            let mut stmt = conn
                .prepare(&args.sql)
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            let col_count = stmt.column_count();
            let col_names: Vec<String> = (0..col_count)
                .map(|i| stmt.column_name(i).unwrap_or("col").to_owned())
                .collect();
            let mut rows_out = Vec::new();
            let mut rows = stmt
                .query([])
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            while let Some(row) = rows
                .next()
                .map_err(|e| ToolError::Execution(e.to_string()))?
            {
                let mut obj = serde_json::Map::new();
                for (i, name) in col_names.iter().enumerate() {
                    let val: rusqlite::types::Value =
                        row.get(i).unwrap_or(rusqlite::types::Value::Null);
                    let jv = match val {
                        rusqlite::types::Value::Null => serde_json::Value::Null,
                        rusqlite::types::Value::Integer(n) => serde_json::json!(n),
                        rusqlite::types::Value::Real(f) => serde_json::json!(f),
                        rusqlite::types::Value::Text(s) => serde_json::json!(s),
                        rusqlite::types::Value::Blob(b) => {
                            serde_json::json!(format!("<blob {}B>", b.len()))
                        }
                    };
                    obj.insert(name.clone(), jv);
                }
                rows_out.push(serde_json::Value::Object(obj));
                if rows_out.len() >= args.limit {
                    break;
                }
            }
            Ok(ToolOutput {
                content: serde_json::to_string(&rows_out)
                    .map_err(|e| ToolError::Execution(e.to_string()))?,
                ..Default::default()
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio_util::sync::CancellationToken;

    #[tokio::test]
    async fn read_only_sql_queries_succeed_and_writes_fail() {
        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let db_file = tmp.path().join("test.sqlite");
        if let Ok(c) = Connection::open(&db_file) {
            let _ = c.execute_batch(
                "CREATE TABLE items (id INT, name TEXT); INSERT INTO items VALUES (1, 'rust');",
            );
        }
        let Ok(ws) = WorkspaceRoot::open(tmp.path()) else {
            return;
        };
        let tool = SqlQueryTool::new(Arc::new(ws));
        let ok = tool
            .call(
                ToolCtx {
                    cancel: CancellationToken::new(),
                },
                serde_json::json!({ "db_path": "test.sqlite", "sql": "SELECT id, name FROM items" }),
            )
            .await;
        assert!(matches!(ok, Ok(ref o) if o.content.contains("rust")));

        let write_err = tool
            .call(
                ToolCtx {
                    cancel: CancellationToken::new(),
                },
                serde_json::json!({ "db_path": "test.sqlite", "sql": "INSERT INTO items VALUES (2, 'bad')" }),
            )
            .await;
        assert!(write_err.is_err());
    }
}
