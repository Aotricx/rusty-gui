//! The made-up team, and what lies in the app when it opens: a small group that prepares an
//! exhibition about the sea.
use super::data::*;
use rusty_gui::{Frequency, RepeatRule};

fn said(id: &mut u64, from: usize, at: At, text: &str) -> Said {
    *id += 1;
    Said {
        id: *id,
        from,
        at,
        text: text.into(),
        edited: false,
        reply_to: None,
        reactions: vec![],
        files: vec![],
        delivery: Delivery::Sent,
    }
}
fn person(name: &'static str, role: &'static str, mail: &'static str, now: Presence) -> Person {
    Person {
        name,
        role,
        mail,
        presence: now,
        photo: None,
    }
}

/// How many messages the long chat has before the ones written by hand.
pub const LONG: usize = 4_000;

/// Years of short messages. The same every time.
fn long_history(id: &mut u64) -> Vec<Said> {
    const WORDS: [&str; 14] = [
        "Morning! The doors are open.",
        "The frames for room two arrived, all twelve of them.",
        "Can somebody check the humidity in the store? It was at 58 this morning.",
        "Done, back at 51.",
        "I moved the meeting to the afternoon, the school group stays longer.",
        "Here is what we agreed on:\n\n- the map goes left of the door\n- benches stay\n- no glass \
         in front of the ship model",
        "Sounds good.",
        "The printer wants the texts by Friday. Two are missing, both about the tides.",
        "I can write them tonight.",
        "Thank you!",
        "Who has the key for the workshop?",
        "It hangs behind the desk again.",
        "The new label paper is `120 g`, please do not take the thin one.",
        "Good night everybody, see you tomorrow.",
    ];
    let mut all = Vec::with_capacity(LONG);
    let mut time = at(-(LONG as i64) / 9, 8, 30);
    for i in 0..LONG {
        // Mixes the order without a random number.
        let k = (i * 5 + i / 14 + i / 37) % WORDS.len();
        let from = [1, 2, 0, 3, 1, 4, 0, 5, 6][(i * 7 + i / 5) % 9];
        time = if i % 9 == 0 {
            At((time.day() + 1) * 24 * 60 + 8 * 60 + 30 + (i % 7) as i64)
        } else {
            At(time.0 + 2 + (k as i64 * 13) % 80)
        };
        all.push(said(id, from, time.min(at(-1, 9, 0)), WORDS[k]));
    }
    all
}

