# Refugium Studio (trial)

Studio shows the real Refugium Wallet window with made-up sample data, and a
second window beside it in which you change what you see. Every change is made
in real source, in a project of its own. Your installed wallet, its settings,
your node and your profiles are never touched.

**Start it:** `scripts/studio.sh`

The first start builds the app (6 to 8 minutes); later ones take seconds.
Closing the Studio window ends it, and your edits are still there next time.

## What you can do

1. **Go to any screen.** The list at the left has every screen, step and dialog,
   and under each name how a user gets there. Orange means "no way in"; "nothing to show in Studio" marks a page
   that has no content of its own yet. Type part of a name and press Enter to go
   straight to the first match.
2. **Change words and their look.** Click a part of the app, also in an open
   dialog: the words, picture or button you point at gets an orange frame and opens
   under *Part*. Alt+click goes one part out, and the line of names under the title
   shows the parts around it: click one to select it. Type new words, or choose size, weight,
   colour and alignment. Words the program sets itself take some seconds longer.
   If the same words or look are used elsewhere, Studio says so and asks: here or
   everywhere. When it cannot tell which place in the source you are looking at, it
   lists them all and you choose. A change to a shared part says on how many screens it shows.
   Before you type, *Part* says whether the change is free, needs a reason (and why), or is
   one only the wallet team can make.
   On an original screen a shared look can only change everywhere; to change it on one
   screen only, copy the screen (7, below) and change it there.
   For an input field, *Placeholder* has the grey words it shows while it is empty: change them
   the same way, or add them when the field has none. The wallet's own fields cannot show
   a placeholder yet; Studio says so. Help text beside a field is an ordinary text.
3. **Hide, show and move parts.** *Hide*, *Move earlier*, *Move later* under
   *Part*. Hidden parts are listed under *Review*, where you can show them again.
   On a screen of yours (7, below) *Delete* takes a part away for good (Undo brings it back).
4. **Choose where a button goes.** Click the button, then choose a screen under
   *Part* (*What the button does*: Your screens come first, then the original screens; with
   the list closed, Home and End go to its first and last screen).
   If the button did real work before, or you hide a warning on an original screen,
   Studio asks you why first (*Changes that need a reason*, below). It then does as you
   say and shows it under *Review* and in the build report. Hiding a warning on a
   screen of yours only gets a flag.
5. **Use art.** Under *Art*, drag a picture onto the app, or choose one and
   press a button to put it in, swap it for the selected picture, or lay it behind
   a panel or the screen. Dropped on empty ground, it goes beside the nearest part. Before
   you press, the tab says in how many places and on how many screens it will show. It
   comes in no wider than its place, and smaller when it would push other words out.
   Click it afterwards to resize, line up, recolour or remove it.
   Put your own SVG, PNG or JPG files in `studio/library/mine/`; choose the
   group again to see new ones. Tick *Old designs* to open a
   board as a picture beside the app; Esc closes it.
6. **Keep versions and build one.** Under *Versions*, save what you have under a
   name, load or compare versions, and press *Build*. While it builds, the status line says
   how many minutes have passed and how many parts are done. The finished wallet goes to
   `~/.local/share/refugium-studio/builds/NAME/` with its changes, flags and notes; *Start
   the build* opens it with a home folder, settings and data of its own, all in `data`
   beside it, so it does not look in your `~/.bitcoin`; so does its `run.sh`. (A node running
   with a folder of its own on its command line could still be found: that is how the wallet
   searches.) Only *Start the build* does this for builds made before 2026-12-20. *Note on this part* (under *Part*)
   leaves a message for whoever picks your design up.
