use super::*;
use crate::ui::theme::body_font;
use bevy::ecs::system::RunSystemOnce;
use bevy::text::{
    ComputedTextBlock, FontCx, LayoutCx, LetterSpacing, LineHeight, TextBounds, TextPipeline,
    TextPlugin,
};

/// The parts of a text that would be shown as an empty box.
fn missing(app: &mut App, text: &'static str) -> Vec<&'static str> {
    let find_missing = move |fonts: Res<Assets<Font>>,
                             mut pipeline: ResMut<TextPipeline>,
                             mut font_cx: ResMut<FontCx>,
                             mut layout_cx: ResMut<LayoutCx>| {
        let mut block = ComputedTextBlock::default();
        let font = body_font(16.0);
        let span = (
            Entity::PLACEHOLDER,
            0,
            text,
            &font,
            Color::WHITE,
            LineHeight::default(),
            LetterSpacing::default(),
        );
        pipeline
            .update_buffer(
                &fonts,
                std::iter::once(span),
                LineBreak::NoWrap,
                Justify::Left,
                TextBounds::UNBOUNDED,
                1.0,
                &mut block,
                &mut font_cx,
                &mut layout_cx,
                Vec2::ONE,
                16.0,
            )
            .unwrap();
        let mut missing = vec![];
        let mut seen = 0;
        for line in block.buffer().lines() {
            for run in line.runs() {
                for cluster in run.clusters() {
                    let part = &text[cluster.text_range()];
                    seen += part.len();
                    // Glyph 0 is the box that fonts have for everything else.
                    if cluster.glyphs().any(|glyph| glyph.id == 0) {
                        missing.push(part);
                    }
                }
            }
        }
        assert_eq!(seen, text.len(), "not all of {text:?} was laid out");
        missing
    };
    app.world_mut().run_system_once(find_missing).unwrap()
}

fn app(has_our_font: bool) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), TextPlugin));
    if has_our_font {
        app.add_plugins(font_plugin);
    }
    app.update();
    app
}

#[test]
fn names_with_accents_can_be_shown() {
    let mut app = app(true);
    let names = [
        "Émile Lefèvre",
        "Françoise Œuvray",
        "José Núñez",
        "João Conceição",
        "Jürgen Weiß",
        "Søren Ångström",
        "Łukasz Żółć",
        "Dvořák Šimůnek",
        "Győző Szőke",
        "İbrahim Yıldız Ağaoğlu",
        "Ștefan Țepeș",
        "Ελένη Παπαδοπούλου",
        "Юлия Щербакова",
        // The same letter as in the first name, but as an E and an accent.
        "E\u{301}mile",
    ];
    for name in names {
        assert_eq!(missing(&mut app, name), Vec::<&str>::new(), "in {name}");
    }
}

#[test]
fn the_default_font_alone_is_not_enough() {
    // Once this fails, Bevy has a better font and ours may not be needed.
    assert_eq!(missing(&mut app(false), "Émile"), ["É"]);
}
