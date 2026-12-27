use super::*;
#[test]
fn clearing_cache_needs_confirmation_and_only_affects_one_extension() {
    let (mut host, store) = wide("extensions");
    press(&mut host, "Tide clock");
    press(&mut host, "Manage storage");
    let used = || store.borrow().extension_storage.bytes("timer");
    let other = store.borrow().extension_storage.bytes("polls");
    let initial = used();
    press(&mut host, "Clear cache");
    press(&mut host, "Cancel");
    assert_eq!(initial, used());
    press(&mut host, "Clear cache");
    press(&mut host, "Clear files");
    assert!(used() > 0 && used() < initial);
    assert_eq!(other, store.borrow().extension_storage.bytes("polls"));
    press(&mut host, "Undo");
    assert_eq!(initial, used());
    press(&mut host, "Clear all data");
    press(&mut host, "Clear files");
    assert_eq!(used(), 0);
    assert!(store.borrow().extension_storage.log("timer").is_empty());
    assert!(!there(&mut host, "Clear cache"));
    press(&mut host, "Back");
    assert!(there(&mut host, "Manage storage"));
}
