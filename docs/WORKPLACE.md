# Workplace

A whole app for a team, made only of the widgets of this library: chat, mail, a calendar, notes,
files, an assistant, settings and extensions, on a wide screen and on a phone. Take it as a
start for your own. Each screen is one file in [`examples/workplace`](../examples/workplace/app.rs).

```demo
route: workplace
```

Run `cargo run --example workplace` for a window or add `-- --compact` for touch controls.
The people, network and files are simulated. All changes last until you quit the example.
Opening it again starts a fresh day with the sample data.

```shot
name: home-wide
alt: The first page of the day with events, unread mail, messages and changed files
```

```shot
name: mail-wide
alt: Folders, a list of mails and an open conversation side by side
```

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
- The magnifying glass above a chat finds a message by its words, by who wrote it, and
  by whether it carries a link or a file. Enter goes to the message.
- **Automated participants** in the details lists the programs that take part. Choose for
  each which chats it answers in and what it may do there.

## Mail

Use **Undo** on the sent message to put your latest text and attachments into Drafts.
Each unsent reply has its own entry, even when conversations are grouped.

Back saves unfinished changes, including a subject or attachment alone. If you discard
a draft by mistake, **Undo** restores your latest changes. Reply and Forward act on
the newest message, or on the one you chose below its conversation. Check both address fields before sending. If the connection
drops, the editor stays open so you can retry.

Choose **Open in Calendar** on an invitation to see the event. After saving in
Calendar, return to Mail to see the updated answer.

Right-click a folder, hold it with a finger or use its **…** button to rename it, make one
inside it, mark all as read or delete it. **Undo** brings a deleted folder back with its mails.
The arrows above the list look for new mail, as does pulling the list down on a phone. Below
the search, choose to see only what is unread, flagged or has files.

Pictures from outside are not loaded until you choose **Show pictures**, because loading them
tells the sender that you read the mail. While writing, **Link** adds an address to the chosen
words, changes a link or takes it away.

A conversation with several messages has an arrow. It shows the messages below it, each with
its own commands, so one of them can be opened, moved or deleted alone. In **Settings**,
**Mail** turns the grouping off, lists the senders whose pictures are always loaded and takes
them away again.

Hold a conversation on a phone, then tap others to include them. On a computer
use Ctrl or Cmd while choosing. Move or delete them together and follow the
count above the list. **Stop** leaves the remaining messages alone. **Failures**
lists each subject and reason, and one **Undo** restores the messages that moved.

The keys work on the chosen or open conversation, and never while you write in a field:

| Keys | What they do |
| --- | --- |
| Cmd or Ctrl and N, R, Shift+R, Shift+F | New mail, reply, reply to all, forward |
| Cmd or Ctrl and Shift+U, Shift+L, Shift+J | Unread, flag, junk |
| Ctrl+Cmd+A on a Mac, else Ctrl+Alt+A | Archive |
| Delete or Backspace | Move to the trash and choose the next one |
| Up and Down, or K and J | The mail before and after |
| Right and Left | Open and close a conversation in the list |
| Space and Shift+Space, or Page Down and Page Up | Read on and back |

## Attachments

Use the paperclip in Mail or the plus in Chat to choose a sample file. Try
**Panorama.jpg** or **Layout.exe**. The picker explains what to change and keeps
what you wrote. Mail, Chat and Assistant allow up to three files of 10 MB each.
When forwarding a message with a larger file, remove it before sending.

In Chat or Mail, **Save** puts a copy in the top level of Files. **Undo** removes
that copy. In a note, use **Add** and choose the picture by name. **Preview** shows
the file over the mail: pictures with a zoom, PDFs, text and tables, one after
the other with **Previous file** and **Next file**. A file that was never loaded
waits for the connection, and one over 12 MB can only be saved.

## Notes

Type `/` at the beginning of a line to choose a heading, a list, a checklist, a
quote, code, a table or a divider, or the name of another note to link to it.
Enter puts it in, Escape closes the list, and Undo brings back what you typed.
The arrow above the note saves a copy to Files.