7. **Make screens of your own.** The list has two parts: *Original screens*, the ones the
   wallet comes with, and *Your screens*. Type a name in the box under the list, choose what
   to *Start from* and press *New screen* (the app is built again first, about a minute).
   *Blank* is the name as a title, a line of intro and a *Back* button. *Step* is a heading,
   words, *Back* and *Next*; *Dialog* a question in a panel with *Back* and *Continue*;
   *Form* a title, two fields, *Back* and *Save*; *Notice* a notice, words, *Back* and
   *Continue*. Every part of a template is an ordinary piece (8, below): change, move or
   delete it like any other, and each button and field carries the flag "added in Studio, no
   code behind it" until it is wired. To reach a screen of yours in *Try it* and in a
   build, wire a button to it (4, above), for example a button on Start. Its *Back* button
   goes back the way the holder came, screen by screen, up to 8 screens back; further
   back than that it goes to Start. Under *This screen* you
   can rename it or delete it; buttons that opened a deleted screen then do nothing, and
   each gets a flag under *Review*.
   **A copy of an original.** On an original screen you can change words, look, art and
   wiring and hide parts, but not add, move or delete them: the *Part* tab says *Make a
   copy to change its parts* and has the button, and so does *This screen*. The copy goes
   into Your screens as "<name> copy" (or the name you give) and opens. It is the screen as
   the app showed it at that moment, in the design and at the size it had then: what was
   hidden stays out, the words the wallet put in are the words it showed, and a list has
   the rows it showed, each a part of its own. A copy made from the terminal
   (`copy-screen`) asks the
   app the window built for the project, on a hidden display. When it cannot ask, it
   says why, shows every part and "Sample words" wherever the wallet's code puts the words
   in, leaves out the dialogs that sit on top of the screen, and names what is not as the
   wallet shows it: a part the program repeats or fills cannot be copied then.
   *This screen* says which, and the work order names them
   under "Not copied as the wallet shows it". A line leaves both lists when you take its part
   away, or write all of its sample words anew; it can stay while a neighbour of the same
   type still holds the words. A copy is
   cut off from the wallet: its buttons do nothing until you wire them, its fields hold
   nothing and lead nowhere, and nothing in it calls the wallet's code (a copied Send
   cannot send). A copied step (one that sat in a frame with *Back* and *Continue*, such
   as a setup step) gets margins, scrolls when it is long, and has a *Back* button that goes
   back to the screen it was opened from and a *Continue* button you can wire like any
   other (flagged "added in Studio, no code behind it" until then).
   Each copied button and field is flagged "copied, no code behind it"
   under *Review*. The copy remembers the screen it came from and keeps itself as it was
   made (in `.studio/copies/`; *This screen* says so), so that its work order (10, below)
   can list what you changed, counted from the screen as the wallet has it: what you had
   already changed on the original before you copied it counts too, and so it does for a
   copy of a copy.
8. **Put the app's own pieces on your screens.** Click a part of a screen of yours, open
   *Add*, choose a piece (titles and text, buttons and pills, a field, panels and notices,
   an icon, the shield) and press *Put it before*, *Put it after* or *Put it inside* (inside
   a column, a row, a pill row or a panel). Change its words and look under *Part*, move it
   with *Move earlier* and *Move later*, and wire a button to a screen. A field, and a
   button or pill that opens no screen, does nothing in the wallet: each gets the flag
   "added in Studio, no code behind it" under *Review* until a button is wired (the flag
   names the part with its words as they are now). Nothing
   Studio adds calls the wallet's code. Pictures from the art library go in from *Art*.
   A button or pill put in a column sits in a row of its own, so it keeps its width:
   select the button and *Move earlier* or *Move later* moves its row with it. Deleting
   the button deletes its row too. A piece put before or after such a button goes in the
   column, before or after the button's row.
9. **A change on a screen of yours never changes an original screen.** Words, look, art,
   hiding and moving inside a piece the app shares with its original screens (a field,
   a card) change only the screen of yours: Studio gives that piece a copy of its own in
   the screen's file and says so ("Only this screen changes: ..."). The change and the
   copy are one Undo step. There, *Change it everywhere* means everywhere on your screens.
   A change Studio cannot keep to your screen is not made, and Studio says why.
   Words you type on a screen of yours are yours: "Stop one" or "Next stop" is no warning
   and gets no flag. Words that are a warning in the wallet itself (a copied Send) still do.
