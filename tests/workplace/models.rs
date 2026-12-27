use super::*;

#[test]
fn a_person_can_name_the_default_model_for_new_threads() {
    let (mut host, store) = wide("assistant");
    press(&mut host, "Model settings");
    press(&mut host, "Model name");
    host.type_text("Cedar");
    press(&mut host, "Use custom model");
    press(&mut host, "Save model");
    press(&mut host, "New thread");
    press(&mut host, "Ask the assistant");
    host.type_text("The opening date");
    press(&mut host, "Send message");
    assert!(
        matches!(&store.borrow().threads[0].turns[0],app::data::Turn::Me{model,..} if *model=="Cedar")
    );
}

#[test]
fn a_missing_custom_name_cannot_replace_the_default() {
    let (mut host, _) = start("models", Theme::default_light(), true);
    press(&mut host, "Use custom model");
    press(&mut host, "Save model");
    assert!(there(&mut host, "Enter a model name."));
    assert!(host.audit().is_empty(), "{:?}", host.audit());
}