## Notes in a document

Open a PDF in Files and choose the speech bubble for all notes in it. Search for
words, a name or a page and choose a note to go there. Untick a person to hide
their notes in the list and on the pages. Yours always stay visible.

## Usage

In Settings, open Account and choose **View usage**. Pick a period to compare actions
and tokens across people and services. The hourly and daily allowances always show
the current window. Under **By service**, switch between actions and tokens
to compare the period with the team's plan. Turn off rows to leave them out
of **Copy CSV**. **Refresh** advances the sample by a minute.

## Monitoring

Choose a time span and move along a line or use the arrow keys to compare
operations at the same hour. **Copy CSV** takes the checked rows at that hour.
The error list names the people affected.
Retries count as separate failures. **Refresh** shows another minute of activity.

## Sessions

Choose **Sessions** above the assistant’s threads. Search by title or model and
switch between rows and cards without losing the search. **Active** includes
unfinished drafts and running answers. **Waiting** shows decisions you can make
by opening the conversation. **New session** opens a fresh thread.

Choose **Transcript** beside a thread title to read the session as it stood
when you opened it. Start at the first question and use **Jump to latest** to
reach the last reply. Return to the conversation to answer a request.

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
## Sharing and guest links

Open a file, folder or note and choose the people icon. Find a person or group
by name, choose **View** or **Edit** and press **Add**. Change access in the
list or use the cross to remove an invitation. Folder access extends to its
contents, and group access follows the current membership.

**Guest view** shows what someone without an invitation can read. Turn on
**Anyone with the link** to give guests read-only access. Turning it off retires
that link. The links work inside the example only.

## Space members

Choose **Roles and invitations** in the details of the chat, or **Path** and
**Members** in the Exhibition folder. Invite someone
by name. In **People**, change a role or remove someone beside their face. Undo
restores the previous role. **Permissions** shows the whole space at once. Toggle
**Manage members** there to change the same role. Locks explain the access
everyone shares and why the owner stays a manager.
The conversation and every item shared with this group follow the same roster.

## Shared with me

At the top level of Files, choose the people icon to find invitations. Search
by item, type or sender. Each entry opens the original file, folder or note,
so a rename shows up here too.

## Sending address

In Mail, choose **From** to write as yourself or on behalf of the press office.
The choice stays with the message in Drafts, in Sent and after Undo Send.
When you answer a message from either of your addresses, the reply goes to the
original recipient.

## Review drafts

Open **Two questions about the opening** in Drafts to compare the copies on
this device and the mail server. Check the sender, recipients and attachments
before choosing one. **Keep both** saves two messages you can edit separately.

## Version history

Use the clock in a text file or note. Try **Announcement.md** in Press or
**Opening checklist** in Notes. Choose a date to compare earlier and current
text side by side, or line by line on a phone. Restoring makes a new revision
so the previous text is still available.

## Offline edits

Open **Round table, 15 June** in Meetings and choose **Resolve edits**.
Keep either change or both, or come back later. If you lose the connection
during review, reconnect to save. Both originals remain available through
the note and its history.

## Links

Choose **Links** in the details of a chat, or **Path** and **Links** in the
Exhibition folder. Find the
conversation’s links and the files and notes they refer to. Cards open
local items, respect guest links and show the host of an external address
without fetching it.

## Storage

Choose the archive icon in Files to see how much room is left and which
files take up the most space. **Upload proofs** uses the last free space in
the sample account. A further upload opens Storage. Delete a file to make
room and retry the upload, or choose **Undo** to bring the file back.

## Trash

Choose the trash icon in Files, or **Trash** below the folders in Notes. A
deleted file, folder or note stays there for as many days as **Keep for**
says, and each row shows how many are left. **Restore** puts it back where it
was, or at the top when that folder is gone too. A name that was taken in the
meantime gets a number. Deleting for good and choosing a shorter time ask
first.

## Connected accounts