fn chats() -> Vec<Chat> {
    let mut id = 1;
    let chat = |key, title: &str, topic, people: &[usize], said| Chat {
        id: key,
        title: title.into(),
        topic,
        people: people.to_vec(),
        group: people.len() > 2,
        said,
        unread: 0,
        muted: false,
        pinned: false,
    };
    let mut long = long_history(&mut id);
    let i = &mut id;
    let mut plan = said(
        i,
        1,
        at(-1, 16, 40),
        "The new plan for the lights is in the files. What changed:\n\n- **Room 3** gets six lamps \
         instead of four\n- the ship model is lit from below\n- everything dims at `6 PM`",
    );
    plan.files = vec![Attached::new("Lighting plan.pdf", 1_840_000)];
    plan.reactions = vec![("👍".into(), vec![2, 3, 5]), ("🎉".into(), vec![4])];
    let plan_id = plan.id;
    let mut answer = said(
        i,
        ME,
        at(-1, 16, 52),
        "Six is right. I walked through the room at noon and the far wall was too dark to read.",
    );
    answer.reply_to = Some(plan_id);
    long.push(plan);
    long.push(answer);
    long.push(said(
        i,
        3,
        at(0, 9, 12),
        "I measured again: with six lamps we use 40 watts more. That fits.",
    ));
    long.push(said(
        i,
        3,
        at(0, 9, 13),
        "The cable is long enough too, if it goes along the window.",
    ));
    let mut ask = said(
        i,
        4,
        at(0, 9, 48),
        "@Ada can you bring the plan to the review at 11? I would like to look at the ship model \
         first.",
    );
    ask.reply_to = Some(plan_id);
    ask.reactions = vec![("👀".into(), vec![1])];
    long.push(ask);
    long.push(said(
        i,
        1,
        at(0, 10, 2),
        "And the wall texts are at https://example.com/texts, two are still open.",
    ));
    let mut photo = said(i, 5, at(0, 10, 17), "The model from this morning:");
    photo.files = vec![Attached::new("Ship model.png", 2_310_000)];
    long.push(photo);
    let mut exhibition = chat(
        "exhibition",
        "Exhibition",
        "The sea in twelve rooms, opening on 26 June",
        &[0, 1, 2, 3, 4, 5, 6],
        long,
    );
    exhibition.unread = 3;
    exhibition.pinned = true;

    let grace = vec![
        said(
            i,
            1,
            at(-1, 11, 5),
            "Did you see the letter from the harbour office?",
        ),
        said(
            i,
            ME,
            at(-1, 11, 9),
            "Yes, they lend us the bell! I put it on the list.",
        ),
        said(
            i,
            1,
            at(0, 9, 55),
            "Lovely. It weighs 90 kilos, so we need two people and the cart.",
        ),
        said(i, 1, at(0, 10, 11), "Lunch at half past twelve?"),
    ];
    let mut grace = chat("grace", "Grace Hopper", "Curator", &[0, 1], grace);
    grace.unread = 2;
    let workshop = vec![
        said(i, 5, at(-2, 14, 20), "The saw is repaired."),
        said(
            i,
            6,
            at(-1, 15, 1),
            "Then the shelves are done by tomorrow evening.",
        ),
        said(
            i,
            5,
            at(0, 8, 41),
            "They stand already. Come and have a look.",
        ),
    ];
    let mut workshop = chat(
        "workshop",
        "Workshop",
        "Wood, paint and tools",
        &[0, 2, 5, 6],
        workshop,
    );
    workshop.unread = 1;
    workshop.muted = true;
    let katherine = vec![
        said(
            i,
            3,
            at(-1, 17, 30),
            "The numbers for the budget are right now.",
        ),
        said(i, ME, at(-1, 17, 34), "Thank you for checking twice."),
    ];
    let lights = vec![
        said(
            i,
            7,
            at(-3, 10, 0),
            "We can deliver on Thursday between nine and noon.",
        ),
        said(i, 4, at(-3, 10, 26), "Thursday is good, the hall is free."),
    ];
    let margaret = vec![
        said(
            i,
            4,
            at(-4, 13, 15),
            "I wrote down what has to happen on the last evening.",
        ),
        said(i, ME, at(-4, 13, 40), "Perfect, I will add the names."),
    ];
    let notes = vec![said(
        i,
        ME,
        at(-6, 9, 0),
        "Ask the school about the drawings of the whales.",
    )];
    vec![
        exhibition,
        grace,
        workshop,
        chat(
            "katherine",
            "Katherine Johnson",
            "Budget",
            &[0, 3],
            katherine,
        ),
        chat(
            "lights",
            "Lamps and delivery",
            "With the lighting shop",
            &[0, 4, 7],
            lights,
        ),
        chat(
            "margaret",
            "Margaret Hamilton",
            "Producer",
            &[0, 4],
            margaret,
        ),
        chat("self", "Notes to myself", "Only you see this", &[0], notes),
    ]
}

const OFFER: &str = "<p>Dear Ada,</p><p>thank you for the visit. As promised, here is our offer \
    for the lamps in rooms <b>3, 7 and 12</b>.</p><table><tr><th>Lamp</th><th>Pieces</th><th>Price\
    </th></tr><tr><td>Track light, warm white</td><td>14</td><td>1,120.00</td></tr><tr><td>Floor \
    light for the ship model</td><td>2</td><td>310.00</td></tr></table><p>So room 3 looks at \
    night:</p><img src=\"https://pictures.example.com/room-3-with-lamps.png\" alt=\"Room 3 at night \
    with the new lamps\"><p>We can deliver on \
    Thursday between 9:00 and 12:00. The offer is valid until 30 June.</p><p>Kind regards<br>\
    Radia Perlman</p>";

