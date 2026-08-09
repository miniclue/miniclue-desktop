use sqlx::SqlitePool;

use crate::models::document::Document;

pub async fn get_documents_by_folder(
    pool: &SqlitePool,
    folder_id: &str,
    limit: i64,
    offset: i64,
) -> Result<Vec<Document>, sqlx::Error> {
    sqlx::query_as::<_, Document>(
        "SELECT id, folder_id, title, file_path, status, error_details, \
         total_pages, embeddings_complete, created_at, updated_at, accessed_at, completed_at \
         FROM documents WHERE folder_id = ? \
         ORDER BY created_at DESC LIMIT ? OFFSET ?",
    )
    .bind(folder_id)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await
}

pub async fn get_document(pool: &SqlitePool, id: &str) -> Result<Document, sqlx::Error> {
    sqlx::query_as::<_, Document>(
        "SELECT id, folder_id, title, file_path, status, error_details, \
         total_pages, embeddings_complete, created_at, updated_at, accessed_at, completed_at \
         FROM documents WHERE id = ?",
    )
    .bind(id)
    .fetch_one(pool)
    .await
}

pub async fn get_recent_documents(
    pool: &SqlitePool,
    limit: i64,
    offset: i64,
) -> Result<Vec<Document>, sqlx::Error> {
    sqlx::query_as::<_, Document>(
        "SELECT id, folder_id, title, file_path, status, error_details, \
         total_pages, embeddings_complete, created_at, updated_at, accessed_at, completed_at \
         FROM documents \
         ORDER BY accessed_at DESC LIMIT ? OFFSET ?",
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await
}

pub async fn count_all_documents(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    let row: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM documents")
        .fetch_one(pool)
        .await?;
    Ok(row.0)
}

pub async fn update_document(
    pool: &SqlitePool,
    id: &str,
    title: Option<&str>,
    folder_id: Option<&str>,
    accessed_at: Option<&str>,
) -> Result<Document, sqlx::Error> {
    let mut sets = vec!["updated_at = datetime('now')".to_string()];
    let mut binds: Vec<String> = Vec::new();

    if let Some(t) = title {
        binds.push(t.to_string());
        sets.push(format!("title = ?{}", binds.len()));
    }
    if let Some(f) = folder_id {
        binds.push(f.to_string());
        sets.push(format!("folder_id = ?{}", binds.len()));
    }
    if let Some(a) = accessed_at {
        binds.push(a.to_string());
        sets.push(format!("accessed_at = ?{}", binds.len()));
    }

    let id_pos = binds.len() + 1;

    let query = format!(
        "UPDATE documents SET {} WHERE id = ?{} \
         RETURNING id, folder_id, title, file_path, status, error_details, \
         total_pages, embeddings_complete, created_at, updated_at, accessed_at, completed_at",
        sets.join(", "),
        id_pos
    );

    let mut q = sqlx::query_as::<_, Document>(&query);
    for b in &binds {
        q = q.bind(b);
    }
    q = q.bind(id);

    q.fetch_one(pool).await
}

pub async fn get_document_ids_by_folder(
    pool: &SqlitePool,
    folder_id: &str,
) -> Result<Vec<String>, sqlx::Error> {
    let rows = sqlx::query_scalar("SELECT id FROM documents WHERE folder_id = ?")
        .bind(folder_id)
        .fetch_all(pool)
        .await?;
    Ok(rows)
}

pub async fn delete_document(pool: &SqlitePool, id: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM documents WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Reset a document back to `pending_processing` so it can be reprocessed in
/// place, without requiring the user to delete and re-upload the file.
///
/// Returns `false` (and makes no changes) if the document was not in the
/// `failed` state at the time this runs — e.g. a concurrent retry call (from
/// another window, or a duplicate command invocation) already claimed it.
/// The status-guarded `UPDATE` below is the atomic claim: only the caller
/// whose `UPDATE` actually affects a row proceeds to clear old pages and
/// should go on to spawn a processing pipeline, which prevents two racing
/// callers from both clearing data and starting duplicate pipelines for the
/// same document.
///
/// Deletes any pages left over from a previous (failed) run — this cascades
/// to `chunks` and `embeddings` via `ON DELETE CASCADE` — since `pages` has a
/// `UNIQUE(document_id, page_number)` constraint that a fresh
/// `pipeline::process_document` run would otherwise violate.
pub async fn reset_document_for_retry(pool: &SqlitePool, id: &str) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;

    let claimed = sqlx::query(
        "UPDATE documents SET status = 'pending_processing', error_details = NULL, \
         total_pages = 0, embeddings_complete = 0, completed_at = NULL, updated_at = datetime('now') \
         WHERE id = ? AND status = 'failed'",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        > 0;

    if !claimed {
        tx.rollback().await?;
        return Ok(false);
    }

    sqlx::query("DELETE FROM pages WHERE document_id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;
    Ok(true)
}

#[allow(dead_code)]
pub async fn update_document_status(
    pool: &SqlitePool,
    id: &str,
    status: &str,
    error_details: Option<&str>,
) -> Result<(), sqlx::Error> {
    if let Some(err) = error_details {
        sqlx::query(
            "UPDATE documents SET status = ?, error_details = ?, updated_at = datetime('now') WHERE id = ?",
        )
        .bind(status)
        .bind(err)
        .bind(id)
        .execute(pool)
        .await?;
    } else {
        sqlx::query("UPDATE documents SET status = ?, updated_at = datetime('now') WHERE id = ?")
            .bind(status)
            .bind(id)
            .execute(pool)
            .await?;
    }
    Ok(())
}

#[allow(dead_code)]
pub async fn create_document(
    pool: &SqlitePool,
    id: &str,
    folder_id: &str,
    title: &str,
    file_path: &str,
    status: &str,
) -> Result<Document, sqlx::Error> {
    sqlx::query_as::<_, Document>(
        "INSERT INTO documents (id, folder_id, title, file_path, status) \
         VALUES (?, ?, ?, ?, ?) \
         RETURNING id, folder_id, title, file_path, status, error_details, \
         total_pages, embeddings_complete, created_at, updated_at, accessed_at, completed_at",
    )
    .bind(id)
    .bind(folder_id)
    .bind(title)
    .bind(file_path)
    .bind(status)
    .fetch_one(pool)
    .await
}
