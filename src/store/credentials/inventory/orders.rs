use super::*;

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn submitted_order_survives_restart_without_moving_stock() -> Result<()> {
    use super::super::Store;
    let root = std::env::temp_dir().join(new_id()?);
    let owner = ("owner", "synthetic owner");
    let store = Store::new(&root, 72)?;
    store.setup(owner)?;
    let s = store.unlock(owner)?;
    let mill = s.save_supplier(72, "", "Mill", "")?;
    let leaf = s.save_item(72, &Item {
        name: "Leaf".into(), kind: "Tracked".into(), ..Item::default()
    }, &[])?;
    let lines = [Line::new(&leaf, 5, 8000)];
    assert!(s.submit_order(73, None, &mill, "", &lines).is_err());
    let number = s.submit_order(72, None, &mill, "", &lines)?;
    assert_eq!(number, "PO/1");
    drop(s);
    let s = store.unlock(owner)?;
    assert_eq!(s.order(72, &number)?.status, "Submitted");
    assert_eq!(s.history(72, &leaf)?.0, 0);
    Ok(())
}