In Settings, open **Connections** and choose **Add account**. Choose **Quay
Post** to review browser permissions. If the browser shows a different
address, switch accounts and review access again. **Open standards** lets
you check incoming mail, outgoing mail and calendar hosts separately.
**Team server** uses one address for all three. Connection tests run against
sample data on this device.

Choose mailboxes and calendars before pressing **Connect**. Use **Manage**
to change your selections later. Selected mailboxes appear as folders in
Mail. Hiding a calendar keeps its events for when you show it again.

**Remove account** stops sync and hides linked calendars and empty mailboxes.
Folders with saved messages stay in Mail as local folders. Drafts, saved files
and data on the server stay intact. **Undo** restores the connection and its
previous selections.

## Provider keys

In Settings, choose **Workspace** and **Providers**. Choose a provider to create,
replace or remove its masked sample key. **Undo** restores the previous choice.
The example uses invented keys in memory and never contacts a provider.

## Advanced

Choose **Workspace** in Settings and open **Advanced** to see which preferences
the gallery office manages. The links below lead to chat helpers, assistant
permissions, provider keys and extensions.

## Spelling

Under **Workspace**, open **Spelling**. Choose a language, type a word and
press Enter or **Add**. Each language has a separate list. Remove a word with
the cross and choose **Undo** to put it back in the original language.
The switch controls checking throughout the app. These example lists stay
in memory and leave the system dictionaries unchanged.

In the browser and in headless previews, select the sample sentence to see
a spelling mark. The local checker knows one mistake for each language.
Try correcting **recieve** to **receive**, or add the marked word to the
personal dictionary and remove it again. Native windows use the system
checker when available.

## App updates

Open **Updates** in **Workspace**. Check for an update, then download it or
choose **Later**. You can leave the page during a download. If you go offline,
reconnect and choose **Try again** to continue. Installation is simulated.

## Help

Open **Help** in **Workspace**. Search across topic names and instructions,
then select a topic to read the steps. The button under the instructions
opens the part of Workplace where you can try them.

## Extension storage

Select an installed extension and choose **Manage storage**. Check how much
space belongs to cached files and preferences. Confirm a cleanup of the cache
or both sets of data. **Undo** restores the files for that extension.

## Background

Choose **Background** under **Appearance**. Preview a gallery picture, turn it
on behind the pages and adjust its strength or add a soft tint. Changes can
fade between pictures when reduced motion is off. **Reset background** puts
the plain surface back.

## A disconnected calendar

In **Calendar**, the Private calendar needs a fresh sign-in. Its saved events
stay visible alongside Work. Edit Lunch with Grace to save a local change,
then choose **Retry** and **Reconnect** to resume sync for that account.

## Changing a repeating event

In the event form, **Repeat** sets the interval, weekdays and last date or
number of occurrences. A monthly series can follow a day of the month or a
weekday like the third Wednesday. Reminders follow the same dates.

Open Morning round on a weekday, or move it with **M**, the arrow keys and
**Enter**. Choose **This one**, **This and following** or **All events** when
moving, saving or deleting. Cancel returns to the draft. **Undo** restores
the previous dates and details together.

## Updating extensions

In **Extensions**, choose **Refresh** to check the catalog. **Update all** includes
installed extensions hidden by a filter. The first batch loses the Quick polls
download. Choose **Retry update** to finish that one. A disabled extension stays
off after an update.

## Event reminders

The sample starts at 10:24. Stay in Mail and the 11:00 Lighting review
appears at 10:45. **Open** goes to that date in Calendar. Online meetings
also offer **Join** while connected. Choose five minutes or the event start
and press **Snooze**. When several reminders arrive together, set the delay
for each. An open editor keeps its draft and the reminders wait until it closes.

For an immediate look, use the **reminder** or **reminders** snapshot.
The native window wakes at the next reminder. Headless tests move the
sample clock forward with ticks.

## Extension panels

Choose **Tide clock** and **Open panel** to see the harbour, choose a pier and
add a reminder. For **Quick polls**, choose **Try again** before opening its
panel. You can create a question even though one part cannot be shown. All
entries stay in the example. The host chooses the available pictures and
handles the controls locally. Turning an extension off closes access to its panel.

