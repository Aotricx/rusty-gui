use super::*;
#[test]
fn search_opens_a_matching_topic_and_can_recover_from_an_empty_result() {
    let (mut host, _) = start("help", Theme::default_light(), true);
    press(&mut host, "Search help");
    host.type_text("share photo");
    settle(&mut host);
    press(&mut host, "Send a picture");
    assert!(there(&mut host, "Open support"));
    press(&mut host, "Search help");
    host.type_text("xyz");
    settle(&mut host);
    assert!(there(&mut host, "No matching topics"));
    press(&mut host, "Clear search");
    press(&mut host, "Send a picture");
    press(&mut host, "Open support");
    assert!(there(&mut host, "New request"));
}