fn mails() -> (Vec<Mail>, Vec<Mail>) {
    let ada = "ada@example.com";
    let mail = |id, thread, folder, from: (&str, &str), subject: &str, body: &str, at| Mail {
        id,
        thread,
        answers: None,
        folder,
        from: (from.0.into(), from.1.into()),
        to: vec![ada.into()],
        cc: vec![],
        subject: subject.into(),
        body: body.into(),
        html: None,
        quote: None,
        at,
        unread: false,
        flagged: false,
        replied: false,
        files: vec![],
        invites: None,
    };
    let radia = ("Radia Perlman", "radia@example.com");
    let grace = ("Grace Hopper", "grace@example.com");
    let me = ("Ada Lovelace", ada);
    let mut all = vec![
        Mail {
            unread: true,
            html: Some(OFFER),
            files: vec![Attached::new("Offer 2041.pdf", 212_000)],
            ..mail(
                1,
                1,
                "inbox",
                radia,
                "Offer for the lamps",
                "Dear Ada, thank you for the visit. As promised, here is our offer for the lamps \
                 in rooms 3, 7 and 12.",
                at(0, 9, 31),
            )
        },
        Mail {
            to: vec!["radia@example.com".into()],
            ..mail(
                2,
                1,
                "sent",
                me,
                "Offer for the lamps",
                "Dear Radia,\n\ncould you send us an offer for sixteen lamps? The plan is \
                 attached.\n\nKind regards\nAda",
                at(-2, 15, 10),
            )
        },
        Mail {
            unread: true,
            flagged: true,
            quote: Some("When can the bell be collected? We have a cart with a lift."),
            ..mail(
                3,
                2,
                "inbox",
                ("Harbour office", "office@harbour.example.com"),
                "The bell is ready",
                "Good morning,\n\nthe bell is cleaned and stands at **gate 4**. Please bring:\n\n\
                 - the signed loan agreement\n- two people\n- straps, we have none left\n\nWe are \
                 here until 4 PM.",
                at(0, 8, 47),
            )
        },
        Mail {
            unread: true,
            invites: Some(203),
            ..mail(
                4,
                3,
                "inbox",
                ("Margaret Hamilton", "margaret@example.com"),
                "Invitation: Walk through all rooms",
                "Let us walk through all twelve rooms once with everything switched on. Bring \
                 something to write.",
                at(-1, 17, 58),
            )
        },
        Mail {
            replied: true,
            cc: vec!["katherine@example.com".into()],
            ..mail(
                5,
                4,
                "inbox",
                grace,
                "Wall texts, second round",
                "I changed the texts for rooms 2 to 6. The one about the tides is shorter now and \
                 says what a person can *see*, not only what happens.\n\nCould you read them until \
                 tomorrow?",
                at(-1, 11, 20),
            )
        },
        mail(
            6,
            4,
            "sent",
            me,
            "Wall texts, second round",
            "Read them all. Room 4 is wonderful. In room 6 I would leave out the second sentence.",
            at(-1, 14, 2),
        ),
        Mail {
            cc: vec!["grace@example.com".into()],
            ..mail(
                14,
                4,
                "inbox",
                ("Katherine Johnson", "katherine@example.com"),
                "Wall texts, second round",
                "The numbers in room 3 are checked: the tide rises **four metres**, not five. \
                 Everything else is right.",
                at(-1, 15, 45),
            )
        },
        mail(
            15,
            4,
            "inbox",
            grace,
            "Wall texts, second round",
            "Both are changed. The sentence in room 6 is gone, and the tide has its four metres. \
             The texts go to the print shop tonight.",
            at(-1, 17, 10),
        ),
        Mail {
            files: vec![
                Attached::new("Whale 1.png", 1_100_000),
                Attached::new("Whale 2.png", 980_000),
                Attached::new("Names.txt", 1_200),
            ],
            ..mail(
                7,
                5,
                "inbox",
                ("Frances Allen", "frances@school.example.com"),
                "Drawings of the whales",
                "The children finished their drawings! I attached the first two. All 24 fit on one \
                 long wall if you hang them in two rows.",
                at(-2, 12, 40),
            )
        },
        Mail {
            files: vec![Attached::new("Boards, full size.pdf", 48_000_000)],
            ..mail(
                8,
                6,
                "inbox",
                ("Print shop", "orders@print.example.com"),
                "Your order 5583 is on its way",
                "Twelve boards, matt, 60 by 90 centimetres. They arrive on Friday before noon.",
                at(-2, 9, 5),
            )
        },
        mail(
            9,
            7,
            "inbox",
            ("Katherine Johnson", "katherine@example.com"),
            "Budget after the change",
            "With the two extra lamps we are at 18,240 of 20,000. There is room for the bell, but \
             not for a second one.",
            at(-3, 16, 30),
        ),
        mail(
            10,
            8,
            "inbox",
            ("Town news", "culture@news.example.com"),
            "Two questions about the opening",
            "We would like to announce the opening on 26 June. Is the evening open for everybody? \
             And may we print the picture of the ship?",
            at(-4, 10, 12),
        ),
        Mail {
            to: vec!["culture@news.example.com".into()],
            ..mail(
                11,
                11,
                "drafts",
                me,
                "Two questions about the opening",
                "Thank you for asking! The evening is open for everybody, and",
                at(0, 9, 2),
            )
        },
        mail(
            12,
            12,
            "suppliers",
            ("Glass and frames", "hello@frames.example.com"),
            "Frames in stock again",
            "The narrow oak frames are back, in all sizes.",
            at(-9, 9, 40),
        ),
        mail(
            13,
            13,
            "junk",
            ("Prize office", "win@prizes.example.com"),
            "You won a boat",
            "Only today. Answer quickly.",
            at(-1, 3, 12),
        ),
    ];
    // Enough older ones for a list worth scrolling.
    let older = [
        (grace, "Notes from the round table"),
        (("Print shop", "orders@print.example.com"), "Invoice 5410"),
        (
            ("Edsger Dijkstra", "edsger@example.com"),
            "A shorter way through room 9",
        ),
        (
            ("Barbara Liskov", "barbara@example.com"),
            "Benches: which ones can stand in",
        ),
        (
            ("Harbour office", "office@harbour.example.com"),
            "Opening hours in summer",
        ),
        (("Ken Thompson", "ken@example.com"), "Sound for the storm"),
    ];
    let mut server = Vec::new();
    for i in 0..96 {
        let (from, subject) = older[(i * 5) % older.len()];
        let when = at(
            -5 - (i as i64) * 2,
            8 + (i as i64 * 3) % 9,
            (i as i64 * 17) % 60,
        );
        let body = "Short and only for the record. The longer version is in the notes of the week, \
                    and nothing has to be done now.";
        let id = 1_000 + i as u64;
        let folder = if i % 4 == 3 { "archive" } else { "inbox" };
        if i < 60 {
            all.push(mail(id, id, folder, from, subject, body, when));
        } else {
            let mut item = mail(id, id, "inbox", from, subject, body, when);
            if i == 60 {
                item.subject = "The old seating chart".into();
                item.body = "The archive has the last plan of the hall.".into();
                item.html = Some(
                    r#"<p>The archive has the last plan of the hall.</p><img src="https://pictures.example.com/old-plan.png" alt="Seating chart">"#,
                );
            }
            server.push(item);
        }
    }
    (all, server)
}

