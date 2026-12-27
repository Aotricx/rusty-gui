# Workplace

Run `cargo run --example workplace` for a window or add `-- --compact` for touch controls.
The people, network and files are simulated. All changes last until you quit the example.
Opening it again starts a fresh day with the sample data.

## Chat

Each conversation keeps its own text, attachments and reply. You can leave a message
unfinished, write in another room and return to send the original with its files.

- **New chat** takes one or more names. With one person it opens the chat you already have.
- `@` offers everybody in the chat, people and automated participants. `/` at the beginning
  of a message offers commands, as `/meet`, `/note` and `/busy`. Enter or Tab chooses.
- The smile beside the text adds an emoji, the one on a message is a reaction. Both begin
  with the ones you used last.
- Press the quote in an answer to go to the message it answers, which is marked for a moment.
- A message that ends with a question mark gets an answer from the person you name, or
  from somebody who is here. The line above the text tells who is writing.
- Press a person in the details to see who they are, what you share, and to write to them.
- **Automated participants** in the details lists the programs that take part. Choose for
  each which chats it answers in and what it may do there.

## Mail

Use **Undo** on the sent message to put your latest text and attachments into Drafts.
Each unsent reply has its own entry, even when conversations are grouped.

Back saves unfinished changes, including a subject or attachment alone. If you discard
a draft by mistake, **Undo** restores your latest changes. Reply and Forward act on
the newest message. Check both address fields before sending. If the connection
drops, the editor stays open so you can retry.

Choose **Open in Calendar** on an invitation to see the event. After saving in
Calendar, return to Mail to see the updated answer.

## Attachments

In Chat or Mail, **Save** puts a copy in the top level of Files. **Undo** removes
that copy. In a note, use **Add** and choose the picture by name. **Preview** opens
an available sample file without making a copy. Some sample attachments only have
a name and size and cannot be previewed.
