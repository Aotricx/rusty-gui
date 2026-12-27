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

## Usage

In Settings, open Account and choose **View usage**. Pick a period to compare actions
and tokens across people and services. The hourly and daily allowances always show
the current window. **Refresh** advances the sample by a minute.

## Monitoring

Choose a time span to see file requests grouped by hour. Select a bar or use the
arrow keys to inspect an operation. The error list names the people affected.
Retries count as separate failures. **Refresh** shows another minute of activity.

## Sessions

Choose **Sessions** above the assistant’s threads. Search by title or model and
switch between rows and cards without losing the search. **Active** includes
unfinished drafts and running answers. **Waiting** shows decisions you can make
by opening the conversation. **New session** opens a fresh thread.

## Support

Open **New request**, enter a subject, and use **Picture** to include an image from
Files. Send the message to start the conversation. Each request keeps its own
unfinished reply, including pictures, even if the connection drops. **Resolve**
closes a request. **Reopen** lets you reply again.

## Autopilot

Open **Autopilot** above the assistant’s threads. **Questions** asks once before
checking today’s Work calendar. Find the result in **Findings**. In **Review**,
edit the handover and accept it as a private note, or send it back to rebuild
it from the current checklist. **Access** controls background revisions.
**Pause** holds unfinished work and **Stop** cancels it. Saved notes stay in Notes.