10. **Hand it over.** Under *Review*, *Hand it over* makes one folder with everything the
   wallet team needs, under the project in `studio-exports/DATE-NAME/` (type a name, or
   leave the box empty for `hand-over`; a second one the same day ends in `-2`). Read
   `hand-over.md` first. It names the build and the zone check, lists the files, and holds
   the changes in words, the wishes, your notes, every reason with who gave it and what
   became of it, and the core work orders. Beside it: `what-i-changed.html` (the page
   with pictures), `reasons.json`, `core-order-NNN.md`, and:
   - `todo.md`, left out when nothing needs code: every part with no code behind it, that is
     every button, pill, tick box and field on Your screens (added, copied or from a
     template, and a copied step's *Continue*) and every button of an original screen wired
     to one of Your screens. For each: the screen, the part (its kind, its words, where it
     is, its line in the source), what you want it to do (the screen it opens as wired in
     Studio, or "needs code: ..."), its flag and note, and a picture with the part framed in
     orange, in `pictures/`.
   - `work-order-SCREEN.md`, one for each copy of an original that has a change or a to-do:
     "make the original <screen> look like this, keep its code", with the source screen,
     every visible difference (words, hidden, look, art, moved, added, deleted) and
     pictures before and after ("before" is the screen as the wallet has it, so the first
     one of a project takes some minutes). A part you took away that follows the wallet,
     such as the balance bar of a card, is named by what it shows. A button or field you
     added is listed under *To-do*, as new code, never as a change to the original's code;
     so is a picture of such a part (a bar, a dial, a tag, a date), or one put in its place,
     with what it has to follow. A work order never asks to change what a screen does; on a
     funds screen (Send, signing, keys, seeds, and what moves money) it says "funds screen:
     review by the wallet team, Studio changes look only", and so does each to-do item on
     such a screen. When Studio has taken up a newer wallet source since the copy was made,
     the work order says so and asks to keep the wallet's version of anything its list does
     not name; with no change of yours to list, it says "No change of the design's own
     found."
   It is not made, and says why, while there is nothing to hand over, while the zone check
   cannot run or fails, while something is under *Needs a decision*, while a reason is not
   confirmed (each is named, with *Go to it*, which opens it on the *Reasons* tab), or when
   something looks like a secret key or seed words. It names the build it was tried in: the version, its commit, the program and
   its sha256. Build the version first and try it (6, above). If the design changed since
   its last build, or was never built, the folder is still made, and the first line of
   `hand-over.md` is "**Not tried in a build yet.**"; *Hand it over* says so too. Pictures
   come from a second run of the app that opens for some seconds; a part further down than
   the window shows is pictured with the screen's top, and the text says so.
11. **Ask for what Studio cannot do.** *Ask for this here*, on a part or a screen, keeps your
   words, such as "a green button". A wish asks for no reason and stops nothing. It goes on the
   page below and into the hand-over, until you take it back or mark it done.
12. **See what you changed.** Under *Review*, *Show what I changed* writes one page with every
   change in plain words and a picture before and after, your wishes and the reasons, and opens
   it in your browser. It needs no network. It is written to
   `studio-exports/what-i-changed/what-i-changed.html` in the project.

A grey button says why when you point at it.

**Undo** takes back any change, one at a time (a row of small moves counts as one). **Try it** makes the app's
buttons work; **Edit** goes back to changing it. The mouse wheel scrolls the app in both.

Keys: Ctrl+Z undo, Ctrl+Shift+Z redo, Ctrl+E Edit or Try it, Ctrl+H hide, Ctrl+W go to the
Words box of the selected part (type new words, then Tab to "Change it here" and Return),
Ctrl+1 to Ctrl+7 the tabs (Ctrl+6 is *Add*, Ctrl+7 *Reasons*). With a part selected, the Alt arrows move the selection:
Alt+Right goes inside it, Alt+Left goes around it (to the part that holds it), Alt+Up goes to
the part before it and Alt+Down to the part after it (after the last one, on to what follows the part around).
With nothing selected, Alt+Down goes into the screen you are on. Alt+Shift+Up or Down move the
selected part earlier or later. They work wherever the keyboard is, also after Find and Enter.

Not in the trial: the mr-sitting windows, and anything that needs a node or a real setup.

## Changes that need a reason

Studio treats a change in one of three ways. You need not know which is which: it tells
you when you try.

- **Free.** Looks and most words. Studio makes the change and asks nothing.
- **Needs a reason.** Changes that could mislead someone about their money, or change
  what the app does: the words on a funds screen (Send, signing, keys, seeds, and what
  moves money), hiding a warning or changing its words or look on an original screen, a
  new colour, size, room or button look that touches a warning or pushes it out of sight in
  the smallest window the wallet allows, hiding a button that gives work to the wallet,
  a picture laid over a warning, a button that does real work, the list of screens, the
  wallet program's own code. And **any change after which a warning, a wallet's state (such
  as *Open to heir*), when coins open (a date, the blocks left until then, or the wait after
  each deposit) or an amount can no longer be read**: covered, pushed out of its card,
  cut, or lost against what lies behind it. Studio also asks before hiding or restyling such a
  text that the sample data does not show. Studio draws every screen the change shows on,
  in each design of the Dashboard, before and after, and compares. This holds for art, new
  pieces, words, sizes, moves, Undo, Redo and loading a version, on the original screens
  and on copies of them. You see the change at once; the question follows some seconds
  later, and *Cancel* takes the change back. When Studio cannot see a screen, it asks.
  So a reason is asked before you edit the words of a funds
  screen: the window asks *Are you sure?*. Say why in the *Why?* box; *Make it anyway*
  is grey until you do, and *Cancel* leaves everything as it was. The reason is kept
  and shown to whoever looks at your design.
- **The wallet's core.** Studio never changes it. It writes a *core work order* instead,
  a note for the wallet team, under the project in `studio-exports/core/`.

*Review* opens three lists besides the flags:

- *Needs a decision*: what stops a build until you answer. A file changed outside
  Studio (by hand, or by another program) is listed here, and so is a change that newer
  wallet source now asks a reason for. *Keep it* asks why and keeps it. *Put it back*
  puts the file back as it is in the wallet source. A file in the wallet's core has only
  *Put it back*, and that asks first, because Undo cannot bring your change back. A link or
  a repository of its own has no button in any folder: take it away yourself.
- *Reasons*: how many reasons wait for a person. *Open Reasons* shows them (*Who gave the
  reason*, below).
- *Core work orders*: the notes for the wallet team.

The same from a terminal. Every command that edits takes `--override "WHY"`, your reason:

```
scripts/studio.sh cli zone crates/mr-gui/src/shell.rs      # free, warned (and why) or core
scripts/studio.sh cli overrides                            # the reasons given so far
scripts/studio.sh cli confirm crates/mr-gui/src/shell.rs --override "Why you changed it"
scripts/studio.sh cli revert-path crates/mr-gui/src/shell.rs
scripts/studio.sh cli new-screen "Backup help"
scripts/studio.sh cli promote-screen your-backup-help --override "The wallet should have it"
```

`zone` says which of the three ways a file is treated in, and `overrides` lists the
reasons given. `confirm` keeps a change that Studio did not make part by part, such as a file you edited
by hand; with nothing to keep it says so. `revert-path` puts a file back as it is in the
wallet source. `promote-screen` puts a screen of yours in the app's own screens, where it
counts as a funds screen.

A command ends with a number, for a script that asks: exit 0, done; exit 1, any other
error; exit 2, it would change the core; exit 3 it needs a reason, a confirmation or a decision.

## Who gave the reason

Studio writes down who gives each reason: a person with a name, an agent, or not known. **Not
known counts as an agent.** The window asks *Who is working here?* once each time it is
started, when the first reason needs it; the top of the window says the answer. On the command
line say `--person "NAME"` or `--agent "NAME"` with every command; `STUDIO_AGENT` in the
environment names an agent too.

A reason an agent wrote waits until a person confirms it, and the design is not handed over
before that. It stays on record as the agent's after it is confirmed, so that it can be looked
at a second time. The *Reasons* tab shows one reason at a time with pictures before and after:
Return confirms, Down goes on, E changes the words (the old ones are kept), G goes to the part.
Reasons with the same words on the same kind of change are one row, confirmed together; those
about funds words, warnings, code for passwords and changes made outside Studio are confirmed
one at a time.

```
scripts/studio.sh cli reasons to-confirm                            # what waits for a person
scripts/studio.sh cli confirm-reason ID --person "NAME"             # ID is what `reasons` prints
scripts/studio.sh cli look-again ID --person "NAME"                 # a second look at a confirmed one
scripts/studio.sh cli change-reason ID --override "Other words"
```

`reasons` lists all by an agent, or `to-confirm`, `confirmed`, `not-looked-at-again` or
`everyone`. `confirm-reason ID --same` confirms also those with the same words on the same
kind of change. `look-again` marks a confirmed reason as looked at a second time, and
`change-reason` gives a reason other words. `may` answers whether an edit would need a reason, and changes nothing:
`may text ID WORDS`, `may hide ADDRESS`, `may style ADDRESS ...`, `may wire ADDRESS SCREEN`.

Wishes from a terminal: `wish ADDRESS|SCREEN WORDS`, `wishes`, `wish-change ID WORDS`,
`wish-done ID`, `wish-withdraw ID` and `wish-open ID`. A person's wish can be changed or taken
back only by a person. `changed` prints what you changed in words; `changed --page` writes the
page. `hand-over` makes the hand-over folder (10, above).

## What Studio cannot see or know

**The check of warnings' looks cannot see:** whether a new colour is easy to read; colours the
wallet's program sets while it runs; a warning the sample data does not show, for the check
that it is pushed out of sight (the other checks still see it in the source); a warning that
neither its words, its colour nor its name gives away; windows of other sizes, larger text or
another screen scale; an animation; a warning inside a picture; a Continue button pushed out
of sight.

**Studio cannot know who is really there.** An agent that says `I am a person`, or that works a
visible window with a false answer, is taken at its word. The same is so on the command line
for a program that takes the agent marks out of its environment and gives itself a terminal.
An entry or a whole record taken out of `.studio/overrides.json` by hand is gone from the list;
only a version saved before still has it. When a person keeps a change somebody made outside
Studio (`confirm PATH`, or *Keep it*), the reason is the person's; who made the change is not
known.

**An older Studio.** It can open such a project and, when it writes, drops who gave each
reason: they then read as not known and are to confirm, and the names are lost. Do not open a
project of this Studio with an older one again.

## Projects and newer wallet source

When you open a project, Studio brings the newest wallet source into it and says so, in
the window's status line until you do something else. A source that does not follow on
from the one the project was made from (the wallet folder is on another line of work) is
not brought in; Studio says that too and the project stays as it is.

**A project made before this kind of sorting.** It opens to look only: you can see it,
and *Save* (under *Versions*) still keeps edits you had not saved, but you cannot change
or build it. If you never worked in it, opening it brings in the newest source and it is
a normal project. Otherwise make a new project to carry on; the old one and its versions
stay as they are.

**When newer source stays out.** Studio then says "newer source did not go in" and your
project is exactly as it was. This happens when:

- you have changes not saved as a version that stand in the way: save a version, then
  open the project again;
- you and the newer source changed the same lines: keep working on the source you have;
- the project is look-only and has your work in it, or the newer source keeps the
  screens or pictures in another folder: make a new project;
- a file of your own is where the newer source puts one. The message names it. Move your
  file to another place, outside the project is safest, then open the project again.
  A file that git ignores and that holds exactly what the newer source brings does not
  stop it; when the newer source then stays out for another reason, your file is still
  there.

## For an agent: Studio on a hidden display

`scripts/studio-xvfb.sh` runs Studio where no window reaches the desktop (it
picks an unused display number itself) and works it with real mouse and key events. `click` and
`key` wait until Studio is done and print its status line.

An agent says that it is one: give your name with `--agent` or `STUDIO_AGENT`, and never answer
as a person. A window started by this script is an agent's for as long as it runs.

```
scripts/studio-xvfb.sh start                  # add --project NAME for a project of your own
scripts/studio-xvfb.sh shot ./s.png     # then look at the picture
scripts/studio-xvfb.sh click 400 300          # first click anywhere, so the window has the keyboard
scripts/studio-xvfb.sh click 160 114          # the "Find a screen" box
scripts/studio-xvfb.sh key ctrl+a
scripts/studio-xvfb.sh type 'Dashboard'
scripts/studio-xvfb.sh key Return             # jumps to the first match, same as clicking it
scripts/studio-xvfb.sh click 1553 400         # a part of the app; `click X Y alt` goes one part out
scripts/studio-xvfb.sh click 460 116          # the Art tab (the tabs: Part, Art, This screen, Review, Versions, Add, Reasons)
scripts/studio-xvfb.sh drag 404 533 1650 300  # "Icon: Node" from the list onto the app
scripts/studio-xvfb.sh scroll 700 600 5       # wheel down; a negative number goes up
scripts/studio-xvfb.sh wait                   # until a longer job is done
scripts/studio-xvfb.sh stop
```

The display is 2400x1300. Studio is 1060x980 at 0,0: the screen list is left of
x=330, the tabs are at y=116, the buttons at the top at y=23. The *New screen* box and
button are at the foot of the screen list, at y=918, and *Start from* under them at
y=956 (its list opens upwards: Blank 796, Step 836, Dialog 876, Form 916, Notice 956). The app is 1240x640
with its corner at 1068,0. Pictures are at full size: coordinates in them are the ones to click.

**The variant screens.** `scripts/studio.sh cli --project NAME variant-screens` puts nine
screens of wallets with variants under *Your screens*: the grid with a stacked cell, the list
of a cell's wallets, a wallet's screen (main, variant, no wait, empty), the two-tick consent
and the notice of a version that shows no variants. Their data is made up, their buttons for
moving coins do nothing, and the wallet's own source holds none of them (the sources are in
`studio/variants/`). Hiding or repainting a warning, a wait or an amount on them asks, as on a
copy.