/// Comes when somebody looks for new mail.
fn waiting_mail(like: Mail) -> Mail {
    Mail {
        id: 90,
        thread: 90,
        subject: "The cart is on its way".into(),
        body: "Dear Ada,\n\nour cart with the lift leaves at two. Please keep the ramp at the \
               side entrance free until three.\n\nKind regards\nHarbour office"
            .into(),
        at: now(),
        unread: true,
        flagged: false,
        quote: None,
        files: vec![],
        invites: None,
        ..like
    }
}

fn folders() -> Vec<Folder> {
    use FolderKind::*;
    let folder = |id, name: &str, parent, kind| Folder {
        id,
        name: name.into(),
        parent,
        kind,
    };
    vec![
        folder("inbox", "Inbox", None, Inbox),
        folder("drafts", "Drafts", None, Drafts),
        folder("sent", "Sent", None, Sent),
        folder("archive", "Archive", None, Archive),
        folder("junk", "Junk", None, Junk),
        folder("trash", "Trash", None, Trash),
        folder("sea", "Exhibition", None, Own),
        folder("suppliers", "Suppliers", Some("sea"), Own),
        folder("press", "Press", Some("sea"), Own),
        folder("private", "Private", None, Own),
    ]
}

const CHECKLIST: &str = "# Opening checklist

Everything that has to be done before **26 June**. Whoever finishes something ticks it here.

## This week

- [x] Hang the frames in room 2
- [x] Measure the lights in room 3
- [ ] Collect the bell at gate 4
- [ ] Read the last two wall texts

## Next week

1. Walk through all rooms with everything switched on
2. Test the sound of the storm
3. Print the small map for visitors

> The hall is free from Thursday at noon. Before that the school uses it.

