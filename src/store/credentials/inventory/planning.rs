use super::*;

#[cfg(all(test,feature="encrypted"))]
#[test]
fn inbox_follows_activity_and_account() -> Result<()> {
    let store=super::super::Store::new(&std::env::temp_dir().join(new_id()?),77)?;
    let owner=("owner","synthetic owner");
    store.setup(owner)?;
    let s=store.unlock(owner)?;
    assert!(s.inbox(77)?.events.is_empty());
    let key=s.save_item(77,&Item{name:"Tea".into(),kind:"Tracked".into(),..Item::default()},&[])?;
    s.adjust(77,&key,3,"Count")?;
    assert!(s.inbox(78).is_err());
    let event=s.inbox(77)?.events.remove(0);
    assert!(!event.read);
    s.alert(77,Action::ReadAll)?;
    drop(s);
    let s=store.unlock(owner)?;
    assert!(s.inbox(77)?.events[0].read);
    s.alert(77,Action::Dismiss(event.id))?;
    assert!(s.inbox(77)?.events.is_empty());
    Ok(())
}
