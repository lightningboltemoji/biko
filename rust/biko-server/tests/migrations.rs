//! The schema migrator, on fresh databases and on ones from earlier builds.

use sqlx::Row;

#[tokio::test]
async fn adopts_databases_from_the_old_sqlx_migrator() {
    let dir = tempfile::tempdir().unwrap();
    // A database as early builds left it: the first schema, recorded only in
    // sqlx's table, with user_version still 0.
    {
        let opts = sqlx::sqlite::SqliteConnectOptions::new()
            .filename(dir.path().join("biko.db"))
            .create_if_missing(true);
        let pool = sqlx::SqlitePool::connect_with(opts).await.unwrap();
        sqlx::raw_sql(include_str!("../migrations/0001_init.sql")).execute(&pool).await.unwrap();
        sqlx::raw_sql(
            "create table _sqlx_migrations (version integer primary key, description text);
             insert into _sqlx_migrations values (1, 'init');",
        )
        .execute(&pool)
        .await
        .unwrap();
        pool.close().await;
    }
    let db = biko_server::state::open_db(dir.path()).await.unwrap();
    let v: i64 = sqlx::query("pragma user_version").fetch_one(&db).await.unwrap().get(0);
    assert_eq!(v, 3);
    sqlx::query("select sig from entries").fetch_all(&db).await.expect("0002 ran");

    // And a fresh one runs everything.
    let fresh = tempfile::tempdir().unwrap();
    let db = biko_server::state::open_db(fresh.path()).await.unwrap();
    let v: i64 = sqlx::query("pragma user_version").fetch_one(&db).await.unwrap().get(0);
    assert_eq!(v, 3);
}