The same edits work from a terminal, also while the window is open:
`scripts/studio.sh cli --help` (Your screens: `new-screen NAME [--from step|dialog|form|notice]`,
`copy-screen SCREEN [NAME]`, `rename-screen`, `delete-screen`, `pieces`, `add`, `delete`; handing
over: `hand-over [NAME]`, or one part of it with `todo [NAME]` and `work-order SCREEN [NAME]`; `tested`). The pictures need the
app the window built for the project; without it the text is written and
says why each picture is missing. A command that shows the app (`copy-screen`, `hand-over`, `todo`, `work-order`)
shows it on a hidden display, never on your desktop (it takes `Xvfb` from the `xvfb` shell of
`flake.nix`; with none there are no pictures). An edit that changes program text, as making,
renaming and deleting a screen do, is checked with a compile first and taken back if it fails. `scripts/studio-walk.py` opens every screen on a
display you give it and writes down every text and what a first click on it picks
(`scripts/studio-walk.py --help`); `cli warnings WALK.json` then lists every
warning Studio finds in those, and `cli places WALK.json` where each text is in
the source. `scripts/studio-copy-look.sh PROJECT OUT_DIR` copies every screen and holds a picture of
each copy against its screen. `scripts/studio-check.sh BINARY` proves that a
wallet binary has nothing of Studio in it.
