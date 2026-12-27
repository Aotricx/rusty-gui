//! Conversation controls shared by the gallery and the standalone example.
use rusty_gui::prelude::*;

#[allow(clippy::type_complexity)]
pub const SAMPLES: &[(&str, fn() -> Box<dyn Widget>)] = &[("message-bubble", bubbles)];

fn bubbles() -> Box<dyn Widget> {
    let inbound =
        |text| MessageBubble::new(BubbleSide::Incoming, Text::new(text)).with_width_cap(0.8);
    Box::new(
        Column::new()
            .push(
                inbound("I’ve marked the quiet paths on the map.")
                    .with_header(Text::new("Ada Lovelace").weight(FontWeight::SemiBold))
                    .with_group(BubbleGroup::First),
            )
            .push(inbound("Shall we meet at the east gate?").with_group(BubbleGroup::Last))
            .push(
                MessageBubble::new(
                    BubbleSide::Outgoing,
                    Text::new("Yes, see you there at ten."),
                )
                .with_width_cap(0.8)
                .with_footer(Text::new("Read at 9:41").with_scale(0.9)),
            ),
    )
}