## Extension settings

Open **Extension settings** on an installed extension. In Tide clock, set the
harbour and reminder interval, choose which tides to show and add or remove
harbours. **Save settings** points out any value that needs attention. Clearing
the cache keeps these settings. Clearing all data restores the defaults.

## Extension log

Choose **View log** on an installed extension. Filter by a word, time or severity,
then select an entry to see the full line or copy it. The log records events
such as a failed download without recording what you typed in the panel.

## Working in extension panels

### Poll results

Open **Quick polls** after retrying the extension. The last poll shows turnout,
a table of votes and a copyable example of the result data.

### Harbour guide

In **Tide clock**, choose **Harbour guide** to review the address. Confirm to
read a local guide, or cancel to keep working. No network request is made.

### Drafts

Write a question over several lines. **Refresh results** replaces the results
without losing the question, including line breaks.

### Harbour picture

Press the pier picture to switch between fit and actual pixels. **Refresh
picture** shows a waiting message, then the picture or an offline message.
Refresh after reconnecting to see the picture again.

### Unsaved extension settings

Use **Show** to check an example access key. **Discard changes** returns to
the last save and clears the key field. Saving keeps only an indication that
a key was entered. The key itself stays out of preferences and the log.

## Your account

Choose your face at the top of the bar, or **More** and your name on a phone.
Say how others see you, switch between light and dark, work offline, or go to
settings, accounts, updates and help. **Change photo** offers the pictures in
Files. Choose the part that is shown with the slider. The photo appears
wherever your face does, and **Undo** brings the earlier one back.

## Themes

Choose **All themes** in your account or in the settings. Search for a name or
a color, show only dark or light ones, and choose a theme to use it at once.
The star keeps a theme in front, and **Undo** goes back.

## Saving a note

What you type is safe on your device at once and goes to the server when you
pause, or with Ctrl+S. If the server does not take it, the note says when it
tries again. **Try now** does not wait.

## Developer console

Open **Advanced** in Settings and choose **Developer console**. Pick a report
to inspect memory, requests, mail, stored data, background work or extensions.
Sort a column or open a row for details. **Refresh** adds a sample and an event.
Drag the divider or hide the log to give the report more room. On phones switch
between **Inspect** and **Log**. Filter events, pause following, inspect or copy
an entry. All readings belong to the example.

## Reading size

Choose the percentage next to a mail subject to change the size of the text
throughout the conversation. Choose **100%** to return to your usual size.
The choice carries over to other mail and leaves image permissions alone.

## Chat shortcuts

Use the columns button next to search to see a strip of faces alongside
the conversation. Choose a face to switch chats while keeping each draft.
Use the button again to restore the usual layout.

## Assistant models

Open **Model settings** beside Autopilot. Choose a standard model or enter a
name and turn on **Use custom model**. **Save model** sets the default for new
threads. The menu beside the question changes one conversation at a time.

## Session archive

In **Sessions**, choose **Import sessions** to inspect an invented archive in
memory. Open a row to read the exchange. Import adds only conversations with
new titles. Undo keeps any that you have since continued.

## Notices on the desktop

While another window is in front, a new message, a new mail or a reminder is
told on the desktop. A click opens the place it is about, and the notice goes
away once you have read it in the app. Quiet hours, **Busy**, a muted chat and
the switches in **Notifications** are respected; without previews the notice
does not show the words. The example keeps its desktop in memory
(`Notifier::fake`), so nothing appears on yours. An app of your own passes
`Notifier::new` instead.

## Work on a copy

From **Sessions**, choose a note and write a question for visitors. **Prepare
draft** shows the proposed addition in context. You can leave and return to
the review, discard the draft or apply it with Undo. If the note has changed
in the meantime, prepare a fresh draft against the latest text.

## Group conversations

Two faces identify a group in Chat. In the details, **Leave group** asks for
confirmation. Leaving removes your conversation and your inherited access.
Other people keep their access. **Undo** brings the conversation back.

