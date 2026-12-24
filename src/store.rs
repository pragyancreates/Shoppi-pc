#[cfg(all(test, feature = "encrypted"))]
mod tests {
    use super::*;

    #[test]
    fn reopen_requires_the_company_key() -> Result<()> {
        let root = std::env::temp_dir().join(format!("shoppi-{}", std::process::id()));
        let store = Store::new(&root, 1)?;
        drop(store.create(&[1; 32])?);
        assert!(store.create(&[2; 32]).is_err());
        assert!(store.open(&[2; 32]).is_err());
        let db = store.open(&[1; 32])?;
        assert_eq!(db.query_row("PRAGMA user_version", [], |r| r.get::<_, i32>(0))?, 2);
        drop(db);
        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}