| Room | Theme | Who |
| --- | --- | --- |
| 3 | The harbour at night | Grace |
| 7 | [Tides](https://example.com/notes/302) | Katherine |
| 12 | The ship model | Margaret |

Questions go to [Grace](https://example.com/people/grace).
";
const STORM: &str = "# Sound for the storm

The recording lasts four minutes and starts again without a gap.

- quiet wind, then rain
- thunder only **once**, children are in the room
- the speaker stands behind the sail

```
room 9: 45 dB while people talk
room 9: 55 dB at the loudest moment
```
";
const TIDES: &str = "# Tides, the text for room 7

Twice a day the sea comes and goes. Stand at the window: the line on the posts shows how high it \
was this morning.

*The moon pulls the water towards it, and the earth turns below.*

![Room 7](https://example.com/files/422)

It hangs before Thursday, see the [opening checklist](https://example.com/notes/301).
";

fn notes() -> Vec<Note> {
    let note = |id, folder, source: &str, changed, by, shared: &[usize]| Note {
        id,
        folder,
        title: source
            .lines()
            .next()
            .unwrap_or_default()
            .trim_start_matches("# ")
            .into(),
        source: source.into(),
        changed,
        by,
        shared: shared.to_vec(),
        versions: vec![],
    };
    let mut checklist = note(301, "Exhibition", CHECKLIST, at(0, 9, 20), 4, &[1, 3, 4]);
    checklist.versions = vec![
        (
            at(-2, 10, 0),
            4,
            CHECKLIST
                .replace("- [x] Measure", "- [ ] Measure")
                .replace("- [ ] Collect the bell at gate 4\n", ""),
        ),
        (
            at(-1, 15, 30),
            1,
            CHECKLIST.replace("- [x] Measure", "- [ ] Measure"),
        ),
    ];
    vec![
        checklist,
        note(302, "Exhibition", TIDES, at(-1, 14, 40), 1, &[1]),
        note(303, "Exhibition", STORM, at(-3, 11, 0), ME, &[]),
        note(
            304,
            "Meetings",
            "# Round table, 15 June\n\n- The hall is free from Thursday\n- Grace collects the \
             bell\n- Two wall texts are open\n",
            at(-2, 12, 0),
            ME,
            &[1, 2, 3, 4],
        ),
        note(
            305,
            "Private",
            "# Books to read\n\n1. A history of maps\n2. The tide tables of 1890\n",
            at(-12, 20, 10),
            ME,
            &[],
        ),
    ]
}

const PRICES: &[&[&str]] = &[
    &[
        "Item", "Room", "Pieces", "Each", "Total", "Ordered", "Arrives",
    ],
    &[
        "Track light",
        "3",
        "6",
        "80.00",
        "480.00",
        "15 June",
        "18 June",
    ],
    &[
        "Track light",
        "7",
        "4",
        "80.00",
        "320.00",
        "15 June",
        "18 June",
    ],
    &[
        "Track light",
        "12",
        "4",
        "80.00",
        "320.00",
        "15 June",
        "18 June",
    ],
    &[
        "Floor light",
        "12",
        "2",
        "155.00",
        "310.00",
        "15 June",
        "18 June",
    ],
    &[
        "Board, matt",
        "1–12",
        "12",
        "64.00",
        "768.00",
        "12 June",
        "19 June",
    ],
    &[
        "Oak frame",
        "2",
        "12",
        "38.50",
        "462.00",
        "2 June",
        "9 June",
    ],
    &[
        "Label paper",
        "all",
        "4",
        "12.90",
        "51.60",
        "2 June",
        "4 June",
    ],
    &["Bench", "5", "3", "210.00", "630.00", "28 May", "11 June"],
];

fn files() -> Vec<Entry> {
    let entry = |id, parent, name: &str, what, bytes, changed, by| Entry {
        id,
        parent,
        name: name.into(),
        what,
        bytes,
        changed,
        by,
    };
    use Stored::*;
    vec![
        entry(401, None, "Exhibition", Folder, 0, at(0, 9, 0), 1),
        entry(402, None, "Press", Folder, 0, at(-4, 9, 0), 4),
        entry(403, None, "Templates", Folder, 0, at(-40, 9, 0), ME),
        entry(
            404,
            None,
            "Prices.csv",
            Sheet(PRICES),
            4_100,
            at(-1, 13, 0),
            3,
        ),
        entry(405, None, "Lagoon guide.pdf", Pdf, 48_000, at(-3, 10, 0), 1),
        entry(
            406,
            None,
            "House rules.md",
            Words(RULES.into()),
            900,
            at(-90, 9, 0),
            2,
        ),
        entry(411, Some(401), "Rooms", Folder, 0, at(-1, 9, 0), 1),
        entry(
            412,
            Some(401),
            "Lighting plan.pdf",
            Pdf,
            48_000,
            at(-1, 16, 38),
            1,
        ),
        entry(
            413,
            Some(401),
            "Ship model.png",
            Picture(0),
            2_310_000,
            at(0, 10, 16),
            5,
        ),
        entry(
            414,
            Some(401),
            "Loan agreement.docx",
            Other,
            88_000,
            at(-6, 9, 0),
            4,
        ),
        entry(
            421,
            Some(411),
            "Room 3.png",
            Picture(1),
            1_400_000,
            at(-2, 9, 0),
            1,
        ),
        entry(
            422,
            Some(411),
            "Room 7.png",
            Picture(2),
            1_650_000,
            at(-2, 9, 5),
            1,
        ),
        entry(
            431,
            Some(402),
            "Announcement.md",
            Words(NEWS.into()),
            1_300,
            at(-4, 9, 0),
            4,
        ),
        entry(
            432,
            Some(402),
            "Ship at dawn.png",
            Picture(3),
            2_900_000,
            at(-8, 9, 0),
            5,
        ),
        entry(
            441,
            Some(403),
            "Letter.md",
            Words("Dear …,\n\n\n\nKind regards\n".into()),
            120,
            at(-40, 9, 0),
            ME,
        ),
    ]
}
const RULES: &str = "# House rules\n\n- The last one turns off the lights\n- Food stays in the \
    kitchen\n- Doors to the store stay closed, for the paper\n";
const NEWS: &str = "# The sea in twelve rooms\n\nFrom **26 June** the old customs house shows how \
    people lived with the sea: maps, a bell from the harbour, and a ship model as long as a \
    car.\n\nThe opening evening is free for everybody.\n";

fn events() -> Vec<Appointment> {
    let event = |id, title: &str, from, to, calendar, place: &str, people: &[usize]| Appointment {
        id,
        title: title.into(),
        from,
        to,
        all_day: false,
        calendar,
        place: place.into(),
        people: people.to_vec(),
        note: String::new(),
        online: false,
        repeats: RepeatRule::default(),
        answer: Answer::Yes,
        reminder: Some(15),
    };
    let all_day = |id, title: &str, day, days, calendar| Appointment {
        all_day: true,
        reminder: None,
        ..event(
            id,
            title,
            at(day, 0, 0),
            at(day + days, 0, 0),
            calendar,
            "",
            &[],
        )
    };
    vec![
        Appointment {
            repeats: RepeatRule {
                frequency: Frequency::Weekly,
                days: [true, true, true, true, true, false, false],
                ..Default::default()
            },
            ..event(
                201,
                "Morning round",
                at(-30, 9, 0),
                at(-30, 9, 15),
                0,
                "Kitchen",
                &[1, 2, 3],
            )
        },
        Appointment {
            note: "The plan changed yesterday. We look at the ship model first.".into(),
            online: true,
            ..event(
                202,
                "Lighting review",
                at(0, 11, 0),
                at(0, 12, 0),
                0,
                "Room 3",
                &[1, 3, 4],
            )
        },
        Appointment {
            answer: Answer::None,
            note: "Once through all twelve rooms with everything switched on.".into(),
            ..event(
                203,
                "Walk through all rooms",
                at(1, 14, 0),
                at(1, 16, 0),
                0,
                "Entrance",
                &[1, 2, 3, 4, 5],
            )
        },
        event(
            204,
            "Lunch with Grace",
            at(0, 12, 30),
            at(0, 13, 15),
            1,
            "Harbour café",
            &[1],
        ),
        Appointment {
            online: true,
            ..event(
                205,
                "Call with the lighting shop",
                at(0, 15, 0),
                at(0, 15, 30),
                0,
                "",
                &[4, 7],
            )
        },
        event(
            206,
            "Wall texts",
            at(0, 15, 15),
            at(0, 16, 30),
            0,
            "Library",
            &[1],
        ),
        event(
            207,
            "Collect the bell",
            at(-1, 13, 0),
            at(-1, 15, 0),
            0,
            "Harbour, gate 4",
            &[1, 5],
        ),
        event(
            208,
            "Delivery of the lamps",
            at(1, 9, 0),
            at(1, 12, 0),
            0,
            "Hall",
            &[4],
        ),
        event(209, "Budget", at(1, 11, 0), at(1, 12, 0), 0, "Office", &[3]),
        event(
            210,
            "Test the storm",
            at(2, 10, 0),
            at(2, 11, 30),
            0,
            "Room 9",
            &[9],
        ),
        event(
            211,
            "School group",
            at(-2, 10, 0),
            at(-2, 12, 0),
            2,
            "Hall",
            &[8],
        ),
        event(212, "Swimming", at(-1, 18, 30), at(-1, 20, 0), 1, "", &[]),
        event(213, "Swimming", at(1, 18, 30), at(1, 20, 0), 1, "", &[]),
        event(
            214,
            "Opening evening",
            at(9, 18, 0),
            at(9, 22, 0),
            0,
            "All rooms",
            &[1, 2, 3, 4, 5, 6],
        ),
        event(
            215,
            "Print deadline",
            at(2, 16, 0),
            at(2, 16, 30),
            0,
            "",
            &[1],
        ),
        Appointment {
            repeats: RepeatRule {
                frequency: Frequency::Weekly,
                ..Default::default()
            },
            ..event(
                216,
                "Round table",
                at(-30 + 28, 13, 0),
                at(-30 + 28, 14, 0),
                0,
                "Library",
                &[1, 2, 3, 4],
            )
        },
        all_day(220, "School uses the hall", -2, 3, 2),
        all_day(221, "Frances visits", 2, 1, 2),
        all_day(222, "Summer holidays", 14, 10, 2),
    ]
}

fn threads() -> Vec<Thread> {
    let thread = |id, title: &str, at, turns| Thread {
        id,
        title: title.into(),
        at,
        turns,
        coming: vec![],
        draft: String::new(),
        model: MODELS[1].0.into(),
    };
    let me = |text: &str| Turn::Me {
        text: text.into(),
        files: vec![],
        model: MODELS[1].0.into(),
    };
    vec![
        thread(
            501,
            "What is open before the opening",
            at(0, 9, 58),
            vec![
                me("What is still open before the opening? Look at the notes and my mail."),
                Turn::Thought(
                    "The checklist has two open points for this week. The harbour office wrote this \
                     morning, so the bell can be collected."
                        .into(),
                    4,
                ),
                Turn::Tool {
                    name: "Read a note",
                    about: "Opening checklist".into(),
                    output: "4 points this week, 2 done".into(),
                    done: true,
                },
                Turn::Tool {
                    name: "Search the mail",
                    about: "bell, lamps".into(),
                    output: "The bell is ready (Harbour office)\nOffer for the lamps (Radia Perlman)".into(),
                    done: true,
                },
                Turn::Reply(
                    "Two things are open this week:\n\n1. **The bell** stands at gate 4 since this \
                     morning. Two people and straps are needed, before 4 PM.\n2. **Two wall texts** \
                     wait for you, rooms 6 and 7.\n\nThe lamps are not ordered yet. The offer came at \
                     9:31 and fits the budget. I can accept it for you."
                        .into(),
                    false,
                ),
                Turn::Ask {
                    title: "Accept the offer?".into(),
                    about: "Answers Radia Perlman: “We accept offer 2041 for 1,430.00. Please deliver \
                            on Thursday at 9:00.”"
                        .into(),
                    verdict: Verdict::Waiting,
                    mail: Box::new(Draft {
                        answers: Some(1),
                        to: vec!["radia@example.com".into()],
                        subject: "Re: Offer for the lamps".into(),
                        body: "We accept offer 2041 for 1,430.00. Please deliver on Thursday at \
                               9:00."
                            .into(),
                        ..Draft::default()
                    }),
                },
            ],
        ),
        thread(
            502,
            "A shorter text about the tides",
            at(-1, 13, 10),
            vec![
                me("Make this shorter: Twice a day the level of the sea rises and falls."),
                Turn::Reply("Twice a day the sea comes and goes.".into(), false),
            ],
        ),
        thread(
            503,
            "Names for the evening",
            at(-5, 18, 45),
            vec![
                me("Three names for the opening evening, please."),
                Turn::Reply(
                    "- High water\n- First light\n- The long night of the sea".into(),
                    false,
                ),
            ],
        ),
        thread(
            504,
            "How loud the storm may be",
            at(-6, 15, 20),
            vec![
                Turn::Me {
                    text: "How should the storm in room 9 sound? Show me the code for it, too.".into(),
                    files: vec![Attached::new("Storm, 90 seconds.wav", 8_600_000)],
                    model: MODELS[2].0.into(),
                },
                Turn::Reply(LONG_ANSWER.into(), false),
            ],
        ),
    ]
}

/// The app as it opens.
pub fn sample() -> Data {
    use Presence::*;
    let mut data = Data::empty();
    data.people = vec![
        person("Ada Lovelace", "Project lead", "ada@example.com", Here),
        person("Grace Hopper", "Curator", "grace@example.com", Here),
        person("Alan Turing", "Research", "alan@example.com", Away),
        person("Katherine Johnson", "Budget", "katherine@example.com", Here),
        person(
            "Margaret Hamilton",
            "Producer",
            "margaret@example.com",
            Busy,
        ),
        person("Ken Thompson", "Workshop", "ken@example.com", Here),
        person("Edsger Dijkstra", "Visitors", "edsger@example.com", Offline),
        person("Radia Perlman", "Lighting shop", "radia@example.com", Away),
        person(
            "Frances Allen",
            "School",
            "frances@school.example.com",
            Offline,
        ),
        person("Barbara Liskov", "Sound", "barbara@example.com", Here),
    ];
    data.helpers = super::participants::sample();
    data.tool_access = super::tool_access::sample();
    data.usage = super::usage::sample();
    data.console = super::console::sample();
    data.monitoring = super::monitoring::sample();
    data.support = super::support::sample();
    data.autopilot = super::autopilot::sample();
    data.providers = super::providers::sample();
    data.advanced = super::advanced::sample();
    data.spelling = super::spelling::sample();
    data.updates = super::updates::sample();
    data.help = super::help::sample();
    data.extension_storage = super::extension_storage::sample();
    data.background = super::background::sample();
    data.chats = chats();
    data.folders = folders();
    (data.mails, data.older_mail) = mails();
    data.waiting_mail = Some(waiting_mail(data.mails[2].clone()));
    data.notes = notes();
    data.files = files();
    data.calendars = vec![
        Calendar {
            name: "Work",
            account: "ada@example.com",
            shown: true,
            writable: true,
        },
        Calendar {
            name: "Private",
            account: "ada@home.example.com",
            shown: true,
            writable: true,
        },
        Calendar {
            name: "School",
            account: "Shared by Frances Allen",
            shown: true,
            writable: false,
        },
    ];
    data.events = events();
    data.threads = threads();
    data.connections = vec![
        Connection {
            name: "Work account",
            account: "ada@example.com",
            gives: &["Mail", "Calendar", "Files", "Chat"],
            state: Link::Connected,
            problem: None,
        },
        Connection {
            name: "Home",
            account: "ada@home.example.com",
            gives: &["Mail", "Calendar"],
            state: Link::SignedOut,
            problem: Some("The password was changed. Sign in again to get new mail."),
        },
        Connection {
            name: "Shared drive",
            account: "files.example.com",
            gives: &["Files"],
            state: Link::Paused,
            problem: None,
        },
    ];
    super::accounts::sample(&mut data);
    super::sharing::sample(&mut data);
    super::shared::sample(&mut data);
    super::drafts::sample(&mut data);
    super::history::sample(&mut data);
    super::conflict::sample(&mut data);
    super::storage::sample(&mut data);
    super::trash::sample(&mut data);
    data.extensions = extensions();
    data
}

fn extensions() -> Vec<Extension> {
    let ext = |id, name, author, kind, about, asks, installed| Extension {
        id,
        name,
        author,
        kind,
        about,
        asks,
        version: "1.4.0",
        newer: None,
        installed,
        on: installed,
        state: super::extensions::State::Ready,
    };
    vec![
        Extension {
            newer: Some("2.1.0"),
            ..ext(
                "timer",
                "Tide clock",
                "Barbara Liskov",
                "Calendar",
                "Shows high and low water beside your day, for the harbour you choose.",
                &["Read your calendar", "Connect to tides.example.com"],
                true,
            )
        },
        Extension {
            newer: Some("Summer"),
            state: super::extensions::State::Failed,
            ..ext(
                "polls",
                "Quick polls",
                "Edsger Dijkstra",
                "Chat",
                "Ask a question in a chat and see the answers as bars.",
                &["Write in chats you choose"],
                true,
            )
        },
        ext(
            "labels",
            "Label printer",
            "Ken Thompson",
            "Files",
            "Prints labels for boxes, frames and shelves from a list.",
            &["Read files you choose", "Print"],
            false,
        ),
        ext(
            "translate",
            "Two languages",
            "Frances Allen",
            "Notes",
            "Writes a note in a second language beside the first and keeps both in step.",
            &["Read and change notes you choose"],
            false,
        ),
        ext(
            "budget",
            "Budget line",
            "Katherine Johnson",
            "Files",
            "Adds up a table of prices and warns before the limit is reached.",
            &["Read files you choose"],
            false,
        ),
        ext(
            "sound",
            "Sound level",
            "Barbara Liskov",
            "Home",
            "A small panel with how loud it is in each room.",
            &["Connect to sensors.example.com"],
            false,
        ),
        ext(
            "minutes",
            "Meeting minutes",
            "Grace Hopper",
            "Assistant",
            "Turns the points of a meeting into a note with names and dates.",
            &["Read your calendar", "Write notes", "Use the assistant"],
            false,
        ),
        ext(
            "map",
            "Floor map",
            "Alan Turing",
            "Files",
            "Draws rooms from a plan and shows where everything stands.",
            &["Read files you choose"],
            false,
        ),
    ]
}

pub fn private() -> Data {
    let mut data = sample();
    data.private = true;
    let address = "ada@home.example.com";
    data.people[ME] = person("Ada Byron", "Member", address, Presence::Here);
    data.connections.retain(|link| link.account == address);
    for link in &mut data.connections {
        link.state = Link::Connected;
        link.problem = None;
    }
    data.folders.retain(|f| f.kind != FolderKind::Own);
    data.other_draft = None;
    data.waiting_mail = None;
    data.older_mail.clear();
    data.threads.clear();
    data.tool_access = Default::default();
    data.events.retain(|e| e.calendar == 1);
    let mut id = 0;
    data.chats = vec![
        Chat {
            id: "books",
            title: "Book club".into(),
            topic: "Next meeting",
            people: vec![ME, 1, 3],
            group: true,
            said: vec![
                said(
                    &mut id,
                    1,
                    at(0, 9, 15),
                    "Can we meet in the garden on Saturday?",
                ),
                said(&mut id, 3, at(0, 9, 22), "Yes, I will bring the books."),
            ],
            unread: 1,
            muted: false,
            pinned: false,
        },
        Chat {
            id: "alan",
            title: "Alan Turing".into(),
            topic: "Weekend",
            people: vec![ME, 2],
            group: false,
            said: vec![said(
                &mut id,
                2,
                at(-1, 18, 24),
                "The path along the river is open again.",
            )],
            unread: 0,
            muted: false,
            pinned: false,
        },
    ];
    data.mails = [
        (
            "Bookshop",
            "books@example.com",
            "Your order is ready",
            "Dear Ada, your books are ready to collect. We are open until six today.",
            at(0, 9, 12),
        ),
        (
            "Garden club",
            "garden@example.com",
            "Seeds for the summer",
            "Bring an envelope to the seed exchange on Saturday.",
            at(-1, 16, 4),
        ),
        (
            "Library",
            "library@example.com",
            "Reading room hours",
            "The reading room opens at nine on weekdays.",
            at(-2, 9, 0),
        ),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (from, email, subject, body, at))| {
        let id = i as u64 + 1;
        Mail {
            id,
            thread: id,
            answers: None,
            folder: "inbox",
            from: (from.into(), email.into()),
            to: vec![address.into()],
            cc: vec![],
            subject: subject.into(),
            body: body.into(),
            html: None,
            quote: None,
            at,
            unread: i == 0,
            flagged: false,
            replied: false,
            files: vec![],
            invites: None,
        }
    })
    .collect();
    data
}