## Team spaces in Files

The cards above the file list open the Exhibition and Press spaces. Each
count includes files in subfolders. A card follows its folder through a
rename, deletion or undo.

## Simultaneous edits in a PDF

Open **Document contents** in **Lagoon guide.pdf** to see its chapters and
page numbers. Choose a chapter to turn to that page, or fold the list to keep
reading where you were.

Edit the first note in **Lagoon guide.pdf** and save to see another person's
revision. In **Lighting plan.pdf** the first note is removed instead. Choose
which change to keep or choose **Keep both** and **Save a copy** to make a
separate mark. **Back to editing** keeps your draft.

## First steps on Home

A fresh workplace opens with a short checklist. Visit Chat, Calendar and
Files in any order, then return to Home to see the next step. **Skip** or
**Finish** restores the usual actions for the rest of the session. The
`welcome` snapshot shows the checklist and `home` shows the regular page.

## Saving and checking a mail

A message shows **Saving…** and then **Saved** as you write. Send to
`ferry@example.com` to try a missing receipt. **Check again** looks up
the original delivery. **Send again** warns about a possible duplicate
and waits for confirmation. You can keep the draft and decide later.

## Assistant tool access

Open the lock beside **New thread**. Choose a folder and ask the assistant
to **List files** or **Save checklist**. **Approve** applies once. **Always allow**
and **Deny** apply only to that action in that folder, including after a rename.
The history shows who decided and when, including one-time mail decisions.
**Revoke** makes the assistant ask again. It leaves completed actions alone.

## Navigation

Drag a place in the main rail, or use Alt with the up and down arrows.
The number shortcuts keep their destinations. In **Settings**, open
**Appearance** and choose **Navigation** to move the rail to the right
or choose the four places on the phone bar. Choosing a place already
on the bar swaps positions. **More** keeps the remaining places in reach.

## Work and Private

Open your picture in the rail or choose your name under **More** on a phone.
**Switch to Private** opens a separate inbox and chats. **Switch to Work**
brings you back to the page you left, even an unfinished message. Each profile
keeps its own drafts, settings and undo history while the app is open.

## Set up a provider

In **Settings → Workspace**, choose **Set up provider**. Sign in with the
sample account, pick a model and review both choices. Try **Expired session**
to see how to recover. Nothing leaves the app. Only **Finish setup** changes
the sample key and the default for new conversations. **Undo** restores both.
**Model settings** also lets you change the default on its own.

In **Connections**, a notice explains why an account needs attention.
Sign in again to resume delivery or cancel while the check runs.

## Chat and note previews

In **Settings → Chat and notes**, choose whether to see the latest message
in a chat row and the first lines of a note below its title. Hiding chat
previews also hides those messages on Home.

## Checking an extension

The number on **Extensions** counts installed extensions with an update
available. Open **Tide clock** and choose **Test extension** or **Restart**.
The card shows what is happening. When the panel is ready again, **View log**
shows the result.

## Older mail and saved pictures

Scroll to the end of the unfiltered **Inbox**. The count gives way to a
loading message while the sample server supplies another page. If you go
offline, the list waits for a connection and keeps your place.

Show pictures in **Offer for the lamps**. Under **Settings → Mail**, the
picture cache shows how many pictures it holds and how much memory they use.
**The old seating chart** in the next page of mail has a missing picture.
Allow it to load to see the failure count. **Clear cache** removes the cached
pictures and failures and keeps the list of trusted senders.

## Extension panels on Home

At the foot of **Home**, **From extensions** shows the tide. Open **Tide clock**,
add a reminder and return to see it here. In **Extensions**, choose **Quick
polls** and **Try again** to bring its panel to Home too. Only running panels
appear. If none are available, the section says so.

## Recording a shortcut

Open **Settings → Shortcuts** and choose a command. Press **Record shortcut**
and type a combination, or tap a suggestion. The new shortcut works immediately
in this profile. A conflict leaves the old shortcut intact. **Clear** removes
the assignment. The list below shows fixed controls and Mail shortcuts.
