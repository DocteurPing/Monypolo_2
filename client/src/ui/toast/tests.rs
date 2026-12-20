use super::*;
use crate::test_client::Client;

fn show(client: &mut Client, text: &str, seconds: f32) {
    let text = text.to_owned();
    let spawn = move |mut commands: Commands, mut count: ResMut<ToastCount>| {
        let kind = ToastKind::Info;
        spawn_toast(&mut commands, text.clone(), kind, seconds, &mut count);
    };
    let world = client.app.world_mut();
    let spawn = world.register_system(spawn);
    world.run_system(spawn).unwrap();
    client.wait(0.1);
}

/// The messages on screen, from top to bottom.
fn shown(client: &mut Client) -> Vec<String> {
    let world = client.app.world_mut();
    let mut toasts = world.query_filtered::<(&Node, &Children), With<Toast>>();
    let mut toasts: Vec<_> = toasts
        .iter(world)
        .map(|(node, children)| {
            let Val::Px(top) = node.top else {
                panic!("not in pixels");
            };
            let text = world.get::<Text>(children[0]).unwrap();
            (top as i32, text.0.clone())
        })
        .collect();
    toasts.sort();
    let tops: std::collections::BTreeSet<_> = toasts.iter().map(|(top, _)| top).collect();
    assert_eq!(tops.len(), toasts.len(), "they cover each other");
    toasts.into_iter().map(|(_, text)| text).collect()
}

#[test]
fn messages_stack_up_and_move_up_when_one_is_gone() {
    let mut client = Client::new();
    show(&mut client, "short", 1.0);
    show(&mut client, "long", 5.0);
    show(&mut client, "also long", 5.0);
    assert_eq!(shown(&mut client), ["short", "long", "also long"]);
    client.wait(1.0);
    assert_eq!(shown(&mut client), ["long", "also long"]);
    client.wait(5.0);
    assert!(shown(&mut client).is_empty());
}

#[test]
fn the_oldest_messages_make_room_for_new_ones() {
    let mut client = Client::new();
    let texts: Vec<_> = (0..MAX_TOASTS + 2).map(|i| i.to_string()).collect();
    for text in &texts {
        show(&mut client, text, 60.0);
    }
    assert_eq!(shown(&mut client), texts[2..]);
}
